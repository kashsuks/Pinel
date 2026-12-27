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

    /// the host this window is attached to once connected
    pub(super) fn connected_remote_target(&self) -> Option<&str> {
        self.remote
            .as_ref()
            .filter(|remote| remote.state == ConnectionState::Connected)
            .map(|remote| remote.target.as_str())
    }

    fn remote_session(&self) -> Option<SshSession> {
        self.remote
            .as_ref()
            .filter(|remote| remote.state == ConnectionState::Connected)
            .and_then(|remote| remote.session.clone())
    }

    pub(super) fn open_remote_folder_picker(&mut self) -> iced::Task<Message> {
        let Some((target, home)) = self.remote.as_ref().and_then(|remote| {
            let home = remote.home.clone()?;
            (remote.state == ConnectionState::Connected).then(|| (remote.target.clone(), home))
        }) else {
            self.notification = Some(Notification::error("Connect to a remote host first"));
            return iced::Task::none();
        };

        let recent =
            crate::config::recent_remotes::folders_for(&self.recent_remotes, &target).to_vec();
        self.remote_picker.open_folders(home, recent);
        iced::Task::batch([
            self.remote_picker_listing_task(),
            iced::widget::operation::focus(self.remote_picker.input_id.clone()),
        ])
    }

    /// lists the folder the picker's input points into, for autocompletion
    /// when it hasnt been listed yet
    pub(super) fn remote_picker_listing_task(&mut self) -> iced::Task<Message> {
        let Some(session) = self.remote_session() else {
            return iced::Task::none();
        };
        let Some(dir) = self.remote_picker.take_listing_request() else {
            return iced::Task::none();
        };
        let fs: crate::vfs::SharedFs = Arc::new(crate::vfs::RemoteFs::new(session));
        let list_dir = dir.clone();
        iced::Task::perform(
            crate::vfs::blocking(fs, move |fs| fs.read_dir(&list_dir)),
            move |result| Message::RemoteFolderListing(dir.clone(), result),
        )
    }

    pub(super) fn remote_picker_input_changed(&mut self, input: String) -> iced::Task<Message> {
        self.remote_picker.set_input(input, &self.recent_remotes);
        self.remote_picker_listing_task()
    }

    // what the picker row at `index` does
    pub(super) fn choose_remote_picker_row(&mut self, index: usize) -> iced::Task<Message> {
        self.remote_picker.selected = index;
        match self.remote_picker.selected_action() {
            Some(PickerAction::Connect(target)) => {
                self.remote_picker.close();
                self.connect_remote(target, None)
            },
            Some(PickerAction::OpenFolder(_)) if self.remote_link_down().is_some() => {
                self.notification = self.remote_link_down().map(Notification::error);
                iced::Task::none()
            },
            Some(PickerAction::OpenFolder(folder)) => {
                self.remote_picker.close();
                self.open_remote_folder(folder)
            },
            Some(PickerAction::Complete(input)) => iced::Task::batch([
                self.remote_picker_input_changed(input),
                iced::widget::operation::focus(self.remote_picker.input_id.clone()),
            ]),
            None => iced::Task::none(),
        }
    }

    /// starts connecting to `target`
    ///
    /// refused while local tabs have unsaved changes (they close when the
    /// window switches to the host) or while attached to another host
    pub(super) fn connect_remote(
        &mut self,
        target: String,
        folder: Option<PathBuf>,
    ) -> iced::Task<Message> {
        let target = remote::normalize_target(&target);
        if self.connected_remote_target() == Some(target.as_str()) {
            return match folder {
                Some(folder) => self.open_remote_folder(folder.to_string_lossy().into_owned()),
                None => self.open_remote_folder_picker(),
            };
        }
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

        self.remote = Some(RemoteWorkspace::connecting(target.clone(), folder));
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

        // tabs edited while the connection was being set up stay open,
        // opening a remote folder is refused until they're saved
        let unsaved = unsaved_tab_count(&self.tabs);
        if unsaved > 0 {
            self.notification = Some(Notification::error(format!(
                "Connected to {target}. Save or close {unsaved} modified tab(s) before opening a remote folder"
            )));
        } else {
            self.close_workspace();
            self.notification = Some(Notification::success(format!("Connected to {target}")));
        }

        // start in the remote home folder, ssh logs in there
        iced::Task::perform(
            Self::canonicalize_remote(session, ".".to_string()),
            move |result| Message::RemoteHomeResolved(target.clone(), result),
        )
    }

    async fn canonicalize_remote(session: SshSession, path: String) -> Result<PathBuf, String> {
        tokio::task::spawn_blocking(move || session.canonicalize(&path))
            .await
            .map_err(|e| e.to_string())
            .and_then(|result| result.map_err(|e| format!("{e:#}")))
    }

    pub(super) fn remote_home_resolved(
        &mut self,
        target: String,
        result: Result<PathBuf, String>,
    ) -> iced::Task<Message> {
        let Some(workspace) = self.remote.as_mut().filter(|r| r.target == target) else {
            return iced::Task::none();
        };
        let home = match result {
            Ok(home) => home,
            Err(err) => {
                self.notification = Some(Notification::error(format!(
                    "Can't find the remote home folder: {err}"
                )));
                PathBuf::from("/")
            },
        };
        workspace.home = Some(home);
        match workspace.pending_folder.take() {
            Some(folder) => self.open_remote_folder(folder.to_string_lossy().into_owned()),
            None => self.open_remote_folder_picker(),
        }
    }

    pub(super) fn open_remote_folder(&mut self, input: String) -> iced::Task<Message> {
        let Some((target, session, home)) = self.remote.as_ref().and_then(|remote| {
            Some((
                remote.target.clone(),
                remote.session.clone()?,
                remote.home.clone()?,
            ))
        }) else {
            return iced::Task::none();
        };
        let path = remote::expand_remote_path(&input, &home).to_string_lossy().into_owned();
        iced::Task::perform(Self::canonicalize_remote(session, path), move |result| {
            Message::RemoteFolderOpened(target.clone(), result)
        })
    }

    /// make the remote folder at `root` the workspace
    pub(super) fn remote_folder_opened(
        &mut self,
        target: String,
        result: Result<PathBuf, String>,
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
        let unsaved = unsaved_tab_count(&self.tabs);
        if unsaved > 0 {
            self.notification = Some(Notification::error(format!(
                "Save or close {unsaved} modified tab(s) before opening another folder"
            )));
            return iced::Task::none();
        }
        crate::config::recent_remotes::push_folder(&mut self.recent_remotes, &target, &root);
        if let Err(e) = crate::config::recent_remotes::save(&self.recent_remotes) {
            eprintln!("Failed to save recent remote folders: {e}");
        }

        self.close_workspace();
        let fs: crate::vfs::SharedFs = Arc::new(crate::vfs::RemoteFs::new(session));
        self.file_tree = Some(FileTree::new(root.clone(), fs));
        self.fuzzy_finder.remote = true;
        iced::Task::batch([
            self.load_tree_dirs_task(vec![root.clone()]),
            self.index_workspace_task(root),
        ])
    }

    /// checks the link off the UI thread, unless a check is running or the
    /// window isn't connected
    pub(super) fn remote_health_check_task(&mut self) -> iced::Task<Message> {
        let Some(workspace) = self.remote.as_mut() else {
            return iced::Task::none();
        };
        let Some(session) = workspace.start_health_check() else {
            return iced::Task::none();
        };
        let target = workspace.target.clone();
        iced::Task::perform(
            async move {
                tokio::task::spawn_blocking(move || session.check())
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|result| result.map_err(|e| format!("{e:#}")))
            },
            move |result| Message::RemoteHealthChecked(target.clone(), result),
        )
    }

    pub(super) fn remote_health_checked(&mut self, target: String, result: Result<(), String>) {
        let Some(workspace) = self.remote.as_mut().filter(|r| r.target == target) else {
            return;
        };
        if workspace.finish_health_check(result) {
            let reason = match &workspace.state {
                ConnectionState::Disconnected(reason) => reason.clone(),
                _ => String::new(),
            };
            self.notification = Some(Notification::error(format!(
                "Lost the connection to {target}: {reason}. Unsaved changes are kept; \
                 choose Reconnect from the status bar."
            )));
        }
    }

    /// when a remote read or write fails, checks whether the link is down
    /// so the window can show it as disconnected
    pub(super) fn after_remote_io_error(&mut self) -> iced::Task<Message> {
        if self.workspace_fs().is_remote() {
            self.remote_health_check_task()
        } else {
            iced::Task::none()
        }
    }

    // only blocks when the open workspace is on the host, local tabs still
    // save normally while the first connection is set up
    pub(super) fn remote_save_blocked(&self) -> Option<String> {
        if !self.workspace_fs().is_remote() {
            return None;
        }
        self.remote_link_down()
    }

    fn remote_link_down(&self) -> Option<String> {
        let remote = self.remote.as_ref()?;
        (!remote.is_connected())
            .then(|| format!("Not connected to {}. Reconnect to save.", remote.target))
    }

    pub(super) fn reconnect_remote(&mut self) -> iced::Task<Message> {
        let Some(target) = self.remote.as_mut().and_then(RemoteWorkspace::begin_reconnect) else {
            return iced::Task::none();
        };
        self.notification = Some(Notification::info(format!("Reconnecting to {target}...")));
        iced::Task::perform(remote::connect(target.clone()), move |result| {
            Message::RemoteReconnected(target.clone(), result)
        })
    }

    /// takes in a reconnect where on succeess the tree reads through the new
    /// connection and pending autosves go out again
    pub(super) fn remote_reconnected(
        &mut self,
        target: String,
        result: Result<SshSession, String>,
    ) -> iced::Task<Message> {
        let Some(workspace) = self.remote.as_mut().filter(|r| r.target == target) else {
            return iced::Task::none();
        };
        let error = result.as_ref().err().cloned();
        let Some(session) = workspace.finish_reconnect(result) else {
            self.notification = Some(Notification::error(format!(
                "Couldn't reconnect to {target}: {}",
                error.unwrap_or_default()
            )));
            return iced::Task::none();
        };
        self.notification = Some(Notification::success(format!("Reconnected to {target}")));
        match self.file_tree.as_mut() {
            Some(tree) => {
                tree.set_fs(Arc::new(crate::vfs::RemoteFs::new(session)));
                self.refresh_file_tree()
            },
            None => iced::Task::none(),
        }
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
        Message::SaveAs | Message::SaveCurrentFileAs(..) => Some("Save As"),
        Message::FileTreeReveal => Some("Revealing a file"),
        Message::ToggleSearch => Some("Workspace search"),
        _ => None,
    }
}

pub(super) fn tab_is_unsaved(tab: &Tab) -> bool {
    matches!(&tab.kind, TabKind::Editor { code_editor, .. } if code_editor.is_modified())
}

pub(super) fn unsaved_tab_count(tabs: &[Tab]) -> usize {
    tabs.iter().filter(|tab| tab_is_unsaved(tab)).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor_tab(path: &str, content: &str) -> Tab {
        Tab {
            id: TabId::next(),
            path: PathBuf::from(path),
            name: path.to_string(),
            kind: TabKind::Editor {
                code_editor: iced_code_editor::CodeEditor::new(content, "txt"),
                buffer: crate::features::editor_buffer::EditorBuffer::from_text(content),
            },
            autosave_requested_at: None,
            autosave_in_flight: false,
            plugin_edited: false,
            disk_mtime: None,
            disk_conflict: Default::default(),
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
