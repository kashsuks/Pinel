//! Connecting the window to a remote host over SSH, and leaving it again
//!
//! See [`crate::features::remote`] for the mode. Everything that talks to
//! the host runs in an `iced::Task` so a slow link never blocks the editor

use std::sync::Arc;

use super::*;
use crate::features::remote::{self, ConnectionState, PickerAction, RemoteWorkspace};
use crate::ssh::session::SshSession;

impl App {
    pub(super) fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    pub(super) fn open_remote_host_picker(&mut self) -> iced::Task<Message> {
        self.remote_picker
            .open_hosts(remote::load_ssh_config_hosts(), &self.recent_remotes);
        // Arrows and Enter drive the picker, so they must not reach the editor
        self.blur_editor_for_palette();
        iced::widget::operation::focus(self.remote_picker.input_id.clone())
    }

    // what the picker row at `index` does
    pub(super) fn choose_remote_picker_row(&mut self, index: usize) -> iced::Task<Message> {
        self.remote_picker.selected = index;
        match self.remote_picker.selected_action() {
            Some(PickerAction::Connect(target)) => {
                self.remote_picker.close();
                self.connect_remote(target)
            },
            None => iced::Task::none(),
        }
    }

    /// starts connecting to `target`
    ///
    /// refused while local tabs have unsaved changes (they close when the
    /// window switches to the host) or while attached to another host
    pub(super) fn connect_remote(&mut self, target: String) -> iced::Task<Message> {
        let target = remote::normalize_target(&target);
        if let Some(current) = &self.remote {
            self.notification = Some(Notification::error(format!(
                "Already attached to {}. Disconnect first.",
                current.target
            )));
            return iced::Task::none();
        }
        let unsaved = unsaved_tab_count(&self.tabs);

        // notification pop for when there are unsaved files before connecting to remote host
        if unsaved > 0 {
            self.notification = Some(Notification::error(format!(
                "Save or close {unsaved} modified tab(s) before connecting to {target}"
            )));
            return iced::Task::none();
        }

        self.remote = Some(RemoteWorkspace::connecting(target.clone()));
        self.notification = Some(Notification::info(format!("Connecting to {target}...")));
        iced::Task::perform(remote::connect(target.clone()), move |result| {
            Message::RemoteConnected(target.clone(), result)
        })
    }

    /// handles the end of a connection attempt
    pub(super) fn remote_connected(
        &mut self,
        target: String,
        result: Result<SshSession, String>,
    ) -> iced::Task<Message> {
        let Some(workspace) = self.remote.as_mut().filter(|r| r.target == target) else {
            // the user disconnected or picked another host meanwhile
            return iced::Task::none();
        };
        let session = match result {
            Ok(session) => session,
            Err(err) => {
                self.remote = None;
                self.notification = Some(Notification::error(format!(
                    "Couldn't connect to {target}: {err}"
                )));
                return iced::Task::none();
            },
        };

        workspace.state = ConnectionState::Connected;
        workspace.session = Some(session.clone());
        crate::config::recent_remotes::push_host(&mut self.recent_remotes, &target);
        if let Err(e) = crate::config::recent_remotes::save(&self.recent_remotes) {
            eprintln!("Failed to save recent remote hosts: {e}");
        }
        self.close_workspace();
        self.notification = Some(Notification::success(format!("Connected to {target}")));

        // start in the remote home folder, ssh logs in there
        iced::Task::perform(
            async move {
                tokio::task::spawn_blocking(move || session.canonicalize("."))
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|result| result.map_err(|e| format!("{e:#}")))
            },
            move |result| Message::RemoteFolderOpened(target.clone(), result),
        )
    }

    /// make the remote folder at `root` the workspace
    pub(super) fn remote_folder_opened(
        &mut self,
        target: String,
        result: Result<std::path::PathBuf, String>,
    ) -> iced::Task<Message> {
        let Some(session) = self
            .remote
            .as_ref()
            .filter(|r| r.target == target)
            .and_then(|r| r.session.clone())
        else {
            return iced::Task::none();
        };

        let root = match result {
            Ok(root) => root,
            Err(err) => {
                self.notification = Some(Notification::error(format!("Can't open folder: {err}")));
                return iced::Task::none();
            },
        };

        self.close_workspace();
        let fs: crate::vfs::SharedFs = Arc::new(crate::vfs::RemoteFs::new(session));
        self.file_tree = Some(FileTree::new(root.clone(), fs));
        self.fuzzy_finder.remote = true;
        iced::Task::batch([
            self.load_tree_dirs_task(vec![root.clone()]),
            self.index_workspace_task(root),
        ])
    }

    pub(super) fn disconnect_remote(&mut self) -> iced::Task<Message> {
        let Some(target) = self.remote.as_ref().map(|r| r.target.clone()) else {
            return iced::Task::none();
        };
        let unsaved = unsaved_tab_count(&self.tabs);
        if unsaved > 0 {
            self.notification = Some(Notification::error(format!(
                "Save or close {unsaved} modified tab(s) before disconnecting from {target}"
            )));
            return iced::Task::none();
        }

        self.close_workspace();
        // dropping the last handle to the session closes the connection
        self.remote = None;
        self.fuzzy_finder.remote = false;
        self.notification = Some(Notification::info(format!("Disconnected from {target}")));
        iced::Task::none()
    }

    /// closes every tab and the open folder, as when switching between the
    /// local machine and a host
    pub(super) fn close_workspace(&mut self) {
        while let Some(last) = self.tabs.len().checked_sub(1) {
            self.close_tab(last, false);
        }
        self.closed_tabs.clear();
        self.file_tree = None;
        self.context_menu = None;
        self.rename_target = None;
        self.git_branch = None;
        self.git_branch_generation = self.git_branch_generation.wrapping_add(1);
        self.git_changes.clear();
        self.git_tab_changes.clear();
        self.all_workspace_files.clear();
        self.workspace_index_generation = self.workspace_index_generation.wrapping_add(1);
        self.fuzzy_finder.clear_folder();
        self.search_visible = false;
        self.search_query.clear();
        self.search_results.clear();
    }
}

/// what a message does, when it only makes sense on this machine
pub(super) fn local_only_action(message: &Message) -> Option<&'static str> {
    match message {
        Message::OpenFileOrFolder => Some("Opening a local file"),
        Message::OpenFolderDialog | Message::FolderOpened(_) => Some("Opening a local folder"),
        Message::SaveAs | Message::SaveCurrentFileAs(_) => Some("Save As"),
        Message::FileTreeReveal => Some("Revealing a file"),
        Message::ToggleSearch => Some("Workspace search"),
        _ => None,
    }
}

pub(super) fn unsaved_tab_count(tabs: &[Tab]) -> usize {
    tabs.iter()
        .filter(|tab| match &tab.kind {
            TabKind::Editor { code_editor, .. } => code_editor.is_modified(),
            _ => false,
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_tab(path: &str, content: &str) -> Tab {
        Tab {
            path: PathBuf::from(path),
            name: path.to_string(),
            kind: TabKind::Editor {
                code_editor: iced_code_editor::CodeEditor::new(content, "txt"),
                buffer: crate::features::editor_buffer::EditorBuffer::from_text(content),
            },
            autosave_requested_at: None,
            autosave_in_flight: false,
        }
    }

    #[test]
    fn test_local_only_action_blocks_local_dialogs_but_not_editing() {
        assert!(local_only_action(&Message::OpenFolderDialog).is_some());
        assert!(local_only_action(&Message::FolderOpened(PathBuf::from("/x"))).is_some());
        assert!(local_only_action(&Message::SaveAs).is_some());
        assert!(local_only_action(&Message::SaveFile).is_none());
        assert!(local_only_action(&Message::RemoteDisconnect).is_none());
    }

    #[test]
    fn test_unsaved_tab_count_only_counts_modified_editors() {
        let mut tabs = vec![editor_tab("/a", "a"), editor_tab("/b", "b")];
        if let TabKind::Editor { code_editor, .. } = &mut tabs[1].kind {
            let _ = code_editor.update(&iced_code_editor::Message::Paste("x".into()));
        }

        assert_eq!(unsaved_tab_count(&tabs), 1);
        assert_eq!(unsaved_tab_count(&tabs[..1]), 0);
    }
}
