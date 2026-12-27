use std::path::Path;

use iced_code_editor::Message as EditorMessage;
use rodio::Source;

use super::view_tabs::scroll_editor_tabs_by;
use super::*;
use crate::autocomplete::engine::Autocomplete;
use crate::features::markdown_link::PreviewLink;

impl App {
    /// The directory used to refresh status for the workspace or the active standalone file.
    pub(super) fn git_status_directory(&self) -> Option<&Path> {
        // git should run locally
        if self.is_remote() {
            return None;
        }
        self.file_tree.as_ref().map(|tree| tree.root.as_path()).or_else(|| {
            let tab = self.active_tab.and_then(|index| self.tabs.get(index))?;
            tab.path.is_absolute().then_some(tab.path.as_path())?.parent()
        })
    }

    fn update_tab_drag_target(&mut self) {
        if let Some(index) = self.tab_drag_index {
            let offset =
                self.last_cursor_position.x + self.tab_bar_scroll_x - self.tab_drag_start_x;
            let widths = (0..self.tabs.len()).map(|slot| self.editor_tab_width(slot));
            self.tab_drag_target = Some(tab_drop_index(widths, index, offset));
        }
    }

    /// Walks `root` for the search and fuzzy finder file lists off the UI
    /// thread, tagging the result with a fresh generation so stale walks are
    /// dropped.
    pub(super) fn index_workspace_task(&mut self, root: PathBuf) -> iced::Task<Message> {
        self.workspace_index_generation = self.workspace_index_generation.wrapping_add(1);
        let generation = self.workspace_index_generation;
        let fs = self.workspace_fs();
        iced::Task::perform(
            async move {
                let walk_root = root.clone();
                let result = tokio::task::spawn_blocking(move || {
                    if fs.is_remote() {
                        // one remote find feeds both lists
                        let files = fs.walk_files(&walk_root).unwrap_or_default();
                        return index_from_walk(&walk_root, files);
                    }
                    (
                        crate::features::search::collect_all_files(&walk_root),
                        crate::features::fuzzy_finder::scan_folder(&walk_root),
                    )
                })
                .await
                .map_err(|e| e.to_string());
                (generation, root, result)
            },
            |(generation, root, result)| Message::WorkspaceIndexed(generation, root, result),
        )
    }

    /// Lists each of `dirs` in the open file tree off the UI thread. Each
    /// listing comes back as its own [`Message::FileTreeLoaded`].
    pub(super) fn load_tree_dirs_task(&self, dirs: Vec<PathBuf>) -> iced::Task<Message> {
        let Some(tree) = self.file_tree.as_ref() else {
            return iced::Task::none();
        };
        let tasks = dirs.into_iter().map(|dir| {
            let fs = tree.fs();
            let root = tree.root.clone();
            iced::Task::perform(
                async move {
                    let list_dir = dir.clone();
                    let listing = tokio::task::spawn_blocking(move || fs.read_dir(&list_dir))
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|result| result.map_err(|e| e.to_string()));
                    (root, dir, listing)
                },
                |(root, dir, listing)| Message::FileTreeLoaded(root, dir, listing),
            )
        });
        iced::Task::batch(tasks)
    }

    /// Re-lists the open file tree's root and expanded folders.
    pub(super) fn refresh_file_tree(&mut self) -> iced::Task<Message> {
        let dirs = match self.file_tree.as_mut() {
            Some(tree) => tree.refresh(),
            None => return iced::Task::none(),
        };
        self.load_tree_dirs_task(dirs)
    }

    /// Reads the open folder's git branch for the status bar off the UI
    /// thread.
    ///
    /// Does nothing with no folder open, or while an earlier read is still
    /// running. The result carries a fresh generation and the folder it read,
    /// so it can be dropped if the folder changes before it lands.
    fn git_branch_task(&mut self) -> iced::Task<Message> {
        let Some(root) = self
            .git_status_directory()
            .and(self.file_tree.as_ref())
            .map(|tree| tree.root.clone())
        else {
            return iced::Task::none();
        };
        if !self.git_branch_guard.try_start() {
            return iced::Task::none();
        }
        self.git_branch_generation = self.git_branch_generation.wrapping_add(1);
        let generation = self.git_branch_generation;
        iced::Task::perform(
            async move {
                let branch = crate::features::git::load_branch_async(root.clone()).await;
                (generation, root, branch)
            },
            |(generation, root, branch)| Message::GitBranchLoaded(generation, root, branch),
        )
    }

    fn should_confirm_sensitive_open(path: &std::path::Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name == ".env" || name.starts_with(".env."))
    }

    fn is_markdown_path(path: &std::path::Path) -> bool {
        matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("md" | "markdown" | "mdown" | "mdx")
        )
    }

    fn is_image_path(path: &std::path::Path) -> bool {
        matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
        )
    }

    #[allow(dead_code)]
    fn is_video_path(path: &std::path::Path) -> bool {
        matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("mp4" | "mkv" | "mov" | "avi" | "webm")
        )
    }

    #[cfg(feature = "video")]
    fn prepend_env_paths(
        key: &str,
        separator: char,
        candidates: impl IntoIterator<Item = std::path::PathBuf>,
    ) {
        let mut paths: Vec<std::path::PathBuf> =
            candidates.into_iter().filter(|path| path.exists()).collect();

        if let Some(existing) = std::env::var_os(key) {
            paths.extend(std::env::split_paths(&existing));
        }

        let mut deduped: Vec<std::path::PathBuf> = Vec::new();
        for path in paths {
            if !deduped.iter().any(|existing| existing == &path) {
                deduped.push(path);
            }
        }

        let value = deduped
            .iter()
            .map(|path| path.to_string_lossy())
            .collect::<Vec<_>>()
            .join(&separator.to_string());
        if !value.is_empty() {
            std::env::set_var(key, value);
        }
    }

    #[cfg(feature = "video")]
    fn configure_video_runtime() {
        use std::path::PathBuf;

        let homebrew = PathBuf::from("/opt/homebrew");
        if !homebrew.exists() {
            return;
        }

        let gstreamer_prefix = homebrew.join("opt/gstreamer");
        let glib_prefix = homebrew.join("opt/glib");

        Self::prepend_env_paths(
            "DYLD_FALLBACK_LIBRARY_PATH",
            ':',
            [
                glib_prefix.join("lib"),
                gstreamer_prefix.join("lib"),
                homebrew.join("lib"),
            ],
        );
        Self::prepend_env_paths(
            "GI_TYPELIB_PATH",
            ':',
            [
                glib_prefix.join("lib/girepository-1.0"),
                gstreamer_prefix.join("lib/girepository-1.0"),
            ],
        );
        Self::prepend_env_paths(
            "PKG_CONFIG_PATH",
            ':',
            [
                glib_prefix.join("lib/pkgconfig"),
                gstreamer_prefix.join("lib/pkgconfig"),
                homebrew.join("lib/pkgconfig"),
            ],
        );
        Self::prepend_env_paths(
            "GST_PLUGIN_SYSTEM_PATH_1_0",
            ':',
            [
                gstreamer_prefix.join("lib/gstreamer-1.0"),
                homebrew.join("lib/gstreamer-1.0"),
            ],
        );
        Self::prepend_env_paths("PATH", ':', [homebrew.join("bin"), homebrew.join("sbin")]);

        let scanner = gstreamer_prefix.join("libexec/gstreamer-1.0/gst-plugin-scanner");
        if scanner.exists() {
            std::env::set_var("GST_PLUGIN_SCANNER", scanner);
        }
    }

    fn is_audio_path(path: &std::path::Path) -> bool {
        matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("mp3" | "wav" | "ogg" | "flac" | "aac")
        )
    }

    /// Whether `path` opens in a media tab rather than as text. Video only
    /// counts when the `video` feature is on; without it a video file goes
    /// through the text path and is refused as unreadable.
    fn is_media_path(path: &std::path::Path) -> bool {
        Self::is_image_path(path)
            || (cfg!(feature = "video") && Self::is_video_path(path))
            || Self::is_audio_path(path)
    }

    /// Gives up on opening `path`: shows `message` as a toast and drops any
    /// tab focus, cursor restore or definition jump queued for it.
    fn abandon_open(&mut self, path: &Path, message: String) {
        self.notification = Some(Notification::error(message));
        if self.pending_active_tab_path.as_deref() == Some(path) {
            self.pending_active_tab_path = None;
        }
        self.pending_cursor_restores.remove(path);
        if self
            .pending_definition_jump
            .as_ref()
            .is_some_and(|(jump_path, _)| jump_path == path)
        {
            self.pending_definition_jump = None;
        }
    }

    fn active_tab_supports_markdown_preview(&self) -> bool {
        self.active_tab.and_then(|idx| self.tabs.get(idx)).is_some_and(|tab| {
            matches!(tab.kind, TabKind::Editor { .. }) && Self::is_markdown_path(&tab.path)
        })
    }

    fn sync_markdown_preview_from_active_editor(&mut self) {
        let Some(preview) = self.markdown_preview.as_mut() else {
            return;
        };

        let Some(idx) = self.active_tab else {
            return;
        };

        let Some(tab) = self.tabs.get(idx) else {
            return;
        };

        if preview.source_path != tab.path {
            return;
        }

        if let TabKind::Editor {
            ref code_editor, ..
        } = tab.kind
        {
            preview.state = frostmark::MarkState::with_html_and_markdown(&code_editor.content());
        }
    }

    /// Opens the card for `hash` beside the cursor and starts reading its details.
    fn show_git_card(&mut self, hash: String) -> iced::Task<Message> {
        self.git_card = Some(GitCard {
            hash: hash.clone(),
            anchor: self.last_cursor_position,
        });
        self.fetch_commit_detail(hash)
    }

    /// Starts reading a commit's details unless they are cached or already on their way.
    pub(super) fn fetch_commit_detail(&mut self, hash: String) -> iced::Task<Message> {
        if self.git_commit_details.contains_key(&hash)
            || !self.git_detail_loading.insert(hash.clone())
        {
            return iced::Task::none();
        }
        let root = self.file_tree.as_ref().map(|t| t.root.clone());
        iced::Task::perform(
            crate::features::git_commit::load_commit_detail_async(root, hash.clone()),
            move |detail| Message::GitCommitDetailLoaded(hash.clone(), detail),
        )
    }

    /// Writes the window size to disk if it changed since the last write.
    fn flush_window_size(&mut self) {
        if self.window_size_dirty {
            self.window_size_dirty = false;
            // a failed size save is non-fatal and the next save retries
            let _ = self.save_preferences();
        }
    }

    /// Closes the card after a short grace period, unless the cursor comes back.
    fn schedule_git_card_hide(&mut self) -> iced::Task<Message> {
        self.git_hover_token = self.git_hover_token.wrapping_add(1);
        let token = self.git_hover_token;
        iced::Task::perform(
            async move {
                tokio::time::sleep(GIT_CARD_CLOSE_DELAY).await;
                token
            },
            Message::GitCardHide,
        )
    }

    /// The tab title for a commit: its short hash and a cut-down subject.
    fn commit_tab_name(&self, hash: &str) -> String {
        let short = &hash[..hash.len().min(7)];
        match self.git_history.iter().find(|c| c.hash == hash) {
            Some(commit) => {
                format!(
                    "{short} {}",
                    crate::ui::git_graph::truncate_subject(&commit.subject, 24)
                )
            },
            None => short.to_string(),
        }
    }

    pub(super) fn workspace_fs(&self) -> crate::vfs::SharedFs {
        self.file_tree.as_ref().map(FileTree::fs).unwrap_or_else(crate::vfs::local)
    }

    pub(super) fn open_path_task(path: PathBuf) -> iced::Task<Message> {
        Self::open_path_task_on(crate::vfs::local(), path)
    }

    pub(super) fn open_workspace_path_task(&mut self, path: PathBuf) -> iced::Task<Message> {
        let fs = self.workspace_fs();
        if fs.is_remote() && Self::is_media_path(&path) {
            let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
            self.notification = Some(Notification::error(format!(
                "Can't preview {name}: media files on a remote host aren't supported yet"
            )));
            return iced::Task::none();
        }
        Self::open_path_task_on(fs, path)
    }

    fn open_path_task_on(fs: crate::vfs::SharedFs, path: PathBuf) -> iced::Task<Message> {
        iced::Task::perform(
            async move {
                // media tabs never use the so skip reading them
                let (content, mtime) = if Self::is_media_path(&path) {
                    (Ok(String::new()), None)
                } else {
                    disk_sync::read_with_mtime(fs, path.clone()).await
                };
                (path, content, mtime)
            },
            |(path, content, mtime)| Message::FileOpened(path, content, mtime),
        )
    }

    fn queue_autosave_for_active_tab(&mut self) {
        let Some(idx) = self.active_tab else {
            return;
        };

        let Some(tab) = self.tabs.get_mut(idx) else {
            return;
        };

        if matches!(tab.kind, TabKind::Editor { .. }) {
            tab.autosave_requested_at = Some(Instant::now());
        }
    }

    fn autosave_task_for_tab(&mut self, idx: usize) -> iced::Task<Message> {
        let fs = self.workspace_fs();
        let Some(tab) = self.tabs.get_mut(idx) else {
            return iced::Task::none();
        };

        let TabKind::Editor { code_editor, .. } = &tab.kind else {
            return iced::Task::none();
        };

        if tab.autosave_in_flight {
            return iced::Task::none();
        }

        if tab.path == Path::new("untitled")
            || !code_editor.is_modified()
            || tab.disk_conflict != disk_sync::DiskConflict::None
            || tab.plugin_edited
        {
            tab.autosave_requested_at = None;
            return iced::Task::none();
        }

        tab.autosave_in_flight = true;

        let path = tab.path.clone();
        let saved_content = code_editor.content();
        let write_path = path.clone();
        let write_content = saved_content.clone();
        let expected = tab.disk_mtime;

        iced::Task::perform(
            async move {
                let result =
                    disk_sync::write_guarded_on(fs, write_path, write_content, expected).await;
                (path, saved_content, result)
            },
            |(path, saved_content, result)| Message::AutosaveFinished(path, saved_content, result),
        )
    }

    fn check_tabs_on_disk_task(&self) -> iced::Task<Message> {
        let paths: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter(|tab| {
                matches!(tab.kind, TabKind::Editor { .. })
                    && tab.disk_mtime.is_some()
                    && tab.disk_conflict == disk_sync::DiskConflict::None
            })
            .map(|tab| tab.path.clone())
            .collect();
        if paths.is_empty() {
            return iced::Task::none();
        }
        iced::Task::perform(
            disk_sync::stat_all(self.workspace_fs(), paths),
            Message::DiskMtimesCheck,
        )
    }

    fn reload_tab_task(
        fs: crate::vfs::SharedFs,
        path: PathBuf,
        discard_edits: bool,
    ) -> iced::Task<Message> {
        iced::Task::perform(
            async move {
                let (content, mtime) = disk_sync::read_with_mtime(fs, path.clone()).await;
                (path, content, mtime)
            },
            move |(path, content, mtime)| {
                Message::FileReloaded(path, content, mtime, discard_edits)
            },
        )
    }

    fn ask_disk_conflict(&mut self, path: &Path) -> iced::Task<Message> {
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
            return iced::Task::none();
        };
        tab.autosave_in_flight = false;
        tab.autosave_requested_at = None;
        if tab.disk_conflict == disk_sync::DiskConflict::Asking {
            return iced::Task::none();
        }
        tab.disk_conflict = disk_sync::DiskConflict::Asking;
        let path = path.to_path_buf();
        iced::Task::perform(disk_sync::ask_conflict(tab.name.clone()), move |choice| {
            Message::DiskConflictResolved(path.clone(), choice)
        })
    }

    /// Blurs the active editor so keys the palette's input doesn't consume
    /// (arrows, Enter, Home/End...) don't also move the editor cursor.
    pub(super) fn blur_editor_for_palette(&mut self) {
        if let Some(TabKind::Editor {
            ref mut code_editor,
            ..
        }) = self.active_tab.and_then(|idx| self.tabs.get_mut(idx)).map(|t| &mut t.kind)
        {
            code_editor.lose_focus();
        }
    }

    /// Closes the command palette and hands keyboard focus back to the
    /// editor, unless the terminal owns focus.
    fn close_command_palette(&mut self) {
        self.command_palette.close();
        if self.terminal_open && self.focused_pane == FocusPane::Terminal {
            return;
        }
        if let Some(TabKind::Editor {
            ref mut code_editor,
            ..
        }) = self.active_tab.and_then(|idx| self.tabs.get_mut(idx)).map(|t| &mut t.kind)
        {
            code_editor.request_focus();
            let _ = code_editor.update(&EditorMessage::CanvasFocusGained);
        }
    }

    pub(super) fn vim_refresh_cursor_style(&mut self) {
        if self.terminal_open && self.focused_pane == FocusPane::Terminal {
            if let Some(idx) = self.active_tab {
                if let Some(tab) = self.tabs.get_mut(idx) {
                    if let TabKind::Editor {
                        ref mut code_editor,
                        ..
                    } = tab.kind
                    {
                        code_editor.lose_focus();
                    }
                }
            }
            return;
        }

        if let Some(idx) = self.active_tab {
            if let Some(tab) = self.tabs.get_mut(idx) {
                if let TabKind::Editor {
                    ref code_editor, ..
                } = tab.kind
                {
                    code_editor.request_focus();
                }
            }
        }
    }

    pub(super) fn toggle_terminal_panel(&mut self) -> iced::Task<Message> {
        if self.terminal_pane.is_none() {
            // the terminal is local so a remote folder isnt its directory
            if let Some(tree) = self.file_tree.as_ref().filter(|_| self.remote.is_none()) {
                self.terminal.set_directory(tree.root.clone());
            }
            self.terminal.toggle();
            return iced::Task::none();
        }

        self.terminal_open = !self.terminal_open;
        self.focused_pane = if self.terminal_open {
            FocusPane::Terminal
        } else {
            FocusPane::Editor
        };
        self.vim_refresh_cursor_style();

        if self.terminal_open {
            if let Some(term) = &self.terminal_pane {
                return iced::widget::operation::focus(term.widget_id().clone());
            }
        }

        iced::Task::none()
    }

    /// Closes the tab at `idx`, releasing its resources and keeping
    /// `active_tab` pointing at a valid tab. Out-of-range indices are a no-op.
    pub(super) fn close_tab(&mut self, idx: usize, remember: bool) {
        if idx >= self.tabs.len() {
            return;
        }
        let path = self.tabs[idx].path.clone();
        if remember {
            self.record_closed_tab(idx);
        }
        if let TabKind::Editor {
            ref mut code_editor,
            ..
        } = self.tabs[idx].kind
        {
            code_editor.detach_lsp();
        }
        if let TabKind::Audio { ref sink, .. } = self.tabs[idx].kind {
            if let Some(s) = sink.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                s.stop();
            }
        }
        if self
            .markdown_preview
            .as_ref()
            .is_some_and(|preview| preview.source_path == path)
        {
            self.markdown_preview = None;
        }
        self.lsp_diagnostics.remove(&path);
        self.lsp_server_keys.remove(&path);
        // Servers are shared by every tab in a project, so one only stops
        // when the last tab using it closes.
        self.lsp.stop_unused_servers(
            self.lsp_server_keys.iter().map(|(path, key)| (*key, path.parent())),
        );
        self.tab_drag_index = None;
        self.tab_drag_target = None;
        self.tab_pointer_press = None;
        self.tab_hover_index = None;
        self.tabs.remove(idx);
        self.active_tab = active_tab_after_close(self.active_tab, idx, self.tabs.len());
        self.lsp_overlay = iced_code_editor::LspOverlayState::new();
        self.pending_hover_request = None;
        self.vim_refresh_cursor_style();
    }

    fn close_tab_and_select(&mut self, idx: usize) -> iced::Task<Message> {
        let was_active = self.active_tab == Some(idx);
        self.close_tab(idx, true);
        if let Some(next) = self.active_tab.filter(|_| was_active) {
            return self.update_message(Message::TabSelected(next));
        }
        iced::Task::none()
    }

    async fn confirm_discard(title: &'static str, description: String) -> bool {
        rfd::AsyncMessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(title)
            .set_description(description)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            .await
            == rfd::MessageDialogResult::Yes
    }

    fn delete_remote_entry_task(
        fs: crate::vfs::SharedFs,
        path: PathBuf,
        is_dir: bool,
    ) -> iced::Task<Message> {
        iced::Task::perform(
            async move {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.display().to_string());
                let answer = rfd::AsyncMessageDialog::new()
                    .set_level(rfd::MessageLevel::Warning)
                    .set_title("Delete on remote host")
                    .set_description(format!(
                        "Delete \"{name}\" permanently? Remote files can't be moved to the trash, so this cannot be undone."
                    ))
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    .await;
                if answer != rfd::MessageDialogResult::Yes {
                    return (path, false);
                }
                let remove_path = path.clone();
                let removed = crate::vfs::blocking(fs, move |fs| fs.remove(&remove_path, is_dir))
                    .await
                    .is_ok();
                (path, removed)
            },
            |(path, removed)| Message::FileTreeDeleted(path, removed),
        )
    }

    fn create_file_tree_entry(&mut self, is_folder: bool) -> iced::Task<Message> {
        let Some(target) = self.context_menu.take() else {
            return iced::Task::none();
        };

        let parent_dir = if target.is_dir {
            target.path.clone()
        } else {
            target.path.parent().map(Path::to_path_buf).unwrap_or(target.path.clone())
        };

        iced::Task::perform(
            crate::vfs::blocking(self.workspace_fs(), move |fs| {
                crate::features::file_tree::create_untitled_entry(fs, &parent_dir, is_folder)
            }),
            move |result| Message::FileTreeEntryCreated(is_folder, result),
        )
    }

    /// Applies a single application message and returns follow-up async work.
    ///
    /// # Arguments
    ///
    /// * `message` - The event to process.
    #[allow(clippy::arc_with_non_send_sync)]
    pub fn update(&mut self, message: Message) -> iced::Task<Message> {
        let previous = (
            self.active_tab,
            self.tabs.len(),
            self.settings_open,
            self.startup_page_open,
        );
        let task = self.update_message(message);
        let active_chat = self
            .active_chat_session
            .as_ref()
            .and_then(|id| self.chat_sessions.iter().find(|s| &s.id == id));
        self.chat_markdown.sync(active_chat);
        let current = (
            self.active_tab,
            self.tabs.len(),
            self.settings_open,
            self.startup_page_open,
        );
        let task = if previous != current && !self.settings_open && !self.startup_page_open {
            if let Some(index) = self.active_tab {
                iced::Task::batch([task, self.reveal_editor_tab(index)])
            } else {
                self.tab_bar_scroll_x = 0.0;
                task
            }
        } else {
            task
        };
        let task = iced::Task::batch([task, self.raise_script_events()]);
        self.sync_activity_state(task)
    }

    /// Diffs the current active tab / workspace against `self.activity_state`
    /// after every message, regardless of which of the many code paths
    /// changed `active_tab` or the open folder. This is the single funnel
    /// point: consumers don't need their own hook at each call site — they
    /// just react to `Message::ActiveFileChanged` when it fires.
    fn sync_activity_state(&mut self, task: iced::Task<Message>) -> iced::Task<Message> {
        let active_path =
            self.active_tab.and_then(|idx| self.tabs.get(idx)).map(|tab| tab.path.clone());

        let workspace_name = self
            .file_tree
            .as_ref()
            .and_then(|tree| tree.root.file_name())
            .and_then(|name| name.to_str())
            .map(|name| name.to_string());

        if self.activity_state.update(active_path, workspace_name) {
            iced::Task::batch([task, iced::Task::done(Message::ActiveFileChanged)])
        } else {
            task
        }
    }

    /// Pushes the current file/workspace to Discord if it differs from what
    /// was last sent. The `start` timestamp is only recomputed when we
    /// actually send - Discord animates the elapsed counter locally from
    /// that single value, it doesn't need repeated updates to keep ticking.
    fn sync_discord_presence(&mut self) {
        let client = self
            .discord_rpc_client
            .get_or_insert_with(crate::discord_rpc::DiscordRpcClient::new);

        if !client.is_connected() {
            // Covers both "Discord wasnt running last time we tried"
            // and the app just started with this already on case
            client.connect();
        }

        if !client.is_connected() {
            return;
        }

        let current = (
            self.activity_state.path.clone(),
            self.activity_state.workspace_name.clone(),
        );

        if self.discord_rpc_last_sent.as_ref() == Some(&current) {
            return;
        }

        let elapsed = self.activity_state.since.elapsed();
        let started_at_unix_ms = std::time::SystemTime::now()
            .checked_sub(elapsed)
            .and_then(|started_at| started_at.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);

        let file_name = self.activity_state.path.as_ref().map(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.to_string_lossy().to_string())
        });
        let (details, icon_key) = presence_details(file_name.as_deref());
        let state = self
            .activity_state
            .workspace_name
            .as_deref()
            .map(|name| format!("Workspace: {name}"));

        let icon_text = prettify_icon_key(icon_key);
        let large_image = Some(crate::discord_rpc::LargeImage {
            key: icon_key,
            text: &icon_text,
        });

        if client.set_presence(&details, state.as_deref(), large_image, started_at_unix_ms) {
            self.discord_rpc_last_sent = Some(current);
        }
    }

    pub(super) fn update_message(&mut self, message: Message) -> iced::Task<Message> {
        if self.is_remote() {
            if let Some(action) = super::remote::local_only_action(&message) {
                self.notification = Some(Notification::error(format!(
                    "{action} isn't available while attached to a remote host"
                )));
                return iced::Task::none();
            }
        }
        if matches!(
            message,
            Message::RemoteOpenFolderPicker | Message::RemoteDisconnect | Message::RemoteReconnect
        ) {
            self.remote_menu_open = false;
        }
        match message {
            Message::RemoteHealthTick => self.remote_health_check_task(),
            Message::RemoteHealthChecked(target, result) => {
                self.remote_health_checked(target, result);
                iced::Task::none()
            },
            Message::RemoteReconnect => self.reconnect_remote(),
            Message::RemoteReconnected(target, result) => self.remote_reconnected(target, result),
            Message::RemoteMenuToggle => {
                self.remote_menu_open = !self.remote_menu_open && self.is_remote();
                iced::Task::none()
            },
            Message::RemoteConnectStart => self.open_remote_host_picker(),
            Message::RemotePickerInputChanged(input) => self.remote_picker_input_changed(input),
            Message::RemoteConnect(target, folder) => self.connect_remote(target, folder),
            Message::RemotePickerChoose(index) => self.choose_remote_picker_row(index),
            Message::RemoteConnected(target, result) => self.remote_connected(target, result),
            Message::RemoteHomeResolved(target, result) => {
                self.remote_home_resolved(target, result)
            },
            Message::RemoteOpenFolderPicker => self.open_remote_folder_picker(),
            Message::RemoteFolderListing(dir, result) => {
                // a failed listing just means no completions for that folder
                if let Ok(entries) = result {
                    self.remote_picker.apply_listing(dir, entries);
                }
                iced::Task::none()
            },
            Message::RemoteFolderOpened(target, result) => {
                self.remote_folder_opened(target, result)
            },
            Message::RemoteDisconnect => self.disconnect_remote(),
            Message::ModifierStateChanged(modifiers) => {
                self.modifier_state = modifiers;
                iced::Task::none()
            },
            Message::FocusEditor => {
                self.focused_pane = FocusPane::Editor;
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor {
                            ref code_editor, ..
                        } = tab.kind
                        {
                            code_editor.request_focus();
                        }
                    }
                }
                iced::Task::none()
            },
            Message::FocusTerminal => {
                if !self.terminal_open {
                    return iced::Task::none();
                }
                self.focused_pane = FocusPane::Terminal;
                if let Some(term) = &self.terminal_pane {
                    return iced::widget::operation::focus(term.widget_id().clone());
                }
                iced::Task::none()
            },
            Message::CodeEditorEvent(event) => {
                if let EditorMessage::JumpClick(point) = &event {
                    if self.lsp_enabled {
                        if let Some(tab) = self.active_tab.and_then(|idx| self.tabs.get_mut(idx)) {
                            if let TabKind::Editor {
                                ref mut code_editor,
                                ..
                            } = tab.kind
                            {
                                code_editor.lsp_request_definition_at(*point);
                            }
                        }
                    }
                    return iced::Task::none();
                }
                if matches!(event, EditorMessage::CharacterInput(_))
                    && (self.modifier_state.command() || self.modifier_state.control())
                {
                    return iced::Task::none();
                }

                // Autocomplete keyboard navigation — intercept before editor processing
                if self.autocomplete.active && !self.lsp_enabled {
                    if let EditorMessage::ArrowKey(dir, false) = &event {
                        match dir {
                            iced_code_editor::ArrowDirection::Up => {
                                self.autocomplete.select_previous();
                                return iced::Task::none();
                            },
                            iced_code_editor::ArrowDirection::Down => {
                                self.autocomplete.select_next();
                                return iced::Task::none();
                            },
                            _ => {},
                        }
                    }
                }

                if let Some(idx) = self.active_tab {
                    let mut mapped_task: Option<iced::Task<Message>> = None;
                    let mut lsp_path: Option<PathBuf> = None;
                    let mut lsp_content: Option<String> = None;
                    let mut cursor_sync: Option<(EditorMessage, String, String)> = None;
                    let mut autocomplete_refresh: Option<(EditorMessage, String, PathBuf)> = None;
                    let manual_cursor_update: Option<(usize, usize)> = None;
                    let mut hover_candidate: Option<(
                        PathBuf,
                        iced_code_editor::LspPosition,
                        iced::Point,
                    )> = None;
                    let _cursor_line_before = self.cursor_line;

                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ref mut buffer,
                        } = tab.kind
                        {
                            // Accept local autocomplete on Enter
                            if !self.lsp_enabled
                                && self.autocomplete.active
                                && !self.autocomplete.suggestions.is_empty()
                                && matches!(event, EditorMessage::Enter)
                            {
                                if let Some(suggestion) = self.autocomplete.get_selected().cloned()
                                {
                                    let prefix_len = self.autocomplete.prefix.chars().count();
                                    for _ in 0..prefix_len {
                                        let _ = code_editor.update(&EditorMessage::Backspace);
                                    }
                                    for ch in suggestion.text.chars() {
                                        let _ =
                                            code_editor.update(&EditorMessage::CharacterInput(ch));
                                    }
                                    let after = code_editor.content();
                                    buffer.set_text(&after);
                                    let (line_idx, col_idx) = code_editor.cursor_position();
                                    self.cursor_line = line_idx + 1;
                                    self.cursor_col = col_idx + 1;
                                    self.autocomplete.cancel();
                                    lsp_path = Some(tab.path.clone());
                                    lsp_content = Some(after);
                                    mapped_task = Some(iced::Task::none());
                                }
                            }

                            // Accept LSP completion on Enter
                            if mapped_task.is_none()
                                && self.lsp_overlay.completion_visible
                                && matches!(event, EditorMessage::Enter)
                            {
                                if let Some(selected) = self.lsp_overlay.selected_item() {
                                    let content = code_editor.content();
                                    let line = content
                                        .lines()
                                        .nth(self.cursor_line.saturating_sub(1))
                                        .unwrap_or("");
                                    let prefix = word_prefix_before(line, self.cursor_col);
                                    let prefix_len = prefix.chars().count();
                                    for _ in 0..prefix_len {
                                        let _ = code_editor.update(&EditorMessage::Backspace);
                                    }
                                    for ch in selected.chars() {
                                        let _ =
                                            code_editor.update(&EditorMessage::CharacterInput(ch));
                                    }
                                    let after = code_editor.content();
                                    buffer.set_text(&after);
                                    let (line_idx, col_idx) = code_editor.cursor_position();
                                    self.cursor_line = line_idx + 1;
                                    self.cursor_col = col_idx + 1;
                                    self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                                    self.autocomplete.cancel();
                                    lsp_path = Some(tab.path.clone());
                                    lsp_content = Some(after);
                                    mapped_task = Some(iced::Task::none());
                                }
                            }

                            if mapped_task.is_none() {
                                let before = code_editor.content();
                                let mut tasks = Vec::new();
                                let task = code_editor.update(&event);
                                tasks.push(task);
                                let after = code_editor.content();
                                buffer.set_text(&after);
                                lsp_path = Some(tab.path.clone());
                                lsp_content = Some(after.clone());
                                cursor_sync = Some((event.clone(), before.clone(), after.clone()));
                                if !self.lsp_enabled {
                                    autocomplete_refresh =
                                        Some((event.clone(), after.clone(), tab.path.clone()));
                                }
                                if let EditorMessage::MouseHover(point) = event {
                                    if self.lsp_enabled {
                                        if let Some((position, anchor_point)) =
                                            code_editor.lsp_hover_anchor_at_point(point)
                                        {
                                            hover_candidate =
                                                Some((tab.path.clone(), position, anchor_point));
                                        }
                                    }
                                }

                                mapped_task =
                                    Some(iced::Task::batch(tasks).map(Message::CodeEditorEvent));
                            }
                        }
                    }

                    if let Some((ref event, ref before, ref after)) = cursor_sync {
                        self.sync_cursor_from_editor_event(event, before, after);

                        if before != after {
                            self.queue_autosave_for_active_tab();
                            self.schedule_symbol_refresh(super::SYMBOL_REFRESH_DELAY);
                        }
                    }
                    if !matches!(event, EditorMessage::MouseHover(_)) {
                        self.pending_hover_request = None;
                        if !self.lsp_overlay.hover_interactive {
                            self.lsp_overlay.clear_hover();
                        }
                    }
                    // For mouse events, read cursor position directly from editor
                    if matches!(
                        cursor_sync.as_ref().map(|(e, _, _)| e),
                        Some(EditorMessage::MouseClick(_)) | Some(EditorMessage::MouseDrag(_))
                    ) {
                        if let Some(idx2) = self.active_tab {
                            if let Some(tab) = self.tabs.get(idx2) {
                                if let TabKind::Editor {
                                    ref code_editor, ..
                                } = tab.kind
                                {
                                    let (line, col) = code_editor.cursor_position();
                                    self.cursor_line = line + 1;
                                    self.cursor_col = col + 1;
                                }
                            }
                        }
                        // Dismiss overlays on click
                        self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                        self.pending_hover_request = None;
                    }
                    if let Some((path, position, anchor_point)) = hover_candidate {
                        match self.pending_hover_request.as_mut() {
                            Some(pending)
                                if pending.path == path && pending.position == position =>
                            {
                                pending.anchor_point = anchor_point;
                            },
                            _ => {
                                if !self.lsp_overlay.hover_interactive {
                                    self.lsp_overlay.clear_hover();
                                }
                                self.pending_hover_request = Some(super::PendingHoverRequest {
                                    path,
                                    position,
                                    anchor_point,
                                    started_at: Instant::now(),
                                    requested: false,
                                });
                            },
                        }
                    } else if matches!(event, EditorMessage::MouseHover(_)) {
                        self.pending_hover_request = None;
                        if !self.lsp_overlay.hover_interactive {
                            self.lsp_overlay.clear_hover();
                        }
                    }
                    if let Some((event, after, path)) = autocomplete_refresh {
                        self.refresh_autocomplete_for_event(&event, &after, &path);
                    }
                    if let Some((line, col)) = manual_cursor_update {
                        if let Some(content) = lsp_content.as_ref() {
                            let line_count = content.lines().count().max(1);
                            let clamped_line = line.clamp(1, line_count);
                            let line_len = content
                                .lines()
                                .nth(clamped_line.saturating_sub(1))
                                .map(|l| l.chars().count())
                                .unwrap_or(0);
                            self.cursor_line = clamped_line;
                            self.cursor_col = col.clamp(1, line_len + 1);
                        } else {
                            self.cursor_line = line;
                            self.cursor_col = col;
                        }
                    }

                    if let Some(path) = lsp_path {
                        let entity = path.to_string_lossy().to_string();
                        let should_send =
                            match (&self.last_wakatime_entity, &self.last_wakatime_sent_at) {
                                (Some(last_entity), Some(last_time)) => {
                                    &entity != last_entity || last_time.elapsed().as_secs() >= 120
                                },
                                _ => true,
                            };
                        if should_send {
                            let _ =
                                wakatime::client::send_heartbeat(&entity, false, &self.wakatime);
                            self.last_wakatime_entity = Some(entity);
                            self.last_wakatime_sent_at = Some(Instant::now());
                        }

                        // LSP: only request completion on actual text-change events
                        if self.lsp_enabled {
                            let is_text_change = cursor_sync
                                .as_ref()
                                .map(|(e, _, _)| {
                                    matches!(
                                        e,
                                        EditorMessage::CharacterInput(_)
                                            | EditorMessage::Backspace
                                            | EditorMessage::Delete
                                            | EditorMessage::Paste(_)
                                            | EditorMessage::Enter
                                    )
                                })
                                .unwrap_or(false);
                            if is_text_change {
                                if let Some(idx2) = self.active_tab {
                                    if let Some(tab) = self.tabs.get_mut(idx2) {
                                        if let TabKind::Editor {
                                            ref mut code_editor,
                                            ..
                                        } = tab.kind
                                        {
                                            code_editor.lsp_flush_pending_changes();
                                            code_editor.lsp_request_completion();
                                        }
                                    }
                                }
                            }
                        }
                    }

                    self.sync_markdown_preview_from_active_editor();

                    if let Some(task) = mapped_task {
                        return task;
                    }
                }
                iced::Task::none()
            },
            Message::CodeEditorContentChanged => iced::Task::none(),
            Message::LspOverlay(event) => {
                match event {
                    iced_code_editor::LspOverlayMessage::CompletionSelected(index) => {
                        if let Some(completion) =
                            self.lsp_overlay.completion_items.get(index).cloned()
                        {
                            if let Some(idx) = self.active_tab {
                                if let Some(tab) = self.tabs.get_mut(idx) {
                                    if let TabKind::Editor {
                                        ref mut code_editor,
                                        ref mut buffer,
                                        ..
                                    } = tab.kind
                                    {
                                        let content = code_editor.content();
                                        let line_text = content
                                            .lines()
                                            .nth(self.cursor_line.saturating_sub(1))
                                            .unwrap_or("");
                                        let prefix = word_prefix_before(line_text, self.cursor_col);
                                        let prefix_len = prefix.chars().count();

                                        // Delete prefix
                                        for _ in 0..prefix_len {
                                            let _ = code_editor.update(&EditorMessage::Backspace);
                                        }
                                        // Insert completion
                                        for ch in completion.chars() {
                                            let _ = code_editor
                                                .update(&EditorMessage::CharacterInput(ch));
                                        }
                                        buffer.set_text(&code_editor.content());

                                        let (line_idx, col_idx) = code_editor.cursor_position();
                                        self.cursor_line = line_idx + 1;
                                        self.cursor_col = col_idx + 1;
                                    }
                                }
                            }
                            self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                        }
                    },
                    iced_code_editor::LspOverlayMessage::CompletionNavigateUp => {
                        self.lsp_overlay.navigate(-1);
                    },
                    iced_code_editor::LspOverlayMessage::CompletionNavigateDown => {
                        self.lsp_overlay.navigate(1);
                    },
                    iced_code_editor::LspOverlayMessage::CompletionConfirm => {
                        if self.lsp_overlay.selected_item().is_some() {
                            return self.update(Message::LspOverlay(
                                iced_code_editor::LspOverlayMessage::CompletionSelected(
                                    self.lsp_overlay.completion_selected,
                                ),
                            ));
                        }
                    },
                    iced_code_editor::LspOverlayMessage::CompletionClosed => {
                        self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                    },
                    iced_code_editor::LspOverlayMessage::HoverEntered => {
                        self.lsp_overlay.hover_interactive = true;
                    },
                    iced_code_editor::LspOverlayMessage::HoverExited => {
                        self.lsp_overlay.hover_interactive = false;
                    },
                }
                iced::Task::none()
            },
            Message::FolderToggled(path) => {
                let needed = self.file_tree.as_mut().and_then(|tree| tree.toggle_folder(&path));
                match needed {
                    Some(dir) => self.load_tree_dirs_task(vec![dir]),
                    None => iced::Task::none(),
                }
            },
            Message::FileTreeLoaded(root, dir, listing) => {
                let Some(tree) = self.file_tree.as_mut().filter(|tree| tree.root == root) else {
                    // a listing for a folder that has since been closed
                    return iced::Task::none();
                };
                if let Err(err) = tree.apply_listing(&dir, listing) {
                    let name = dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy();
                    self.notification =
                        Some(Notification::error(format!("Can't list {name}: {err}")));
                    return self.after_remote_io_error();
                }
                iced::Task::none()
            },
            Message::FileClicked(path) => {
                if self.fuzzy_finder.open {
                    self.fuzzy_finder.close();
                }
                if let Some(ref mut tree) = self.file_tree {
                    tree.select(path.clone());
                }
                if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
                    if self.active_tab == Some(idx) {
                        self.vim_refresh_cursor_style();
                        return iced::Task::none();
                    }
                    return self.update_message(Message::TabSelected(idx));
                }
                if Self::should_confirm_sensitive_open(&path) {
                    self.pending_sensitive_open = Some(path);
                    return iced::Task::none();
                }
                self.open_workspace_path_task(path)
            },
            Message::OpenFileOrFolder => iced::Task::perform(
                async {
                    #[cfg(target_os = "macos")]
                    {
                        // NSOpenPanel doesn't support canChooseFiles + canChooseDirectories
                        // simultaneously via rfd, so use osascript which shows a single
                        // native dialog that accepts both files and folders.
                        let result = tokio::process::Command::new("osascript")
                            .args([
                                "-e",
                                "POSIX path of (choose file or folder with prompt \"Open File or Folder\")",
                            ])
                            .output()
                            .await;
                        if let Ok(out) = result {
                            if out.status.success() {
                                let raw = String::from_utf8_lossy(&out.stdout);
                                let path_str = raw.trim().trim_end_matches('/');
                                if !path_str.is_empty() {
                                    let path = std::path::PathBuf::from(path_str);
                                    let is_dir = path.is_dir();
                                    return Some((path, is_dir));
                                }
                            }
                        }
                        None
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        if let Some(handle) = rfd::AsyncFileDialog::new()
                            .set_title("Open File or Folder")
                            .pick_file()
                            .await
                        {
                            return Some((handle.path().to_path_buf(), false));
                        }
                        rfd::AsyncFileDialog::new()
                            .set_title("Open Folder")
                            .pick_folder()
                            .await
                            .map(|h| (h.path().to_path_buf(), true))
                    }
                },
                |result| match result {
                    Some((path, true)) => Message::FolderOpened(path),
                    Some((path, false)) => Message::FileClicked(path),
                    None => Message::FileTreeRefresh,
                },
            ),
            Message::TabClosed(idx) => {
                let Some(tab) = self.tabs.get(idx) else {
                    return iced::Task::none();
                };
                if !super::remote::tab_is_unsaved(tab) {
                    return self.close_tab_and_select(idx);
                }
                let path = tab.path.clone();
                let description = format!(
                    "\"{}\" has unsaved changes. Close it and discard them?",
                    tab.name
                );
                iced::Task::perform(
                    Self::confirm_discard("Unsaved changes", description),
                    move |discard| {
                        if discard {
                            Message::TabCloseConfirmed(idx, path.clone())
                        } else {
                            Message::FileTreeRefresh
                        }
                    },
                )
            },
            Message::TabCloseConfirmed(idx, path) => {
                if self.tabs.get(idx).is_some_and(|tab| tab.path == path) {
                    return self.close_tab_and_select(idx);
                }
                iced::Task::none()
            },
            Message::CloseActiveTab => {
                if let Some(idx) = self.active_tab {
                    return self.update_message(Message::TabClosed(idx));
                }
                iced::Task::none()
            },
            Message::ReopenClosedTab => {
                // skip back past any entries whose file no longer exists,
                // rather than reopening a blank/missing tab.
                while let Some((path, _)) = self.closed_tabs.back() {
                    if path.is_file() {
                        break;
                    }
                    self.closed_tabs.pop_back();
                }

                let Some((path, cursor)) = self.closed_tabs.pop_back() else {
                    return iced::Task::none();
                };

                self.pending_active_tab_path = Some(path.clone());
                self.pending_cursor_restores.insert(path.clone(), cursor);

                self.open_workspace_path_task(path)
            },
            Message::FileOpened(path, content, mtime) => {
                if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
                    self.active_tab = Some(idx);
                    self.vim_refresh_cursor_style();
                    return iced::Task::none();
                }

                let name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                let content = match content {
                    Ok(content) => content,
                    Err(err) if !Self::is_media_path(&path) => {
                        self.abandon_open(&path, format!("Can't open {name}: {err}"));
                        return iced::Task::none();
                    },
                    Err(_) => String::new(),
                };

                self.recent_files.retain(|p| p != &path);
                self.recent_files.insert(0, path.clone());
                if self.recent_files.len() > 20 {
                    self.recent_files.truncate(20);
                }

                let entity = path.to_string_lossy().to_string();
                let _ = wakatime::client::send_heartbeat(&entity, false, &self.wakatime);
                self.last_wakatime_entity = Some(entity);
                self.last_wakatime_sent_at = Some(Instant::now());

                let opened_path = path.clone();
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("txt").to_string();

                #[cfg(feature = "video")]
                let tab_kind = if Self::is_image_path(&path) {
                    TabKind::Image {
                        handle: iced::widget::image::Handle::from_path(&path),
                    }
                } else if Self::is_video_path(&path) {
                    Self::configure_video_runtime();
                    let video_result = match url::Url::from_file_path(&path) {
                        Ok(url) => iced_video_player::Video::new(&url)
                            .map_err(|e| format!("Video load error: {e}")),
                        Err(()) => Err(format!(
                            "Video load error: could not convert {path:?} to a file URL"
                        )),
                    };
                    match video_result {
                        Ok(player) => TabKind::Video { player },
                        Err(message) => {
                            eprintln!("{message}");
                            self.abandon_open(&path, format!("Can't play {name}: {message}"));
                            return iced::Task::none();
                        },
                    }
                } else if Self::is_audio_path(&path) {
                    match rodio::OutputStream::try_default() {
                        Ok((stream, stream_handle)) => {
                            let sink = rodio::Sink::try_new(&stream_handle).ok();
                            // preload the file to get its duration
                            let duration_secs = {
                                use std::io::BufReader;
                                std::fs::File::open(&path)
                                    .ok()
                                    .and_then(|f| {
                                        rodio::Decoder::new(BufReader::new(f)).ok().and_then(|d| {
                                            d.total_duration().map(|dur| dur.as_secs_f32())
                                        })
                                    })
                                    .unwrap_or(0.0)
                            };
                            TabKind::Audio {
                                file_path: path.clone(),
                                sink: std::sync::Arc::new(std::sync::Mutex::new(sink)),
                                stream: std::rc::Rc::new((stream, stream_handle)),
                                playing: false,
                                duration_secs,
                                position_secs: 0.0,
                            }
                        },
                        Err(e) => {
                            eprintln!("Audio init error: {e}");
                            self.abandon_open(&path, format!("Can't play {name}: {e}"));
                            return iced::Task::none();
                        },
                    }
                } else {
                    TabKind::Editor {
                        code_editor: { self.configured_code_editor(&content, &ext) },
                        buffer: crate::features::editor_buffer::EditorBuffer::from_text(&content),
                    }
                };

                #[cfg(not(feature = "video"))]
                let tab_kind = if Self::is_image_path(&path) {
                    TabKind::Image {
                        handle: iced::widget::image::Handle::from_path(&path),
                    }
                } else if Self::is_audio_path(&path) {
                    match rodio::OutputStream::try_default() {
                        Ok((stream, stream_handle)) => {
                            let sink = rodio::Sink::try_new(&stream_handle).ok();
                            // preload the file to get its duration
                            let duration_secs = {
                                use std::io::BufReader;
                                std::fs::File::open(&path)
                                    .ok()
                                    .and_then(|f| {
                                        rodio::Decoder::new(BufReader::new(f)).ok().and_then(|d| {
                                            d.total_duration().map(|dur| dur.as_secs_f32())
                                        })
                                    })
                                    .unwrap_or(0.0)
                            };
                            TabKind::Audio {
                                file_path: path.clone(),
                                sink: std::sync::Arc::new(std::sync::Mutex::new(sink)),
                                stream: std::rc::Rc::new((stream, stream_handle)),
                                playing: false,
                                duration_secs,
                                position_secs: 0.0,
                            }
                        },
                        Err(e) => {
                            eprintln!("Audio init error: {e}");
                            self.abandon_open(&path, format!("Can't play {name}: {e}"));
                            return iced::Task::none();
                        },
                    }
                } else {
                    TabKind::Editor {
                        code_editor: { self.configured_code_editor(&content, &ext) },
                        buffer: crate::features::editor_buffer::EditorBuffer::from_text(&content),
                    }
                };

                self.tabs.push(Tab {
                    id: TabId::next(),
                    path,
                    name,
                    kind: tab_kind,
                    autosave_requested_at: None,
                    autosave_in_flight: false,
                    plugin_edited: false,
                    disk_mtime: mtime,
                    disk_conflict: Default::default(),
                });

                // Detach LSP from all existing tabs before switching to the new one
                for tab in &mut self.tabs {
                    if let TabKind::Editor {
                        ref mut code_editor,
                        ..
                    } = tab.kind
                    {
                        code_editor.detach_lsp();
                    }
                }

                self.active_tab = Some(self.tabs.len() - 1);
                self.cursor_line = 1;
                self.cursor_col = 1;
                self.autocomplete.cancel();

                if self.pending_active_tab_path.as_deref() == Some(opened_path.as_path()) {
                    self.pending_active_tab_path = None;
                    self.active_tab = Some(self.tabs.len() - 1);
                }
                if let Some(&(line, col)) = self.pending_cursor_restores.get(&opened_path) {
                    self.pending_cursor_restores.remove(&opened_path);
                    if let Some(tab) = self.tabs.last_mut() {
                        if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                            let _ = code_editor.set_cursor(line, col);
                        }
                    }
                }

                let mut definition_task = iced::Task::none();
                let jump_is_for_this_file = self
                    .pending_definition_jump
                    .as_ref()
                    .is_some_and(|(path, _)| *path == opened_path);
                if jump_is_for_this_file {
                    if let Some((_, position)) = self.pending_definition_jump.take() {
                        definition_task = self.jump_to_position(self.tabs.len() - 1, position);
                    }
                }

                self.pending_hover_request = None;
                self.vim_refresh_cursor_style();

                // Attach LSP client to the editor
                if self.lsp_enabled && opened_path.is_absolute() && !self.is_remote() {
                    if let Some(language) = iced_code_editor::lsp_language_for_path(&opened_path) {
                        self.dev_log(format!(
                            "LSP: Attempting to attach {} server for {}",
                            language.server_key,
                            opened_path.display()
                        ));
                        let root_hint = opened_path.parent();
                        match self.lsp.create_client(language.server_key, root_hint) {
                            Ok(client) => {
                                let uri = crate::features::lsp::document_uri(&opened_path);
                                let document =
                                    iced_code_editor::LspDocument::new(uri, language.language_id);
                                if let Some(tab) = self.tabs.last_mut() {
                                    if let TabKind::Editor {
                                        ref mut code_editor,
                                        ..
                                    } = tab.kind
                                    {
                                        code_editor.set_lsp_enabled(true);
                                        code_editor.attach_lsp(client, document);
                                    }
                                }
                                self.lsp_server_keys.insert(opened_path, language.server_key);
                                self.symbols_empty_replies = 0;
                                self.schedule_symbol_refresh(super::SYMBOL_REFRESH_DELAY);
                                self.dev_log(format!(
                                    "LSP: Successfully attached {} server",
                                    language.server_key
                                ));
                            },
                            Err(e) => {
                                self.dev_log(format!("LSP: Failed to attach: {}", e));
                                eprintln!("LSP: {}", e);
                            },
                        }
                    } else {
                        self.dev_log(format!(
                            "LSP: No language server found for {}",
                            opened_path.display()
                        ));
                    }
                } else {
                    self.dev_log(format!(
                        "LSP: Not attaching (lsp_enabled={}, is_absolute={})",
                        self.lsp_enabled,
                        opened_path.is_absolute()
                    ));
                }
                definition_task
            },
            Message::GoToDefinition => {
                if self.lsp_enabled {
                    if let Some(tab) = self.active_tab.and_then(|idx| self.tabs.get_mut(idx)) {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ..
                        } = tab.kind
                        {
                            code_editor.lsp_request_definition();
                        }
                    }
                }
                iced::Task::none()
            },
            Message::SessionRestoreFinished(active) => {
                self.pending_active_tab_path = None;
                let idx = active.and_then(|path| {
                    tab_index_for_path(self.tabs.iter().map(|t| t.path.as_path()), &path)
                });
                match idx {
                    Some(idx) => self.update(Message::TabSelected(idx)),
                    None => iced::Task::none(),
                }
            },
            Message::TabSelected(idx) => {
                if idx < self.tabs.len() {
                    // Detach LSP from all tabs first
                    for tab in &mut self.tabs {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ..
                        } = tab.kind
                        {
                            code_editor.detach_lsp();
                        }
                    }

                    self.active_tab = Some(idx);

                    // Get path and server_key before mutable borrow
                    let (tab_path, has_lsp) = if let Some(tab) = self.tabs.get(idx) {
                        (
                            tab.path.clone(),
                            self.lsp_server_keys.get(&tab.path).copied(),
                        )
                    } else {
                        return iced::Task::none();
                    };

                    // Create LSP client if needed (before mutable borrow)
                    let lsp_client_data =
                        if self.lsp_enabled && tab_path.is_absolute() && !self.is_remote() {
                            if let Some(server_key) = has_lsp {
                                self.dev_log(format!(
                                    "LSP: Reattaching {} server for {}",
                                    server_key,
                                    tab_path.display()
                                ));
                                let root_hint = tab_path.parent();
                                match self.lsp.create_client(server_key, root_hint) {
                                    Ok(client) => {
                                        let uri = crate::features::lsp::document_uri(&tab_path);
                                        if let Some(language) =
                                            iced_code_editor::lsp_language_for_path(&tab_path)
                                        {
                                            let document = iced_code_editor::LspDocument::new(
                                                uri,
                                                language.language_id,
                                            );
                                            Some((client, document, server_key))
                                        } else {
                                            None
                                        }
                                    },
                                    Err(e) => {
                                        self.dev_log(format!("LSP: Failed to reattach: {}", e));
                                        None
                                    },
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        };

                    // Now attach to the tab
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ..
                        } = tab.kind
                        {
                            code_editor.request_focus();

                            if let Some((client, document, server_key)) = lsp_client_data {
                                code_editor.set_lsp_enabled(true);
                                code_editor.attach_lsp(client, document);
                                self.symbols_empty_replies = 0;
                                self.symbols_refresh_at =
                                    Some(Instant::now() + super::SYMBOL_REFRESH_DELAY);
                                self.dev_log(format!(
                                    "LSP: Successfully reattached {} server",
                                    server_key
                                ));
                            }
                        }
                    }
                    self.vim_refresh_cursor_style();
                    self.pending_hover_request = None;
                }
                iced::Task::none()
            },
            Message::FileTreeRefresh => {
                let root = self.file_tree.as_ref().map(|tree| tree.root.clone());
                // A selection that disappeared is dropped when its folder's
                // listing lands.
                let tree_task = self.refresh_file_tree();

                // Re-index off the UI thread; the old lists stay until it lands.
                let index_task = match root {
                    Some(root) => self.index_workspace_task(root),
                    None => iced::Task::none(),
                };
                let git_task = if self.git_status_directory().is_some() {
                    self.update_message(Message::RefreshGitStatus)
                } else {
                    iced::Task::none()
                };
                iced::Task::batch([tree_task, index_task, git_task])
            },
            Message::CursorPositionTracked(x, y) => {
                self.last_cursor_position = iced::Point::new(x, y);
                if let Some((index, origin)) = self.tab_pointer_press {
                    if self.tab_drag_index.is_none() && (x - origin.x).abs() >= 5.0 {
                        self.tab_drag_index = Some(index);
                    }
                }
                self.update_tab_drag_target();
                iced::Task::none()
            },
            Message::FileTreeContextMenuOpen(path, is_dir) => {
                self.context_menu = Some(crate::features::file_tree::ContextMenuTarget {
                    path,
                    is_dir,
                    position: self.last_cursor_position,
                });
                iced::Task::none()
            },
            Message::FileTreeEntryCreated(is_folder, result) => match result {
                Ok(path) => {
                    let refresh = self.refresh_file_tree();
                    self.rename_input =
                        path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
                    self.rename_target = Some((path, is_folder));
                    iced::Task::batch([
                        refresh,
                        iced::widget::operation::focus(self.rename_input_id.clone()),
                    ])
                },
                Err(err) => {
                    self.notification = Some(Notification::error(format!("Can't create: {err}")));
                    iced::Task::none()
                },
            },
            Message::FileTreeContextMenuClose => {
                self.context_menu = None;
                iced::Task::none()
            },
            Message::FileTreeNewFile => self.create_file_tree_entry(false),
            Message::FileTreeNewFolder => self.create_file_tree_entry(true),
            Message::FileTreeNewInRoot(is_folder) => {
                let Some(root) = self.file_tree.as_ref().map(|tree| tree.root.clone()) else {
                    return iced::Task::none();
                };
                self.context_menu = Some(crate::features::file_tree::ContextMenuTarget {
                    path: root,
                    is_dir: true,
                    position: self.last_cursor_position,
                });
                self.create_file_tree_entry(is_folder)
            },
            Message::FileTreeRenameStart => {
                if let Some(target) = self.context_menu.take() {
                    self.rename_input = target
                        .path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or_default()
                        .to_string();
                    self.rename_target = Some((target.path, target.is_dir));
                    return iced::widget::operation::focus(self.rename_input_id.clone());
                }
                iced::Task::none()
            },
            Message::FileTreeRenameInputChanged(value) => {
                self.rename_input = value;
                iced::Task::none()
            },
            Message::FileTreeRenameCancel => {
                self.rename_target = None;
                self.rename_input.clear();
                iced::Task::none()
            },
            Message::FileTreeRenameSubmit => {
                let Some((old_path, _is_dir)) = self.rename_target.take() else {
                    return iced::Task::none();
                };
                let new_name = self.rename_input.trim().to_string();
                self.rename_input.clear();
                let unchanged = old_path.file_name().and_then(|n| n.to_str()) == Some(&new_name);
                if new_name.is_empty() || unchanged {
                    return iced::Task::none();
                }
                let fs = self.workspace_fs();
                iced::Task::perform(
                    async move {
                        let rename_from = old_path.clone();
                        let result = tokio::task::spawn_blocking(move || {
                            crate::features::file_tree::rename_entry(
                                fs.as_ref(),
                                &rename_from,
                                &new_name,
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("Rename failed: {e}")));
                        (old_path, result)
                    },
                    |(old_path, result)| Message::FileTreeRenamed(old_path, result),
                )
            },
            Message::FileTreeRenamed(old_path, result) => {
                match result {
                    Ok(new_path) => {
                        retarget_renamed_tabs(&mut self.tabs, &old_path, &new_path);
                        if let Some(preview) = &mut self.markdown_preview {
                            if let Some(moved) =
                                rebase_path(&preview.source_path, &old_path, &new_path)
                            {
                                preview.source_path = moved;
                            }
                        }
                    },
                    Err(message) => self.notification = Some(Notification::error(message)),
                }
                self.refresh_file_tree()
            },
            Message::FileTreeReveal => {
                if let Some(target) = self.context_menu.take() {
                    #[cfg(target_os = "macos")]
                    let _ = std::process::Command::new("open").arg("-R").arg(&target.path).spawn();
                    #[cfg(target_os = "windows")]
                    let _ = std::process::Command::new("explorer")
                        .arg(format!("/select,{}", target.path.display()))
                        .spawn();
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    {
                        let reveal_dir = if target.is_dir {
                            target.path.clone()
                        } else {
                            target
                                .path
                                .parent()
                                .map(Path::to_path_buf)
                                .unwrap_or(target.path.clone())
                        };
                        let _ = std::process::Command::new("xdg-open").arg(reveal_dir).spawn();
                    }
                }
                iced::Task::none()
            },
            Message::FileTreeCopyPath => {
                if let Some(target) = self.context_menu.take() {
                    return iced::clipboard::write(target.path.display().to_string());
                }
                iced::Task::none()
            },
            Message::FileTreeDelete => {
                let Some(target) = self.context_menu.take() else {
                    return iced::Task::none();
                };
                let (path, is_dir) = (target.path, target.is_dir);
                let fs = self.workspace_fs();
                if fs.is_remote() {
                    return Self::delete_remote_entry_task(fs, path, is_dir);
                }
                iced::Task::perform(
                    async move {
                        let trash_path = path.clone();
                        let trashed =
                            tokio::task::spawn_blocking(move || trash::delete(&trash_path))
                                .await
                                .map(|result| result.is_ok())
                                .unwrap_or(false);
                        if trashed {
                            return (path, true);
                        }

                        // no usable trash (eg unsupported filesystem)
                        // only delete for good if the user agrees
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.display().to_string());
                        let answer = rfd::AsyncMessageDialog::new()
                            .set_level(rfd::MessageLevel::Warning)
                            .set_title("Could not move to trash")
                            .set_description(format!(
                                "\"{name}\" could not be moved to trash. Delete it permanently instead? This cannot be undone."
                            ))
                            .set_buttons(rfd::MessageButtons::YesNo)
                            .show()
                            .await;
                        if answer != rfd::MessageDialogResult::Yes {
                            return (path, false);
                        }

                        let remove_path = path.clone();
                        let removed =
                            crate::vfs::blocking(fs, move |fs| fs.remove(&remove_path, is_dir))
                                .await
                                .is_ok();
                        (path, removed)
                    },
                    |(path, removed)| Message::FileTreeDeleted(path, removed),
                )
            },
            Message::FileTreeDeleted(path, removed) => {
                if removed {
                    let doomed: Vec<usize> = self
                        .tabs
                        .iter()
                        .enumerate()
                        .filter(|(_, tab)| tab.path.starts_with(&path))
                        .map(|(i, _)| i)
                        .collect();
                    for i in doomed.into_iter().rev() {
                        self.close_tab(i, false);
                    }
                    return self.refresh_file_tree();
                }
                iced::Task::none()
            },
            Message::OpenFolderDialog => iced::Task::perform(
                async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Open Folder")
                        .pick_folder()
                        .await
                        .map(|handle| handle.path().to_path_buf())
                },
                |result| match result {
                    Some(path) => Message::FolderOpened(path),
                    None => Message::FileTreeRefresh,
                },
            ),
            Message::FolderOpened(path) => {
                if self.file_tree.as_ref().map(|tree| tree.root.as_path()) != Some(path.as_path()) {
                    // The old folder's branch is wrong here, and so is any
                    // read of it still running.
                    self.git_branch = None;
                    self.git_branch_generation = self.git_branch_generation.wrapping_add(1);
                }
                self.file_tree = Some(FileTree::new(path.clone(), crate::vfs::local()));
                let tree_task = self.load_tree_dirs_task(vec![path.clone()]);
                crate::config::recent_folders::push(&mut self.recent_folders, &path);
                if let Err(e) = crate::config::recent_folders::save(&self.recent_folders) {
                    eprintln!("Failed to save recent folders: {e}");
                }
                self.git_changes.clear();
                self.git_tab_changes.clear();
                self.all_workspace_files.clear();
                self.fuzzy_finder.set_folder_files(path.clone(), Vec::new());
                self.lsp.set_workspace_root(path.clone());
                self.lsp_enabled = true;
                self.chat_sessions = crate::config::chat_store::load_sessions(Some(&path));
                self.active_chat_session = self.chat_sessions.first().map(|s| s.id.clone());
                iced::Task::batch([
                    tree_task,
                    self.index_workspace_task(path),
                    self.update_message(Message::RefreshGitStatus),
                ])
            },
            Message::WorkspaceIndexed(generation, root, result) => {
                let current = generation == self.workspace_index_generation
                    && self.file_tree.as_ref().is_some_and(|t| t.root == root);
                if current {
                    match result {
                        Ok((files, fuzzy_files)) => {
                            self.all_workspace_files = files;
                            self.fuzzy_finder.set_folder_files(root, fuzzy_files);
                        },
                        Err(e) => eprintln!("Workspace indexing failed: {e}"),
                    }
                }
                iced::Task::none()
            },
            Message::SaveFile => {
                if let Some(idx) = self.active_tab {
                    match self.tabs.get(idx).map(|tab| tab.disk_conflict) {
                        Some(disk_sync::DiskConflict::Asking) => return iced::Task::none(),
                        Some(disk_sync::DiskConflict::Deferred) => {
                            let path = self.tabs[idx].path.clone();
                            return self.ask_disk_conflict(&path);
                        },
                        _ => {},
                    }
                    if let Some(tab) = self.tabs.get(idx) {
                        if let TabKind::Editor {
                            ref code_editor, ..
                        } = tab.kind
                        {
                            let entity = tab.path.to_string_lossy().to_string();
                            let _ = wakatime::client::send_heartbeat(&entity, true, &self.wakatime);
                            self.last_wakatime_entity = Some(entity);
                            self.last_wakatime_sent_at = Some(Instant::now());

                            let path = tab.path.clone();
                            let content = code_editor.content();
                            if path == Path::new("untitled") {
                                return iced::Task::perform(async {}, |_| Message::SaveAs);
                            }
                            if let Some(reason) = self.remote_save_blocked() {
                                self.notification = Some(Notification::error(reason));
                                return iced::Task::none();
                            }
                            let write_path = path.clone();
                            let write_content = content.clone();
                            let expected = tab.disk_mtime;
                            let fs = self.workspace_fs();
                            return iced::Task::perform(
                                async move {
                                    let result = disk_sync::write_guarded_on(
                                        fs,
                                        write_path,
                                        write_content,
                                        expected,
                                    )
                                    .await;
                                    (path, content, result)
                                },
                                |(path, content, result)| Message::FileSaved(path, content, result),
                            );
                        }
                    }
                }
                self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                iced::Task::none()
            },
            Message::WindowFocused => {
                let refresh = self.update_message(Message::FileTreeRefresh);
                iced::Task::batch([refresh, self.check_tabs_on_disk_task()])
            },
            Message::DiskMtimesCheck(stats) => {
                let fs = self.workspace_fs();
                let mut reloads = Vec::new();
                for (path, mtime) in stats {
                    let Some(tab) = self.tabs.iter().find(|tab| tab.path == path) else {
                        continue;
                    };
                    if mtime.is_none() || mtime == tab.disk_mtime {
                        continue;
                    }
                    if super::remote::tab_is_unsaved(tab) {
                        continue;
                    }
                    reloads.push(Self::reload_tab_task(fs.clone(), path, false));
                }
                iced::Task::batch(reloads)
            },
            Message::DiskConflictResolved(path, choice) => {
                let fs = self.workspace_fs();
                let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return iced::Task::none();
                };
                match choice {
                    disk_sync::ConflictChoice::Overwrite => {
                        tab.disk_conflict = disk_sync::DiskConflict::None;
                        let TabKind::Editor { code_editor, .. } = &tab.kind else {
                            return iced::Task::none();
                        };
                        let content = code_editor.content();
                        let write_content = content.clone();
                        iced::Task::perform(
                            async move {
                                let write_path = path.clone();
                                let result = disk_sync::write_guarded_on(
                                    fs,
                                    write_path,
                                    write_content,
                                    None,
                                )
                                .await;
                                (path, content, result)
                            },
                            |(path, content, result)| Message::FileSaved(path, content, result),
                        )
                    },
                    disk_sync::ConflictChoice::Reload => {
                        tab.disk_conflict = disk_sync::DiskConflict::None;
                        Self::reload_tab_task(fs, path, true)
                    },
                    disk_sync::ConflictChoice::KeepEditing => {
                        tab.disk_conflict = disk_sync::DiskConflict::Deferred;
                        tab.autosave_requested_at = None;
                        self.notification = Some(Notification::error(format!(
                            "{} changed on disk. Autosave is paused for it until you save.",
                            tab.name
                        )));
                        iced::Task::none()
                    },
                }
            },
            Message::FileReloaded(path, content, mtime, discard_edits) => {
                let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return iced::Task::none();
                };
                let text = match content {
                    Ok(text) => text,
                    Err(err) => {
                        self.notification = Some(Notification::error(format!(
                            "Couldn't reload {}: {err}",
                            tab.name
                        )));
                        return iced::Task::none();
                    },
                };
                let TabKind::Editor {
                    code_editor,
                    buffer,
                } = &mut tab.kind
                else {
                    return iced::Task::none();
                };
                if code_editor.is_modified() && !discard_edits {
                    return iced::Task::none();
                }
                let task = code_editor.replace_content(&text);
                buffer.set_text(&text);
                code_editor.mark_saved();
                tab.disk_mtime = mtime;
                tab.autosave_requested_at = None;
                task.map(Message::CodeEditorEvent)
            },
            Message::SaveCurrentFileAs(id, path) => {
                let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
                    return iced::Task::none();
                };
                let TabKind::Editor { code_editor, .. } = &tab.kind else {
                    return iced::Task::none();
                };
                let content = code_editor.content();
                iced::Task::perform(
                    async move {
                        let result = crate::fs_util::write_atomic(&path, content.clone())
                            .map_err(|e| e.to_string());
                        (path, content, result)
                    },
                    move |(path, content, result)| match result {
                        Ok(()) => Message::CurrentFileSavedAs(id, path, content),
                        Err(err) => {
                            Message::FileSaved(path, content, Err(disk_sync::WriteError::Io(err)))
                        },
                    },
                )
            },
            Message::CurrentFileSavedAs(id, path, saved_content) => {
                apply_save_as(&mut self.tabs, id, &path, &saved_content);

                self.recent_files.retain(|p| p != &path);
                self.recent_files.insert(0, path.clone());
                if self.recent_files.len() > 20 {
                    self.recent_files.truncate(20);
                }

                let entity = path.to_string_lossy().to_string();
                let _ = wakatime::client::send_heartbeat(&entity, true, &self.wakatime);
                self.last_wakatime_entity = Some(entity);
                self.last_wakatime_sent_at = Some(Instant::now());

                iced::Task::none()
            },
            Message::FileSaved(path, saved_content, result) => {
                match result {
                    Err(disk_sync::WriteError::ChangedOnDisk) => {
                        return self.ask_disk_conflict(&path);
                    },
                    Err(e) => {
                        eprintln!("Failed to save {}: {}", path.display(), e);
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        self.notification =
                            Some(Notification::error(format!("Couldn't save {name}: {e}")));
                        return self.after_remote_io_error();
                    },
                    Ok(mtime) => {
                        if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) {
                            tab.disk_mtime = mtime;
                        }
                        mark_tab_saved(&mut self.tabs, &path, &saved_content);
                        self.queue_event(
                            "buffer_save",
                            crate::scripting::EventPayload::buffer(&path),
                        );
                    },
                }
                iced::Task::none()
            },
            Message::SidebarResizeStart => {
                self.resizing_sidebar = true;
                self.resize_start_x = None;
                self.resize_start_width = self.active_panel_width();
                iced::Task::none()
            },
            Message::SidebarResizing(x) => {
                if self.resizing_sidebar {
                    if let Some(start_x) = self.resize_start_x {
                        let delta = x - start_x;
                        self.set_active_panel_width(self.resize_start_width + delta);
                    } else {
                        self.resize_start_x = Some(x);
                    }
                }
                iced::Task::none()
            },
            Message::SidebarResizeEnd => {
                if self.resizing_sidebar {
                    let _ = self.save_preferences();
                }
                self.resizing_sidebar = false;
                self.resize_start_x = None;
                iced::Task::none()
            },
            Message::SetActivePanel(panel) => {
                use crate::app::ActivePanel;
                // the git panel's scrollable starts from the top whenever it is rebuilt
                self.git_scroll_offset = 0.0;
                self.git_show_all_changes = false;
                if self.active_panel == panel {
                    self.sidebar_visible = !self.sidebar_visible;
                } else {
                    self.active_panel = panel;
                    self.sidebar_visible = true;
                    if panel == ActivePanel::Git {
                        return iced::Task::batch([
                            iced::Task::done(Message::RefreshGitStatus),
                            iced::Task::done(Message::RefreshGitHistory),
                        ]);
                    }
                }
                iced::Task::none()
            },
            Message::RefreshGitStatus => {
                let branch = self.git_branch_task();
                if !self.git_status_guard.try_start() {
                    return branch;
                }
                let scope = self.git_status_directory().map(Path::to_path_buf);
                let status = iced::Task::perform(
                    crate::features::git::load_status_async(scope.clone()),
                    move |(repo, changes)| Message::GitStatusLoaded(scope.clone(), repo, changes),
                );
                iced::Task::batch([status, branch])
            },
            Message::GitStatusLoaded(scope, repo, changes) => {
                self.git_status_guard.finish();
                if scope.as_deref() != self.git_status_directory() {
                    return self.update_message(Message::RefreshGitStatus);
                }
                self.git_tab_changes.clear();
                if let Some(repo) = repo {
                    self.git_tab_changes.extend(changes.iter().filter_map(|change| {
                        let kind = change.unstaged_kind().or_else(|| change.staged_kind())?;
                        Some((repo.join(&change.path), kind))
                    }));
                }
                self.git_changes = changes;
                iced::Task::none()
            },
            Message::GitBranchTick => self.git_branch_task(),
            Message::GitBranchLoaded(generation, root, branch) => {
                self.git_branch_guard.finish();
                let open_root = self.file_tree.as_ref().map(|tree| tree.root.as_path());
                if git_branch_result_is_current(
                    generation,
                    &root,
                    self.git_branch_generation,
                    open_root,
                ) {
                    self.git_branch = branch;
                    iced::Task::none()
                } else {
                    // A read for a folder that is no longer open; read the
                    // one that is (if any) instead of waiting for the tick.
                    self.git_branch_task()
                }
            },
            Message::RefreshGitHistory => {
                if !self.git_history_guard.try_start() {
                    return iced::Task::none();
                }
                // pages still on their way belong to the old history
                self.git_history_generation = self.git_history_generation.wrapping_add(1);
                self.git_history_page_loading = false;
                let root = self.file_tree.as_ref().map(|t| t.root.clone());
                iced::Task::perform(
                    crate::features::git::load_history_page_async(
                        root,
                        self.git_history_generation,
                        0,
                        crate::features::git_graph::GraphBuilder::default(),
                    ),
                    Message::GitHistoryLoaded,
                )
            },
            Message::LoadMoreGitHistory => {
                if self.git_history_exhausted
                    || self.git_history_page_loading
                    || self.git_history_guard.is_running()
                    || self.git_history.is_empty()
                {
                    return iced::Task::none();
                }
                self.git_history_page_loading = true;
                let root = self.file_tree.as_ref().map(|t| t.root.clone());
                iced::Task::perform(
                    crate::features::git::load_history_page_async(
                        root,
                        self.git_history_generation,
                        self.git_history.len(),
                        self.git_graph_builder.clone(),
                    ),
                    Message::GitHistoryLoaded,
                )
            },
            Message::GitHistoryLoaded(page) => {
                if page.generation != self.git_history_generation {
                    return iced::Task::none();
                }
                if page.skip == 0 {
                    self.git_history_guard.finish();
                    self.git_graph = page.graph;
                    self.git_history = page.commits;
                } else if page.skip == self.git_history.len() {
                    self.git_history_page_loading = false;
                    self.git_graph.extend(page.graph);
                    self.git_history.extend(page.commits);
                } else {
                    // a page for a position the list has already moved past
                    return iced::Task::none();
                }
                self.git_graph_builder = page.builder;
                self.git_history_exhausted = page.exhausted;
                iced::Task::none()
            },
            Message::GitShowAllChanges => {
                self.git_show_all_changes = true;
                iced::Task::none()
            },
            Message::GitPanelScrolled {
                offset,
                viewport,
                content,
            } => {
                // iced also reports a scroll when the widget tree is rebuilt, which
                // the card's own opening does, so only a changed offset counts
                if (offset - self.git_scroll_offset).abs() > f32::EPSILON {
                    // rows move under a still cursor, so the card would point at the wrong commit
                    self.git_card = None;
                    self.git_card_hovered = false;
                }
                self.git_scroll_offset = offset;
                self.git_viewport_h = viewport;
                let margin = crate::ui::sidebar::HISTORY_PREFETCH_ROWS as f32
                    * crate::ui::git_graph::ROW_HEIGHT;
                if crate::features::virtual_list::near_end(offset, viewport, content, margin) {
                    // ignored unless the panel has another page to fetch
                    return iced::Task::done(Message::LoadMoreGitHistory);
                }
                iced::Task::none()
            },
            Message::GitCommitHovered(hash) => {
                self.git_hover_token = self.git_hover_token.wrapping_add(1);
                self.git_hover_hash = Some(hash.clone());
                if self.git_card.is_some() {
                    // moving between rows while a card is open swaps it at once
                    return self.show_git_card(hash);
                }
                let token = self.git_hover_token;
                iced::Task::perform(
                    async move {
                        tokio::time::sleep(GIT_CARD_OPEN_DELAY).await;
                        token
                    },
                    Message::GitCardShow,
                )
            },
            Message::GitCommitUnhovered => {
                self.git_hover_hash = None;
                self.schedule_git_card_hide()
            },
            Message::GitCardShow(token) => {
                if token != self.git_hover_token {
                    return iced::Task::none();
                }
                match self.git_hover_hash.clone() {
                    Some(hash) => self.show_git_card(hash),
                    None => iced::Task::none(),
                }
            },
            Message::GitCardHide(token) => {
                if token == self.git_hover_token && !self.git_card_hovered {
                    self.git_card = None;
                }
                iced::Task::none()
            },
            Message::GitCardHovered(hovered) => {
                self.git_card_hovered = hovered;
                if hovered {
                    // cancels any close timer already running
                    self.git_hover_token = self.git_hover_token.wrapping_add(1);
                    iced::Task::none()
                } else {
                    self.schedule_git_card_hide()
                }
            },
            Message::GitCommitDetailLoaded(hash, detail) => {
                self.git_detail_loading.remove(&hash);
                if let Some(detail) = detail {
                    self.git_commit_details.insert(hash, detail);
                }
                iced::Task::none()
            },
            Message::OpenUrl(url) => {
                // the card builds these itself; refuse anything that is not a web link
                crate::browser::open_https_url(&url);
                iced::Task::none()
            },
            Message::CopyText(text) => iced::clipboard::write(text),
            Message::OpenCommitTab(hash) => {
                // the card is in the way once a click has opened the commit info
                self.git_card = None;
                self.git_card_hovered = false;

                let path = PathBuf::from(format!("commit:{hash}"));
                let idx = match self.tabs.iter().position(|t| t.path == path) {
                    // already open, whether pinned or as the current preview
                    Some(idx) => idx,
                    None => {
                        let name = self.commit_tab_name(&hash);
                        let kind = TabKind::Commit {
                            hash: hash.clone(),
                            diff: None,
                            collapsed: std::collections::HashSet::new(),
                            preview: true,
                        };
                        let preview_slot = self
                            .tabs
                            .iter()
                            .position(|t| matches!(t.kind, TabKind::Commit { preview: true, .. }));
                        match preview_slot {
                            // the preview tab moves on to this commit
                            Some(idx) => {
                                let tab = &mut self.tabs[idx];
                                tab.path = path;
                                tab.name = name;
                                tab.kind = kind;
                                idx
                            },
                            None => {
                                self.tabs.push(Tab {
                                    id: TabId::next(),
                                    path,
                                    name,
                                    kind,
                                    autosave_requested_at: None,
                                    autosave_in_flight: false,
                                    plugin_edited: false,
                                    disk_mtime: None,
                                    disk_conflict: Default::default(),
                                });
                                self.tabs.len() - 1
                            },
                        }
                    },
                };

                let needs_diff = matches!(&self.tabs[idx].kind, TabKind::Commit { diff: None, .. });
                let select = self.update(Message::TabSelected(idx));
                let details = self.fetch_commit_detail(hash.clone());
                if !needs_diff {
                    return iced::Task::batch([select, details]);
                }
                let root = self.file_tree.as_ref().map(|t| t.root.clone());
                let diff = iced::Task::perform(
                    crate::features::git_diff::load_commit_diff_async(root, hash.clone()),
                    move |files| Message::GitCommitDiffLoaded(hash.clone(), files),
                );
                iced::Task::batch([select, details, diff])
            },
            Message::PinCommit(hash) => {
                for tab in &mut self.tabs {
                    if let TabKind::Commit {
                        hash: shown,
                        preview,
                        ..
                    } = &mut tab.kind
                    {
                        if *shown == hash {
                            *preview = false;
                        }
                    }
                }
                iced::Task::none()
            },
            Message::PreviewTabPressed(idx) => {
                let double =
                    self.preview_tab_pressed_at.is_some_and(|at| at.elapsed() < DOUBLE_CLICK);

                // a third press should start counting again, not pin twice
                self.preview_tab_pressed_at = if double {
                    None
                } else {
                    Some(Instant::now())
                };
                if double {
                    if let Some(Tab {
                        kind: TabKind::Commit { preview, .. },
                        ..
                    }) = self.tabs.get_mut(idx)
                    {
                        *preview = false;
                    }
                }
                self.update(Message::TabSelected(idx))
            },
            Message::GitCommitDiffLoaded(hash, files) => {
                // the preview tab may have moved on to another commit by now
                let slot = self.tabs.iter_mut().find_map(|tab| match &mut tab.kind {
                    TabKind::Commit {
                        hash: shown, diff, ..
                    } if *shown == hash => Some(diff),
                    _ => None,
                });
                if let Some(diff) = slot {
                    *diff = Some(files);
                }
                iced::Task::none()
            },
            Message::ToggleCommitFile(file) => {
                let active = self.active_tab.and_then(|idx| self.tabs.get_mut(idx));
                if let Some(Tab {
                    kind: TabKind::Commit { collapsed, .. },
                    ..
                }) = active
                {
                    if !collapsed.remove(&file) {
                        collapsed.insert(file);
                    }
                }
                iced::Task::none()
            },
            Message::ChatNewSession => {
                let session = crate::features::chat::ChatSession::new(String::new(), String::new());
                self.active_chat_session = Some(session.id.clone());
                self.chat_sessions.insert(0, session);
                self.persist_chat_sessions();
                iced::Task::none()
            },
            Message::ChatSelectSession(id) => {
                self.active_chat_session = Some(id);
                self.chat_model_picker_open = false;
                iced::Task::none()
            },
            Message::ChatBackToHistory => {
                self.active_chat_session = None;
                self.chat_model_picker_open = false;
                iced::Task::none()
            },
            Message::ChatToggleModelPicker => {
                self.chat_model_picker_open = !self.chat_model_picker_open;
                self.chat_model_search.clear();
                self.chat_picker_provider = if self.chat_model_picker_open {
                    self.active_chat_session().map(|s| s.provider.clone()).filter(|p| !p.is_empty())
                } else {
                    None
                };
                if self.chat_model_picker_open {
                    let browse_provider = self.chat_picker_provider.clone().unwrap_or_else(|| {
                        crate::features::chat_providers::PROVIDERS[0].name.to_string()
                    });
                    self.ensure_models_fetched(&browse_provider)
                } else {
                    iced::Task::none()
                }
            },
            Message::ChatPickerProviderSelected(provider) => {
                self.chat_picker_provider = Some(provider.clone());
                self.ensure_models_fetched(&provider)
            },
            Message::ChatModelSearchChanged(text) => {
                self.chat_model_search = text;
                iced::Task::none()
            },
            Message::ChatModelPicked(provider, model) => {
                if let Some(session) = self.active_chat_session_mut() {
                    if session.provider != provider {
                        session.backend_session = None;
                    }
                    session.provider = provider;
                    session.model = model;
                }
                self.chat_model_picker_open = false;
                self.chat_model_search.clear();
                self.persist_chat_sessions();
                iced::Task::none()
            },
            Message::ChatInputChanged(text) => {
                self.chat_input = text;
                iced::Task::none()
            },
            Message::ChatSend => {
                let content = self.chat_input.trim().to_string();
                if content.is_empty() || self.chat_in_flight.is_some() {
                    return iced::Task::none();
                }

                let Some(session) = self.active_chat_session_mut() else {
                    return iced::Task::none();
                };
                session.push(crate::features::chat::ChatMessage::user(content));
                self.chat_input.clear();
                self.persist_chat_sessions();

                let session = self.active_chat_session().expect("just pushed to it");
                let session_id = session.id.clone();
                let provider = crate::features::chat_providers::by_name(&session.provider);
                let model = session.model.clone();
                let history = session.messages.clone();
                let backend_session = session.backend_session.clone();

                let Some(provider) = provider.filter(|_| !model.is_empty()) else {
                    if let Some(session) = self.active_chat_session_mut() {
                        session.push(crate::features::chat::ChatMessage::assistant(
                            "Pick a provider and model above before sending a message.",
                        ));
                    }
                    self.persist_chat_sessions();
                    return iced::Task::none();
                };

                if provider.uses_account() {
                    let api = provider.api;
                    let request = crate::features::account_chat::AccountRequest {
                        model,
                        session: backend_session,
                        history,
                    };
                    let tracked_id = session_id.clone();
                    let task = iced::Task::perform(
                        async move {
                            let result = crate::features::account_chat::send(api, request).await;
                            (session_id, result)
                        },
                        |(session_id, result)| Message::ChatResponseReceived(session_id, result),
                    );
                    return self.track_chat_request(tracked_id, task);
                }

                let Some(api_key) = self.provider_api_key(provider.id).map(str::to_string) else {
                    if let Some(session) = self.active_chat_session_mut() {
                        session.push(crate::features::chat::ChatMessage::assistant(format!(
                            "No API key attached for {}. Add one in Settings → Providers.",
                            provider.name
                        )));
                    }
                    self.persist_chat_sessions();
                    return iced::Task::none();
                };

                let provider_id = provider.id.to_string();
                let tracked_id = session_id.clone();

                let task = iced::Task::perform(
                    async move {
                        let provider = crate::features::chat_providers::by_id(&provider_id)
                            .expect("provider id was resolved just before spawning this task");
                        let result = crate::features::ai_client::send_message(
                            provider, &api_key, &model, &history,
                        )
                        .await
                        .map(|text| crate::features::chat::ChatReply {
                            text,
                            backend_session: None,
                        });
                        (session_id, result)
                    },
                    |(session_id, result)| Message::ChatResponseReceived(session_id, result),
                );
                self.track_chat_request(tracked_id, task)
            },
            Message::ChatCancel => {
                if let Some((session_id, handle)) = self.chat_in_flight.take() {
                    handle.abort();
                    if let Some(session) =
                        self.chat_sessions.iter_mut().find(|s| s.id == session_id)
                    {
                        session.push(crate::features::chat::ChatMessage::assistant(
                            "Stopped before a reply arrived.",
                        ));
                    }
                    self.persist_chat_sessions();
                }
                iced::Task::none()
            },
            Message::ChatResponseReceived(session_id, result) => {
                self.chat_in_flight = None;
                if let Some(session) = self.chat_sessions.iter_mut().find(|s| s.id == session_id) {
                    let message = match result {
                        Ok(reply) => {
                            session.backend_session = reply.backend_session;
                            crate::features::chat::ChatMessage::assistant(reply.text)
                        },
                        Err(error) => {
                            crate::features::chat::ChatMessage::assistant(format!("Error: {error}"))
                        },
                    };
                    session.push(message);
                }
                self.persist_chat_sessions();
                iced::Task::none()
            },
            Message::ProviderModelsFetched(provider_id, result) => {
                let state = match result {
                    Ok(models) => crate::features::ai_client::ModelFetchState::Loaded(models),
                    Err(error) => crate::features::ai_client::ModelFetchState::Error(error),
                };
                self.provider_model_state.insert(provider_id, state);
                iced::Task::none()
            },
            Message::ChatDeleteSession(id) => {
                self.chat_sessions.retain(|s| s.id != id);
                if self.active_chat_session.as_deref() == Some(id.as_str()) {
                    self.active_chat_session = None;
                }
                if self.chat_rename_target.as_deref() == Some(id.as_str()) {
                    self.chat_rename_target = None;
                    self.chat_rename_input.clear();
                }
                self.persist_chat_sessions();
                iced::Task::none()
            },
            Message::ChatRenameStart(id) => {
                if let Some(session) = self.chat_sessions.iter().find(|s| s.id == id) {
                    self.chat_rename_input = session.title.clone();
                    self.chat_rename_target = Some(id);
                    return iced::widget::operation::focus(self.chat_rename_input_id.clone());
                }
                iced::Task::none()
            },
            Message::ChatRenameInputChanged(value) => {
                self.chat_rename_input = value;
                iced::Task::none()
            },
            Message::ChatRenameCancel => {
                self.chat_rename_target = None;
                self.chat_rename_input.clear();
                iced::Task::none()
            },
            Message::ChatRenameSubmit => {
                if let Some(id) = self.chat_rename_target.take() {
                    let new_title = self.chat_rename_input.trim().to_string();
                    if !new_title.is_empty() {
                        if let Some(session) = self.chat_sessions.iter_mut().find(|s| s.id == id) {
                            session.title = new_title;
                        }
                        self.persist_chat_sessions();
                    }
                }
                self.chat_rename_input.clear();
                iced::Task::none()
            },
            Message::ToggleSidebar => {
                self.sidebar_visible = !self.sidebar_visible;
                iced::Task::none()
            },
            Message::ToggleFullscreen(_mode) => {
                window::oldest().and_then(move |id| window::maximize(id, true))
            },
            Message::PreviewMarkdown => {
                let Some(idx) = self.active_tab else {
                    return iced::Task::none();
                };

                let Some(tab) = self.tabs.get(idx) else {
                    return iced::Task::none();
                };

                if !Self::is_markdown_path(&tab.path) {
                    return iced::Task::none();
                }

                let TabKind::Editor {
                    ref code_editor, ..
                } = tab.kind
                else {
                    return iced::Task::none();
                };

                if self
                    .markdown_preview
                    .as_ref()
                    .is_some_and(|preview| preview.source_path == tab.path)
                {
                    self.markdown_preview = None;
                } else {
                    self.markdown_preview = Some(MarkdownPreviewPane {
                        source_path: tab.path.clone(),
                        state: frostmark::MarkState::with_html_and_markdown(&code_editor.content()),
                    });
                }

                iced::Task::none()
            },
            Message::MarkdownLinkClicked(uri) => {
                self.update_message(Message::OpenUrl(uri.to_string()))
            },
            Message::MarkdownPreviewLinkClicked(href) => {
                let Some(source_dir) = self
                    .markdown_preview
                    .as_ref()
                    .and_then(|preview| preview.source_path.parent())
                    .map(Path::to_path_buf)
                else {
                    return iced::Task::none();
                };
                let workspace_root = self.file_tree.as_ref().map(|tree| tree.root.clone());

                match crate::features::markdown_link::classify(
                    &href,
                    &source_dir,
                    workspace_root.as_deref(),
                ) {
                    PreviewLink::Web(url) => {
                        if !crate::browser::open_web_link(&url) {
                            self.notification =
                                Some(Notification::error(format!("Can't open {url}")));
                        }
                        iced::Task::none()
                    },
                    PreviewLink::File(path) => self.update_message(Message::FileClicked(path)),
                    PreviewLink::Anchor => iced::Task::none(),
                    PreviewLink::Unsupported => {
                        self.notification = Some(Notification::error(format!("Can't open {href}")));
                        iced::Task::none()
                    },
                }
            },
            Message::ToggleSearch => {
                if self.search_visible {
                    self.search_visible = false;
                    self.search_query.clear();
                    self.search_results.clear();
                } else {
                    self.search_visible = true;
                    self.vim_refresh_cursor_style();
                    return iced::widget::operation::focus(self.search_input_id.clone());
                }
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::SearchQueryChanged(query) => {
                self.search_query = query.clone();
                if query.len() < 2 {
                    self.search_results.clear();
                    return iced::Task::none();
                }
                if let Some(ref tree) = self.file_tree {
                    let root = tree.root.clone();
                    iced::Task::perform(
                        async move {
                            let results = crate::features::search::search_workspace(&root, &query);
                            (query, results)
                        },
                        |(query, results)| Message::SearchCompleted(query, results),
                    )
                } else {
                    iced::Task::none()
                }
            },
            Message::SearchCompleted(query, results) => {
                if search_results_are_current(&self.search_query, &query) {
                    self.search_results = results;
                }
                iced::Task::none()
            },
            Message::SearchResultClicked(path, _line_number) => {
                self.search_visible = false;
                self.search_query.clear();
                self.search_results.clear();
                if let Some(ref mut tree) = self.file_tree {
                    tree.select(path.clone());
                }
                if let Some(idx) = self.tabs.iter().position(|t| t.path == path) {
                    self.active_tab = Some(idx);
                    self.vim_refresh_cursor_style();
                    return iced::Task::none();
                }
                if Self::should_confirm_sensitive_open(&path) {
                    self.pending_sensitive_open = Some(path);
                    return iced::Task::none();
                }
                self.open_workspace_path_task(path)
            },
            Message::ToggleFileFinder => {
                self.file_finder_visible = !self.file_finder_visible;
                if !self.file_finder_visible {
                    self.file_finder_query.clear();
                    self.file_finder_results.clear();
                    self.file_finder_selected = 0;
                    self.vim_refresh_cursor_style();
                    return iced::Task::none();
                }
                self.vim_refresh_cursor_style();
                iced::widget::operation::focus(self.file_finder_input_id.clone())
            },
            Message::FileFinderQueryChanged(query) => {
                self.file_finder_query = query.clone();
                self.file_finder_selected = 0;
                if query.is_empty() {
                    self.file_finder_results.clear();
                } else {
                    self.file_finder_results = crate::features::search::fuzzy_find_files(
                        &query,
                        &self.all_workspace_files,
                        20,
                    );
                }
                iced::widget::operation::focus(self.file_finder_input_id.clone())
            },
            Message::FileFinderNavigate(delta) => {
                if !self.file_finder_visible {
                    return iced::Task::none();
                }
                let count = if self.file_finder_query.is_empty() {
                    self.recent_files.len()
                } else {
                    self.file_finder_results.len()
                };
                if count == 0 {
                    return iced::Task::none();
                }
                let current = self.file_finder_selected as i32;
                let next = (current + delta).rem_euclid(count as i32) as usize;
                self.file_finder_selected = next;
                iced::Task::none()
            },
            Message::FileFinderSelect => {
                if !self.file_finder_visible {
                    return iced::Task::none();
                }
                let path = if self.file_finder_query.is_empty() {
                    self.recent_files.get(self.file_finder_selected).cloned()
                } else {
                    self.file_finder_results
                        .get(self.file_finder_selected)
                        .map(|(_, _, p)| p.clone())
                };
                self.file_finder_visible = false;
                self.file_finder_query.clear();
                self.file_finder_results.clear();
                self.file_finder_selected = 0;
                if let Some(path) = path {
                    return self.update(Message::FileClicked(path));
                }
                iced::Task::none()
            },
            Message::ToggleFuzzyFinder => {
                if self.fuzzy_finder.open {
                    self.fuzzy_finder.close();
                    self.vim_refresh_cursor_style();
                    iced::Task::none()
                } else {
                    self.fuzzy_finder.toggle();
                    self.fuzzy_finder.update_preview();
                    self.vim_refresh_cursor_style();
                    iced::widget::operation::focus(self.fuzzy_finder.input_id.clone())
                }
            },
            Message::FuzzyFinderQueryChanged(query) => {
                if !self.fuzzy_finder.open {
                    return iced::Task::none();
                }
                self.fuzzy_finder.input = query;
                self.fuzzy_finder.filter();
                self.fuzzy_finder.update_preview();
                iced::widget::operation::focus(self.fuzzy_finder.input_id.clone())
            },
            Message::FuzzyFinderNavigate(delta) => {
                if self.remote_picker.open {
                    self.remote_picker.navigate(delta);
                    return iced::Task::none();
                }
                if self.command_palette.open {
                    let count = self.command_palette.filtered_commands.len();
                    if count == 0 {
                        return iced::Task::none();
                    }
                    let current = self.command_palette_selected as i32;
                    let next = (current + delta).rem_euclid(count as i32) as usize;
                    self.command_palette_selected = next;
                    return iced::Task::none();
                }

                if !self.fuzzy_finder.open {
                    return iced::Task::none();
                }
                self.fuzzy_finder.navigate(delta);
                iced::Task::none()
            },
            Message::FuzzyFinderSelect => {
                if self.remote_picker.open {
                    return self.choose_remote_picker_row(self.remote_picker.selected);
                }
                if self.command_palette.open {
                    if let Some(cmd) =
                        self.command_palette.filtered_commands.get(self.command_palette_selected)
                    {
                        let command_name = cmd.name.clone();
                        self.close_command_palette();
                        return self.execute_palette_command(&command_name);
                    }
                    return iced::Task::none();
                }

                if !self.fuzzy_finder.open {
                    return iced::Task::none();
                }
                if let Some(path) = self.fuzzy_finder.select() {
                    return self.update(Message::FileClicked(path));
                }
                iced::Task::none()
            },
            Message::EscapePressed => {
                if self.autocomplete.active {
                    self.autocomplete.cancel();
                } else if self.lsp_overlay.completion_visible || self.lsp_overlay.hover_visible {
                    self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                    self.pending_hover_request = None;
                } else if self.remote_picker.open {
                    self.remote_picker.close();
                } else if self.command_palette.open {
                    self.close_command_palette();
                } else if self.pending_sensitive_open.is_some() {
                    self.pending_sensitive_open = None;
                } else if self.command_input.open {
                    self.command_input.close();
                } else if self.find_replace.open {
                    self.find_replace.close();
                } else if self.fuzzy_finder.open {
                    self.fuzzy_finder.close();
                } else if self.file_finder_visible {
                    self.file_finder_visible = false;
                    self.file_finder_query.clear();
                    self.file_finder_results.clear();
                    self.file_finder_selected = 0;
                } else if self.search_visible {
                    self.search_visible = false;
                    self.search_query.clear();
                    self.search_results.clear();
                } else if self.theme_dropdown_open {
                    self.theme_dropdown_open = false;
                } else if self.settings_open {
                    self.settings_open = false;
                }
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::SensitiveFileOpenConfirm(confirmed) => {
                let path = self.pending_sensitive_open.take();
                if confirmed {
                    if let Some(path) = path {
                        return self.open_workspace_path_task(path);
                    }
                }
                iced::Task::none()
            },
            Message::ToggleCommandPalette => {
                let include_markdown_render = self.active_tab_supports_markdown_preview();
                let include_disconnect = self.is_remote();
                self.command_palette.toggle(include_markdown_render, include_disconnect);
                self.command_palette_selected = 0;
                if self.command_palette.open {
                    self.blur_editor_for_palette();
                    return iced::widget::operation::focus(self.command_palette_input_id.clone());
                }
                self.close_command_palette();
                iced::Task::none()
            },
            Message::CommandPaletteQueryChanged(query) => {
                self.command_palette.input = query;
                self.command_palette.filter_commands(
                    self.active_tab_supports_markdown_preview(),
                    self.is_remote(),
                );
                self.command_palette_selected = 0;
                iced::widget::operation::focus(self.command_palette_input_id.clone())
            },
            Message::CommandPaletteSelect(command_name) => {
                self.close_command_palette();
                self.reset_script_run_budget();
                self.execute_palette_command(&command_name)
            },
            Message::CommandPaletteNavigate(delta) => {
                if !self.command_palette.open {
                    return iced::Task::none();
                }
                let count = self.command_palette.filtered_commands.len();
                if count == 0 {
                    return iced::Task::none();
                }
                let current = self.command_palette_selected as i32;
                let next = (current + delta).rem_euclid(count as i32) as usize;
                self.command_palette_selected = next;
                iced::Task::none()
            },
            Message::ToggleTerminal => self.toggle_terminal_panel(),
            Message::TerminalEvent(iced_term::Event::BackendCall(id, cmd)) => {
                if let Some(term) = self.terminal_pane.as_mut() {
                    if term.id == id
                        && term.handle(iced_term::Command::ProxyToBackend(cmd))
                            == iced_term::actions::Action::Shutdown
                    {
                        self.terminal_open = false;
                        self.focused_pane = FocusPane::Editor;
                        self.vim_refresh_cursor_style();
                    }
                }
                iced::Task::none()
            },
            Message::ToggleFindReplace => {
                self.find_replace.toggle();
                if self.find_replace.open {
                    self.vim_refresh_cursor_style();
                    return iced::widget::operation::focus(self.find_input_id.clone());
                }
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::FindQueryChanged(query) => {
                self.find_replace.find_text = query;
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get(idx) {
                        if let TabKind::Editor {
                            ref code_editor, ..
                        } = tab.kind
                        {
                            let text = code_editor.content();
                            self.find_replace.find_matches(&text);
                        }
                    }
                }
                iced::Task::none()
            },
            Message::ReplaceQueryChanged(query) => {
                self.find_replace.replace_text = query;
                iced::Task::none()
            },
            Message::FindNext => {
                self.find_replace.go_to_next_match();
                iced::Task::none()
            },
            Message::FindPrev => {
                self.find_replace.go_to_prev_match();
                iced::Task::none()
            },
            Message::ReplaceOne => {
                let mut edited = None;
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ref mut buffer,
                            ..
                        } = tab.kind
                        {
                            let mut text = code_editor.content();
                            // Refresh the byte ranges so they match the current
                            // text, not a stale search from before an edit.
                            self.find_replace.find_matches(&text);
                            if self.find_replace.current_match >= self.find_replace.matches.len() {
                                self.find_replace.current_match =
                                    self.find_replace.matches.len().saturating_sub(1);
                            }
                            self.find_replace.replace_next(&mut text);
                            let task = code_editor.replace_content(&text);
                            buffer.set_text(&text);
                            edited = Some((task, code_editor.cursor_position()));
                        }
                    }
                }
                self.vim_refresh_cursor_style();
                match edited {
                    Some((task, (line, col))) => {
                        self.cursor_line = line + 1;
                        self.cursor_col = col + 1;
                        self.queue_autosave_for_active_tab();
                        self.schedule_symbol_refresh(super::SYMBOL_REFRESH_DELAY);
                        task.map(Message::CodeEditorEvent)
                    },
                    None => iced::Task::none(),
                }
            },
            Message::ReplaceAll => {
                let mut edited = None;
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Editor {
                            ref mut code_editor,
                            ref mut buffer,
                            ..
                        } = tab.kind
                        {
                            let mut text = code_editor.content();
                            // Refresh the byte ranges so they match the current
                            // text, not a stale search from before an edit.
                            self.find_replace.find_matches(&text);
                            self.find_replace.replace_all(&mut text);
                            let task = code_editor.replace_content(&text);
                            buffer.set_text(&text);
                            edited = Some((task, code_editor.cursor_position()));
                        }
                    }
                }
                self.vim_refresh_cursor_style();
                match edited {
                    Some((task, (line, col))) => {
                        self.cursor_line = line + 1;
                        self.cursor_col = col + 1;
                        self.queue_autosave_for_active_tab();
                        self.schedule_symbol_refresh(super::SYMBOL_REFRESH_DELAY);
                        task.map(Message::CodeEditorEvent)
                    },
                    None => iced::Task::none(),
                }
            },
            Message::ToggleCaseSensitive => {
                self.find_replace.case_sensitive = !self.find_replace.case_sensitive;
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get(idx) {
                        if let TabKind::Editor {
                            ref code_editor, ..
                        } = tab.kind
                        {
                            let text = code_editor.content();
                            self.find_replace.find_matches(&text);
                        }
                    }
                }
                iced::Task::none()
            },
            Message::ToggleLineComment => {
                self.update(Message::CodeEditorEvent(EditorMessage::ToggleComment))
            },
            Message::ToggleSettings => {
                self.settings_open = !self.settings_open;
                self.theme_dropdown_open = false;
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::SettingsNavigate(section) => {
                if section == "__toggle_theme_dropdown__" {
                    self.theme_dropdown_open = !self.theme_dropdown_open;
                    if self.theme_dropdown_open {
                        // Pick up themes added to ~/.config/pinel/themes since startup.
                        let (names, warnings) =
                            crate::config::theme_manager::available_theme_names();
                        self.theme_names = names;
                        if let Some(message) = crate::app::config_problems_message(&warnings) {
                            self.notification = Some(Notification::error(message));
                        }
                    }
                } else {
                    if section == "providers" {
                        self.refresh_providers_key_input();
                    }
                    if section == "plugins" {
                        self.refresh_plugin_listing();
                    }
                    self.settings_section = section;
                    self.theme_dropdown_open = false;
                }
                iced::Task::none()
            },
            Message::OpenProviderSettings => {
                self.settings_open = true;
                self.settings_section = "providers".to_string();
                self.theme_dropdown_open = false;
                self.refresh_providers_key_input();
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::SettingsAppearanceChanged(name, value) => {
                match self.editor_preferences.set_option(name, value) {
                    Ok(()) => self.apply_option_change(name),
                    Err(error) => self.notification = Some(Notification::error(error)),
                }
                iced::Task::none()
            },
            Message::SettingsUiScaleChanged(value) => {
                if value.is_finite() {
                    self.editor_preferences.ui_scale = value.clamp(0.8, 1.5);
                }
                iced::Task::none()
            },
            Message::SettingsEditorFontSizeChanged(value) => {
                if value.is_finite() {
                    self.editor_preferences.editor_font_size = value.clamp(12.0, 24.0);
                    self.apply_typography_to_tabs();
                }
                iced::Task::none()
            },
            Message::SettingsTerminalFontSizeChanged(value) => {
                if value.is_finite() {
                    self.editor_preferences.terminal_font_size = value.clamp(12.0, 24.0);
                    self.apply_typography_to_tabs();
                }
                iced::Task::none()
            },
            Message::SettingsToggleCodeWeight => {
                self.editor_preferences.medium_code_font =
                    !self.editor_preferences.medium_code_font;
                self.apply_typography_to_tabs();
                iced::Task::none()
            },
            Message::SettingsTabSizeChanged(val) => {
                if let Ok(size) = val.parse::<usize>() {
                    self.editor_preferences.tab_size = size.clamp(1, 16);
                }
                iced::Task::none()
            },
            Message::SettingsToggleUseSpaces => {
                self.editor_preferences.use_spaces = !self.editor_preferences.use_spaces;
                self.apply_indent_style_to_tabs();
                iced::Task::none()
            },
            Message::SettingsToggleAutoIndent => {
                self.editor_preferences.auto_indent_enabled =
                    !self.editor_preferences.auto_indent_enabled;
                self.apply_auto_indent_to_tabs();
                iced::Task::none()
            },
            Message::SettingsToggleShowWhitespace => {
                self.editor_preferences.show_whitespace = !self.editor_preferences.show_whitespace;
                self.apply_show_whitespace_to_tabs();
                iced::Task::none()
            },
            Message::SettingsToggleFollowSystemAppearance => {
                self.editor_preferences.follow_system_appearance =
                    !self.editor_preferences.follow_system_appearance;
                self.theme_dropdown_open = false;
                let _ = self.save_preferences();
                if self.editor_preferences.follow_system_appearance {
                    iced::system::theme().map(Message::SystemAppearanceChanged)
                } else {
                    // Back to the single chosen theme.
                    let name = self.editor_preferences.theme_name.clone();
                    self.apply_named_theme(&name);
                    iced::Task::none()
                }
            },
            Message::SettingsSelectLightTheme(name) => {
                self.editor_preferences.light_theme_name = name;
                let _ = self.save_preferences();
                self.apply_system_appearance_theme();
                iced::Task::none()
            },
            Message::SettingsSelectDarkTheme(name) => {
                self.editor_preferences.dark_theme_name = name;
                let _ = self.save_preferences();
                self.apply_system_appearance_theme();
                iced::Task::none()
            },
            Message::SystemAppearanceChanged(mode) => {
                self.system_appearance = Some(mode);
                self.apply_system_appearance_theme();
                iced::Task::none()
            },
            Message::SettingsToggleShowBreadcrumbs => {
                self.editor_preferences.show_breadcrumbs =
                    !self.editor_preferences.show_breadcrumbs;
                if self.editor_preferences.show_breadcrumbs {
                    self.symbols_empty_replies = 0;
                    self.schedule_symbol_refresh(Duration::ZERO);
                }
                iced::Task::none()
            },
            Message::SettingsToggleVimMode => {
                self.editor_preferences.vim_mode_enabled =
                    !self.editor_preferences.vim_mode_enabled;
                self.apply_vim_mode_to_tabs();
                iced::Task::none()
            },
            Message::SettingsToggleDiscordRpc => {
                self.editor_preferences.discord_rpc_enabled =
                    !self.editor_preferences.discord_rpc_enabled;

                if self.editor_preferences.discord_rpc_enabled {
                    // Connecting is a local IPC handshake ( a unix socket /
                    // named pipe that either exits or doesn't), so it
                    // returns quickly even when Discord isn't running
                    let mut client = crate::discord_rpc::DiscordRpcClient::new();
                    client.connect();
                    self.discord_rpc_client = Some(client);
                    // Send the first update immediately rather than leaving
                    // the presence blank for up to 15s until the next tick.
                    self.sync_discord_presence();
                } else if let Some(mut client) = self.discord_rpc_client.take() {
                    client.clear_presence();
                }
                self.discord_rpc_last_sent = None;

                iced::Task::none()
            },
            Message::SettingsToggleRestoreSession => {
                self.editor_preferences.restore_session_enabled =
                    !self.editor_preferences.restore_session_enabled;
                iced::Task::none()
            },
            Message::SettingsToggleAutosave => {
                self.editor_preferences.autosave_enabled =
                    !self.editor_preferences.autosave_enabled;
                iced::Task::none()
            },
            Message::SettingsAutosaveIntervalChanged(val) => {
                if let Ok(interval) = val.parse::<u64>() {
                    self.editor_preferences.autosave_interval_ms = interval.clamp(30, 1000);
                }
                iced::Task::none()
            },
            Message::SettingsSavePreferences => {
                let _ = self.save_preferences();
                self.apply_indent_style_to_tabs();
                self.apply_auto_indent_to_tabs();
                self.apply_show_whitespace_to_tabs();
                self.apply_line_number_width_to_tabs();
                self.apply_vim_mode_to_tabs();
                self.notification = Some(Notification::success("Preferences saved"));
                iced::Task::none()
            },
            Message::SettingsSelectTheme(name) => {
                let Some((new_theme, warnings)) =
                    crate::config::theme_manager::load_named_theme(&name)
                else {
                    self.notification = Some(Notification::error(format!(
                        "theme \"{name}\" wasn't found"
                    )));
                    self.theme_dropdown_open = false;
                    return iced::Task::none();
                };
                self.notification =
                    crate::app::config_problems_message(&warnings).map(Notification::error);
                crate::theme::set_theme(new_theme);
                self.apply_editor_theme_to_tabs();
                self.active_theme_name = name.clone();
                self.editor_preferences.theme_name = name;
                self.theme_dropdown_open = false;
                let _ = self.save_preferences();
                iced::Task::none()
            },
            Message::SettingsReloadTheme => {
                use crate::config::theme_manager;
                let (t, warnings) = theme_manager::load_theme_with_warnings();
                self.notification =
                    crate::app::config_problems_message(&warnings).map(Notification::error);
                crate::theme::set_theme(t);
                self.apply_editor_theme_to_tabs();
                self.active_theme_name = "Custom (theme.lua)".to_string();
                self.editor_preferences.theme_name = "Custom (theme.lua)".to_string();
                self.theme_dropdown_open = false;
                let _ = self.save_preferences();
                iced::Task::none()
            },
            Message::SettingsToggleTabDragFloating => {
                self.editor_preferences.tab_drag_floating =
                    !self.editor_preferences.tab_drag_floating;
                iced::Task::none()
            },
            Message::SettingsLineNumberWidthChanged(val) => {
                if let Ok(w) = val.parse::<f32>() {
                    self.editor_preferences.line_number_width = w.clamp(20.0, 120.0);
                }
                iced::Task::none()
            },
            #[cfg(feature = "unstable-comet")]
            Message::SettingsToggleDeveloperMode => {
                self.editor_preferences.developer_mode = !self.editor_preferences.developer_mode;
                self.dev_log(format!(
                    "Developer mode {}",
                    if self.editor_preferences.developer_mode {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
                let _ = self.save_preferences();
                iced::Task::none()
            },
            Message::ToggleLsp => {
                self.lsp_enabled = !self.lsp_enabled;
                self.dev_log(format!(
                    "LSP support {}",
                    if self.lsp_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
                if !self.lsp_enabled {
                    self.lsp.stop_all_servers();
                    self.lsp_overlay = iced_code_editor::LspOverlayState::new();
                    self.pending_hover_request = None;
                }
                iced::Task::none()
            },
            #[cfg(feature = "unstable-comet")]
            Message::ToggleDeveloperPanel => {
                self.developer_panel_visible = !self.developer_panel_visible;
                iced::Task::none()
            },
            #[cfg(feature = "unstable-comet")]
            Message::ClearDeveloperLogs => {
                self.developer_logs.clear();
                self.dev_log("Logs cleared".to_string());
                iced::Task::none()
            },
            Message::ToggleCommandInput => {
                if self.command_input.open {
                    self.command_input.close();
                } else {
                    self.command_input.open();
                    self.vim_refresh_cursor_style();
                    return iced::widget::operation::focus(self.command_input_id.clone());
                }
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::CommandInputChanged(input) => {
                self.command_input.input = input;
                iced::Task::none()
            },
            Message::CommandInputSubmit => {
                if let Some(cmd) = self.command_input.process_command() {
                    self.command_input.close();
                    return self.execute_palette_command(&cmd);
                }
                self.command_input.close();
                iced::Task::none()
            },
            Message::WindowResized(width, height) => {
                // Resize events use zoomed logical coordinates; persist OS logical size.
                self.editor_preferences.window_width = (width as f32 * self.ui_scale()).max(640.0);
                self.editor_preferences.window_height =
                    (height as f32 * self.ui_scale()).max(480.0);
                self.window_size_dirty = true;
                self.window_size_save_token = self.window_size_save_token.wrapping_add(1);
                let token = self.window_size_save_token;
                iced::Task::perform(
                    async move {
                        tokio::time::sleep(WINDOW_SIZE_SAVE_DELAY).await;
                        token
                    },
                    Message::WindowSizeSave,
                )
            },
            Message::WindowSizeSave(token) => {
                if token == self.window_size_save_token && self.window_size_dirty {
                    self.flush_window_size();
                }
                iced::Task::none()
            },
            Message::WindowCloseRequested(id) => {
                let unsaved = super::remote::unsaved_tab_count(&self.tabs);
                if unsaved == 0 {
                    return self.update_message(Message::WindowCloseConfirmed(id));
                }
                let description = if unsaved == 1 {
                    "1 tab has unsaved changes. Quit and discard them?".to_string()
                } else {
                    format!("{unsaved} tabs have unsaved changes. Quit and discard them?")
                };
                iced::Task::perform(
                    Self::confirm_discard("Unsaved changes", description),
                    move |quit| {
                        if quit {
                            Message::WindowCloseConfirmed(id)
                        } else {
                            Message::FileTreeRefresh
                        }
                    },
                )
            },
            Message::WindowCloseConfirmed(id) => {
                self.flush_window_size();
                if self.editor_preferences.restore_session_enabled {
                    self.sync_session_state();
                }
                iced::window::close(id)
            },
            Message::NewFile => {
                let new_path = PathBuf::from("untitled");
                let editor = self.configured_code_editor("", "txt");
                self.tabs.push(Tab {
                    id: TabId::next(),
                    path: new_path,
                    name: "untitled".to_string(),
                    kind: TabKind::Editor {
                        code_editor: editor,
                        buffer: crate::features::editor_buffer::EditorBuffer::from_text(""),
                    },
                    autosave_requested_at: None,
                    autosave_in_flight: false,
                    plugin_edited: false,
                    disk_mtime: None,
                    disk_conflict: Default::default(),
                });
                self.active_tab = Some(self.tabs.len() - 1);
                self.cursor_line = 1;
                self.cursor_col = 1;
                self.autocomplete.cancel();
                self.vim_refresh_cursor_style();
                iced::Task::none()
            },
            Message::TabHoverEnter(idx) => {
                self.tab_hover_index = Some(idx);
                iced::Task::none()
            },
            Message::TabHoverExit(idx) => {
                if self.tab_hover_index == Some(idx) {
                    self.tab_hover_index = None;
                }
                iced::Task::none()
            },
            Message::TabPointerPressed(index) => {
                let origin = self.last_cursor_position;
                self.tab_pointer_press = Some((index, origin));
                self.tab_drag_start_x = origin.x + self.tab_bar_scroll_x;
                iced::Task::none()
            },
            Message::TabBarScrolled(x) => {
                self.tab_bar_scroll_x = x;
                self.update_tab_drag_target();
                iced::Task::none()
            },
            Message::TabBarWheel(x) => scroll_editor_tabs_by(x),
            Message::TabDragCancelled => {
                self.tab_pointer_press = None;
                self.tab_drag_index = None;
                self.tab_drag_target = None;
                iced::Task::none()
            },
            Message::TabDragEnd => {
                let pressed = self.tab_pointer_press.take();
                if let Some(from) = self.tab_drag_index.take() {
                    if let Some(to) = self.tab_drag_target.take().filter(|&to| to != from) {
                        let tab = self.tabs.remove(from);
                        self.tabs.insert(to, tab);
                        self.active_tab = self.active_tab.map(|active| {
                            if active == from {
                                to
                            } else if from < active && active <= to {
                                active - 1
                            } else if to <= active && active < from {
                                active + 1
                            } else {
                                active
                            }
                        });
                    }
                } else if let Some((index, _)) =
                    pressed.filter(|(index, _)| self.tab_hover_index == Some(*index))
                {
                    if let Some(tab) = self.tabs.get(index) {
                        if matches!(tab.kind, TabKind::Commit { preview: true, .. }) {
                            return self.update_message(Message::PreviewTabPressed(index));
                        }
                        if self.active_tab != Some(index) {
                            return self.update_message(Message::TabSelected(index));
                        }
                    }
                }
                iced::Task::none()
            },
            Message::SelectTabByIndex(idx) => {
                if idx < self.tabs.len() {
                    return self.update(Message::TabSelected(idx));
                }
                iced::Task::none()
            },
            Message::SaveAs => {
                let Some(id) = self.active_tab.and_then(|idx| self.tabs.get(idx)).map(|t| t.id)
                else {
                    return iced::Task::none();
                };
                iced::Task::perform(
                    async {
                        rfd::AsyncFileDialog::new()
                            .set_title("Save As")
                            .save_file()
                            .await
                            .map(|handle| handle.path().to_path_buf())
                    },
                    move |result| match result {
                        Some(path) => Message::SaveCurrentFileAs(id, path),
                        None => Message::FileTreeRefresh,
                    },
                )
            },
            Message::WakaTimeApiKeyChanged(key) => {
                self.wakatime.api_key = key;
                iced::Task::none()
            },
            Message::WakaTimeToggleKeyVisibility => {
                self.wakatime_key_visible = !self.wakatime_key_visible;
                iced::Task::none()
            },
            Message::WakaTimeCopyKey => {
                self.wakatime_copy_token = self.wakatime_copy_token.wrapping_add(1);
                self.wakatime_key_copied = true;
                let token = self.wakatime_copy_token;
                iced::Task::batch([
                    iced::clipboard::write(self.wakatime.api_key.clone()),
                    iced::Task::perform(
                        async move {
                            tokio::time::sleep(WAKATIME_COPIED_FLASH).await;
                            token
                        },
                        Message::WakaTimeCopiedReset,
                    ),
                ])
            },
            Message::WakaTimeCopiedReset(token) => {
                if token == self.wakatime_copy_token {
                    self.wakatime_key_copied = false;
                }
                iced::Task::none()
            },
            Message::WakaTimeApiUrlChanged(url) => {
                self.wakatime.api_url = url;
                iced::Task::none()
            },
            Message::SaveWakaTimeSettings => {
                let _ = wakatime::save(&self.wakatime);
                iced::Task::none()
            },
            Message::ProvidersSelect(provider_id) => {
                self.providers_selected = provider_id.clone();
                self.providers_key_input =
                    self.provider_api_key(&provider_id).unwrap_or_default().to_string();
                self.providers_key_visible = false;
                match crate::features::chat_providers::by_id(&provider_id) {
                    Some(provider) if provider.uses_account() => {
                        self.ensure_models_fetched(provider.name)
                    },
                    _ => iced::Task::none(),
                }
            },
            Message::ProvidersApiKeyChanged(key) => {
                self.providers_key_input = key;
                iced::Task::none()
            },
            Message::ProvidersToggleKeyVisibility => {
                self.providers_key_visible = !self.providers_key_visible;
                iced::Task::none()
            },
            Message::ProvidersSave => {
                let provider_id = self.providers_selected.clone();
                let key = self.providers_key_input.trim().to_string();

                self.provider_credentials.retain(|c| c.provider_id != provider_id);
                if !key.is_empty() {
                    self.provider_credentials.push(
                        crate::config::provider_store::ProviderCredential {
                            provider_id: provider_id.clone(),
                            api_key: key,
                        },
                    );
                }
                self.persist_provider_credentials();
                self.provider_model_state.remove(&provider_id);
                iced::Task::none()
            },
            Message::ProvidersRemove(provider_id) => {
                self.provider_credentials.retain(|c| c.provider_id != provider_id);
                self.persist_provider_credentials();
                self.provider_model_state.remove(&provider_id);
                if self.providers_selected == provider_id {
                    self.providers_key_input.clear();
                }
                iced::Task::none()
            },
            Message::ProvidersTestConnection(provider_id) => {
                self.provider_model_state.remove(&provider_id);
                let Some(provider) = crate::features::chat_providers::by_id(&provider_id) else {
                    return iced::Task::none();
                };
                if provider.uses_account() {
                    return self.fetch_account_models(provider);
                }
                let Some(api_key) = self.provider_api_key(&provider_id).map(str::to_string) else {
                    self.provider_model_state.insert(
                        provider_id,
                        crate::features::ai_client::ModelFetchState::Error(
                            "no API key attached".to_string(),
                        ),
                    );
                    return iced::Task::none();
                };

                self.provider_model_state.insert(
                    provider_id.clone(),
                    crate::features::ai_client::ModelFetchState::Loading,
                );

                iced::Task::perform(
                    async move {
                        let result =
                            crate::features::ai_client::list_models(provider, &api_key).await;
                        (provider_id, result)
                    },
                    |(provider_id, result)| Message::ProviderModelsFetched(provider_id, result),
                )
            },
            Message::ProvidersSignIn(provider_id) => {
                let is_codex =
                    crate::features::chat_providers::by_id(&provider_id).is_some_and(|p| {
                        p.api == crate::features::chat_providers::ProviderApi::CodexAccount
                    });
                if !is_codex || self.providers_sign_in_pending.is_some() {
                    return iced::Task::none();
                }
                self.providers_sign_in_pending = Some(provider_id.clone());
                iced::Task::perform(
                    async move {
                        let result = crate::features::account_chat::codex::sign_in()
                            .await
                            .map_err(|e| e.to_string());
                        (provider_id, result)
                    },
                    |(provider_id, result)| Message::ProviderSignInFinished(provider_id, result),
                )
            },
            Message::ProviderSignInFinished(provider_id, result) => {
                self.providers_sign_in_pending = None;
                match result {
                    Ok(()) => iced::Task::done(Message::ProvidersTestConnection(provider_id)),
                    Err(error) => {
                        self.provider_model_state.insert(
                            provider_id,
                            crate::features::ai_client::ModelFetchState::Error(error),
                        );
                        iced::Task::none()
                    },
                }
            },
            Message::DismissNotification => {
                self.notification = None;
                iced::Task::none()
            },
            Message::RunKeymapBinding(index) => self.run_keymap_binding(index),
            Message::StatusItemClicked(host, id) => self.click_status_item(host, id),
            Message::SettingsTogglePlugin(id) => self.toggle_plugin(&id),
            Message::ThemeFilesTick => {
                self.reload_theme_if_changed();
                iced::Task::none()
            },
            Message::LspTick => {
                if self.lsp_enabled {
                    self.request_due_document_symbols();
                    if let Some(pending) = self.pending_hover_request.as_mut() {
                        if !pending.requested
                            && pending.started_at.elapsed() >= super::HOVER_TRIGGER_DELAY
                        {
                            let should_clear = if let Some(idx) = self.active_tab {
                                if let Some(tab) = self.tabs.get_mut(idx) {
                                    if tab.path == pending.path {
                                        if let TabKind::Editor {
                                            ref mut code_editor,
                                            ..
                                        } = tab.kind
                                        {
                                            self.lsp_overlay
                                                .set_hover_position(pending.anchor_point);
                                            pending.requested = code_editor
                                                .lsp_request_hover_at_position(pending.position);
                                            !pending.requested
                                        } else {
                                            true
                                        }
                                    } else {
                                        true
                                    }
                                } else {
                                    true
                                }
                            } else {
                                true
                            };

                            if should_clear {
                                self.pending_hover_request = None;
                                if !self.lsp_overlay.hover_interactive {
                                    self.lsp_overlay.clear_hover();
                                }
                            }
                        }
                    }
                }

                // Drain LSP events from the shared channel
                let mut definition_task = iced::Task::none();
                for event in self.lsp.drain_events() {
                    match event {
                        iced_code_editor::LspEvent::Hover { text } => {
                            self.dev_log(format!("LSP: Hover received ({} chars)", text.len()));
                            if !text.trim().is_empty() {
                                self.lsp_overlay.show_hover(text);
                                if let Some(pending) = self.pending_hover_request.as_ref() {
                                    self.lsp_overlay.set_hover_position(pending.anchor_point);
                                }
                            } else {
                                self.lsp_overlay.clear_hover();
                            }
                        },
                        iced_code_editor::LspEvent::Completion { items } => {
                            self.dev_log(format!(
                                "LSP: Completion received ({} items)",
                                items.len()
                            ));
                            if !items.is_empty() {
                                // Only show LSP completion if prefix is at least 2 chars
                                let prefix = self
                                    .active_tab
                                    .and_then(|idx| self.tabs.get(idx))
                                    .map(|tab| {
                                        if let TabKind::Editor {
                                            ref code_editor, ..
                                        } = tab.kind
                                        {
                                            let content = code_editor.content();
                                            let line = content
                                                .lines()
                                                .nth(self.cursor_line.saturating_sub(1))
                                                .unwrap_or("");
                                            word_prefix_before(line, self.cursor_col)
                                        } else {
                                            String::new()
                                        }
                                    })
                                    .unwrap_or_default();
                                if prefix.chars().count() > 1 {
                                    let position = self
                                        .active_tab
                                        .and_then(|idx| self.tabs.get(idx))
                                        .and_then(|tab| {
                                            if let TabKind::Editor {
                                                ref code_editor, ..
                                            } = tab.kind
                                            {
                                                code_editor.cursor_screen_position()
                                            } else {
                                                None
                                            }
                                        })
                                        .unwrap_or(iced::Point::new(4.0, 4.0));
                                    self.lsp_overlay.set_completions(items, position);
                                    self.lsp_overlay.completion_filter = prefix;
                                    self.lsp_overlay.filter_completions();
                                } else {
                                    self.dev_log(format!(
                                        "LSP: Completion ignored (prefix_len={} <= 1)",
                                        prefix.chars().count()
                                    ));
                                }
                            }
                        },
                        iced_code_editor::LspEvent::Definition { uri, range } => {
                            self.dev_log(format!("LSP: Definition at {} {:?}", uri, range));
                            definition_task = self.open_definition(&uri, range.start);
                        },
                        iced_code_editor::LspEvent::Progress { .. } => {},
                        iced_code_editor::LspEvent::Diagnostics { uri, diagnostics } => {
                            self.receive_diagnostics(&uri, diagnostics);
                        },
                        iced_code_editor::LspEvent::DocumentSymbols { uri, symbols } => {
                            self.dev_log(format!(
                                "LSP: {} document symbols for {}",
                                symbols.len(),
                                uri
                            ));
                            self.receive_document_symbols(uri, symbols);
                        },
                        iced_code_editor::LspEvent::Log {
                            server_key,
                            message,
                        } => {
                            self.dev_log(format!("LSP [{}]: {}", server_key, message));
                            eprintln!("LSP [{}]: {}", server_key, message);
                        },
                    }
                }
                definition_task
            },
            Message::AutosaveTick => {
                if !self.editor_preferences.autosave_enabled || self.remote_save_blocked().is_some()
                {
                    return iced::Task::none();
                }

                let interval = Duration::from_millis(
                    self.editor_preferences.autosave_interval_ms.clamp(30, 1000),
                );
                let due = due_autosave_indices(
                    self.tabs.iter().map(|t| t.autosave_requested_at),
                    Instant::now(),
                    interval,
                );

                if due.is_empty() {
                    return iced::Task::none();
                }

                let tasks: Vec<_> =
                    due.into_iter().map(|idx| self.autosave_task_for_tab(idx)).collect();
                iced::Task::batch(tasks)
            },
            Message::DiscordRpcTick => {
                if !self.editor_preferences.discord_rpc_enabled {
                    return iced::Task::none();
                }

                // resend even when nothing changed
                self.discord_rpc_last_sent = None;
                self.sync_discord_presence();
                iced::Task::none()
            },
            Message::SessionSyncTick => {
                if !self.editor_preferences.restore_session_enabled {
                    return iced::Task::none();
                }

                self.sync_session_state();
                iced::Task::none()
            },
            Message::AutosaveFinished(path, saved_content, result) => {
                let Some(tab) = self.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return iced::Task::none();
                };

                tab.autosave_in_flight = false;

                match result {
                    Ok(mtime) => {
                        tab.disk_mtime = mtime;
                        if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                            if code_editor.content() == saved_content {
                                code_editor.mark_saved();
                                code_editor.lsp_did_save();
                                tab.autosave_requested_at = None;
                            } else {
                                tab.autosave_requested_at = Some(Instant::now());
                            }
                        }
                    },

                    Err(disk_sync::WriteError::ChangedOnDisk) => {
                        return self.ask_disk_conflict(&path);
                    },

                    Err(err) => {
                        tab.autosave_requested_at = Some(Instant::now());
                        self.notification =
                            Some(Notification::error(format!("Autosave failed: {err}")));
                        return self.after_remote_io_error();
                    },
                }

                iced::Task::none()
            },
            #[cfg(feature = "video")]
            Message::VideoTogglePause => {
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Video { ref mut player } = tab.kind {
                            player.set_paused(!player.paused());
                        }
                    }
                }
                iced::Task::none()
            },
            #[cfg(feature = "video")]
            Message::VideoEndOfStream => {
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Video { ref mut player } = tab.kind {
                            let _ = player.restart_stream();
                        }
                    }
                }
                iced::Task::none()
            },
            #[cfg(feature = "video")]
            Message::VideoNewFrame => iced::Task::none(),
            Message::AudioPlay => {
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Audio {
                            ref mut sink,
                            ref mut playing,
                            ref file_path,
                            ref stream,
                            ..
                        } = tab.kind
                        {
                            let mut guard = sink.lock().unwrap_or_else(|e| e.into_inner());
                            if guard.is_none() {
                                // rebuild the sink from file for play-after-stop
                                if let Ok(file) = std::fs::File::open(file_path) {
                                    let buf = std::io::BufReader::new(file);
                                    if let Ok(new_sink) = rodio::Sink::try_new(&stream.as_ref().1) {
                                        if let Ok(decoder) = rodio::Decoder::new(buf) {
                                            new_sink.append(decoder);
                                        } else {
                                            eprintln!(
                                                "Audio decode error: could not decode {file_path:?}"
                                            );
                                        }
                                        *guard = Some(new_sink);
                                    }
                                }
                            }
                            if let Some(s) = guard.as_ref() {
                                s.play();
                                *playing = true;
                            }
                        }
                    }
                }
                iced::Task::none()
            },
            Message::AudioPause => {
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Audio {
                            ref sink,
                            ref mut playing,
                            ..
                        } = tab.kind
                        {
                            if let Some(s) = sink.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                            {
                                s.pause();
                                *playing = false;
                            }
                        }
                    }
                }

                iced::Task::none()
            },
            Message::AudioStop => {
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Audio {
                            ref sink,
                            ref mut playing,
                            ref mut position_secs, // where you are in the audio
                            ..
                        } = tab.kind
                        {
                            if let Some(s) = sink.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
                            {
                                s.stop();
                                *playing = false;
                                *position_secs = 0.0;
                            }
                        }
                    }
                }

                iced::Task::none()
            },
            Message::AudioTick => {
                // playback position display
                if let Some(idx) = self.active_tab {
                    if let Some(tab) = self.tabs.get_mut(idx) {
                        if let TabKind::Audio {
                            ref sink,
                            ref mut playing,
                            ref mut position_secs,
                            ref duration_secs,
                            ..
                        } = tab.kind
                        {
                            let guard = sink.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(s) = guard.as_ref() {
                                if s.empty() {
                                    *playing = false;
                                    *position_secs = 0.0;
                                } else if *playing {
                                    *position_secs = (*position_secs + 0.1).min(*duration_secs);
                                }
                            }
                        }
                    }
                }

                iced::Task::none()
            },
            Message::AudioSeek(_) => iced::Task::none(), // rodio doesnt seek support natively
            Message::StartupPageDone => {
                self.editor_preferences.first_launch = false;
                self.startup_page_open = false;
                let name = self.startup_selected_theme.clone();
                let new_theme = crate::theme::builtin_theme(&name);
                crate::theme::set_theme(new_theme);
                self.apply_editor_theme_to_tabs();
                self.editor_preferences.theme_name = name;
                self.editor_preferences.vim_mode_enabled = self.startup_vim_mode;
                self.apply_vim_mode_to_tabs();
                let _ = self.save_preferences();
                let run_on_startup = self.startup_run_on_startup;
                // Off the UI thread: Windows shells out to reg.exe.
                std::thread::spawn(move || {
                    if let Err(e) = crate::autostart::set_enabled(run_on_startup) {
                        eprintln!("[autostart] failed to update launch at login: {e}");
                    }
                });
                self.start_release_notes(false)
            },
            Message::StartupThemeSelected(name) => {
                self.startup_selected_theme = name.clone();
                let new_theme = crate::theme::builtin_theme(&name);
                crate::theme::set_theme(new_theme);
                self.apply_editor_theme_to_tabs();
                iced::Task::none()
            },
            Message::StartupSetVimMode(enabled) => {
                self.startup_vim_mode = enabled;
                iced::Task::none()
            },
            Message::StartupToggleRunOnStartup => {
                self.startup_run_on_startup = !self.startup_run_on_startup;
                iced::Task::none()
            },
            Message::StartupReady => {
                self.startup_ready = true;
                self.queue_event("startup_done", crate::scripting::EventPayload::None);
                self.start_release_notes(false)
            },
            Message::ShowReleaseNotes => self.start_release_notes(true),
            Message::ReleaseNotesLoaded(result) => self.finish_release_notes(result),
            Message::CheckForUpdate => self.start_update_check(true),
            Message::UpdateChecked { manual, result } => {
                self.finish_update_check(manual, result);
                iced::Task::none()
            },
            Message::ToggleAutomaticUpdates(enabled) => {
                self.update_state.disabled = !enabled;
                self.update_banner = self.update_state.notification(
                    crate::features::updater::CURRENT_VERSION,
                    crate::features::updater::now(),
                );
                self.save_update_state();
                iced::Task::none()
            },
            Message::SkipUpdateVersion => {
                if let Some(info) = self.update_banner.take() {
                    self.update_state.skipped_version = Some(info.version);
                    self.save_update_state();
                }
                iced::Task::none()
            },
            Message::DismissUpdateBanner => {
                if let Some(info) = self.update_banner.take() {
                    self.update_state
                        .remind_tomorrow(info.version, crate::features::updater::now());
                    self.save_update_state();
                }
                iced::Task::none()
            },
            Message::ActiveFileChanged => {
                if self.editor_preferences.discord_rpc_enabled {
                    self.sync_discord_presence();
                }
                if self.file_tree.is_none() && self.git_status_directory().is_some() {
                    return self.update_message(Message::RefreshGitStatus);
                }
                iced::Task::none()
            },
        }
    }

    fn receive_diagnostics(
        &mut self,
        uri: &str,
        diagnostics: Vec<iced_code_editor::LspDiagnostic>,
    ) {
        use crate::features::lsp::InlineDiagnostic;
        use lsp_types::DiagnosticSeverity;

        let Some(path) = url::Url::parse(uri).ok().and_then(|url| url.to_file_path().ok()) else {
            return;
        };
        if !self.tabs.iter().any(|tab| tab.path == path) {
            return;
        }
        let items: Vec<_> = diagnostics
            .into_iter()
            .filter_map(|item| {
                let severity = match item.severity {
                    None | Some(1) => DiagnosticSeverity::ERROR,
                    Some(2) => DiagnosticSeverity::WARNING,
                    Some(3) => DiagnosticSeverity::INFORMATION,
                    Some(4) => DiagnosticSeverity::HINT,
                    _ => return None,
                };
                Some(InlineDiagnostic {
                    line: item.line.saturating_add(1),
                    severity,
                    message: item.message,
                })
            })
            .collect();
        if items.is_empty() {
            self.lsp_diagnostics.remove(&path);
        } else {
            self.lsp_diagnostics.insert(path, items);
        }
    }

    fn refresh_autocomplete_for_event(
        &mut self,
        event: &EditorMessage,
        content: &str,
        path: &std::path::Path,
    ) {
        if self.lsp_enabled {
            self.autocomplete.cancel();
            return;
        }

        let should_trigger = matches!(
            event,
            EditorMessage::CharacterInput(_)
                | EditorMessage::Backspace
                | EditorMessage::Delete
                | EditorMessage::Paste(_)
        );
        let should_cancel = matches!(
            event,
            EditorMessage::Home(_)
                | EditorMessage::End(_)
                | EditorMessage::CtrlHome
                | EditorMessage::CtrlEnd
                | EditorMessage::MouseClick(_)
                | EditorMessage::MouseDrag(_)
                | EditorMessage::DeleteSelection
        );

        if should_cancel {
            self.autocomplete.cancel();
            return;
        }

        if should_trigger {
            let cursor_idx = Self::position_to_index(content, self.cursor_line, self.cursor_col);
            let lang = path
                .extension()
                .and_then(|ext| ext.to_str())
                .and_then(Autocomplete::detect_language);
            self.autocomplete.trigger(content, cursor_idx, lang.as_deref());
            // Only keep suggestions when prefix is at least 2 characters
            if self.autocomplete.prefix.chars().count() <= 1 {
                self.autocomplete.cancel();
            }
        }
    }

    fn sync_cursor_from_editor_event(&mut self, event: &EditorMessage, _before: &str, after: &str) {
        let line_count = after.lines().count().max(1);
        self.cursor_line = self.cursor_line.clamp(1, line_count);
        let current_len = after
            .lines()
            .nth(self.cursor_line.saturating_sub(1))
            .map(|line| line.chars().count())
            .unwrap_or(0);
        let max_col = current_len + 1;
        self.cursor_col = self.cursor_col.clamp(1, max_col);

        match event {
            EditorMessage::CharacterInput(ch) => {
                if *ch == '\n' {
                    self.cursor_line = (self.cursor_line + 1).min(line_count);
                    self.cursor_col = 1;
                } else {
                    self.cursor_col += 1;
                }
            },
            EditorMessage::Backspace => {
                if self.cursor_col > 1 {
                    self.cursor_col -= 1;
                } else if self.cursor_line > 1 {
                    self.cursor_line -= 1;
                    let prev_len = after
                        .lines()
                        .nth(self.cursor_line.saturating_sub(1))
                        .map(|line| line.chars().count())
                        .unwrap_or(0);
                    self.cursor_col = prev_len + 1;
                }
            },
            EditorMessage::Enter => {
                self.cursor_line = (self.cursor_line + 1).min(line_count);
                self.cursor_col = 1;
            },
            EditorMessage::Tab => {
                // advance by the configured tab size
                // the library inserted the actual chars
                self.cursor_col += self.editor_preferences.tab_size.max(1);
            },
            EditorMessage::ArrowKey(direction, _) => match direction {
                iced_code_editor::ArrowDirection::Left => {
                    if self.cursor_col > 1 {
                        self.cursor_col -= 1;
                    }
                },
                iced_code_editor::ArrowDirection::Right => {
                    self.cursor_col += 1;
                },
                iced_code_editor::ArrowDirection::Up => {
                    if self.cursor_line > 1 {
                        self.cursor_line -= 1;
                    }
                },
                iced_code_editor::ArrowDirection::Down => {
                    self.cursor_line = (self.cursor_line + 1).min(line_count);
                },
            },
            EditorMessage::Home(_) => self.cursor_col = 1,
            EditorMessage::End(_) => {
                let len = after
                    .lines()
                    .nth(self.cursor_line.saturating_sub(1))
                    .map(|line| line.chars().count())
                    .unwrap_or(0);
                self.cursor_col = len + 1;
            },
            EditorMessage::CtrlHome => {
                self.cursor_line = 1;
                self.cursor_col = 1;
            },
            EditorMessage::CtrlEnd => {
                self.cursor_line = line_count;
                let len = after
                    .lines()
                    .nth(self.cursor_line.saturating_sub(1))
                    .map(|line| line.chars().count())
                    .unwrap_or(0);
                self.cursor_col = len + 1;
            },
            EditorMessage::MouseClick(_) | EditorMessage::MouseDrag(_) => {
                // Handled separately below via read_cursor_from_editor
            },
            _ => {},
        }

        let line_count = after.lines().count().max(1);
        self.cursor_line = self.cursor_line.clamp(1, line_count);
        let current_len = after
            .lines()
            .nth(self.cursor_line.saturating_sub(1))
            .map(|line| line.chars().count())
            .unwrap_or(0);
        self.cursor_col = self.cursor_col.clamp(1, current_len + 1);
    }

    fn position_to_index(text: &str, line: usize, col: usize) -> usize {
        let mut current_line = 1usize;
        let mut current_col = 1usize;
        let mut idx = 0usize;
        for ch in text.chars() {
            if current_line == line && current_col == col {
                break;
            }
            idx += ch.len_utf8();
            if ch == '\n' {
                current_line += 1;
                current_col = 1;
            } else {
                current_col += 1;
            }
        }
        idx
    }

    #[allow(dead_code)]
    fn leading_whitespace(line: &str) -> String {
        line.chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect()
    }

    #[allow(dead_code)]
    fn should_increase_indent(line: &str) -> bool {
        let trimmed = line.trim_end();
        trimmed.ends_with('{')
            || trimmed.ends_with('[')
            || trimmed.ends_with('(')
            || trimmed.ends_with(':')
            || trimmed.ends_with('\\')
    }

    #[allow(dead_code)]
    fn should_decrease_indent(line: &str) -> bool {
        let trimmed = line.trim();
        trimmed == "}"
            || trimmed == "]"
            || trimmed == ")"
            || trimmed == "else"
            || trimmed == "elif"
            || trimmed == "finally"
            || trimmed == "except"
    }
}

/// The Rich Presence details line and large image key for the active tab's
/// file name. A commit tab's synthetic `commit:<hash>` name shows as
/// "Viewing commit: <short hash>" with the git logo.
fn presence_details(file_name: Option<&str>) -> (String, &'static str) {
    match file_name {
        Some(name) => match name.strip_prefix("commit:") {
            Some(hash) => (
                format!(
                    "Viewing commit: {}",
                    hash.chars().take(7).collect::<String>()
                ),
                "git",
            ),
            None => (
                format!("Editing {name}"),
                crate::features::icons::file_icon_key(name),
            ),
        },
        None => ("Idle".to_string(), "pinel"),
    }
}

/// Returns the identifier-like word (alphanumeric or `_`) that ends right
/// before the 1-based character column `cursor_col` in `line`. Works on chars,
/// never byte offsets, so multibyte text is safe.
fn word_prefix_before(line: &str, cursor_col: usize) -> String {
    let before: Vec<char> = line.chars().take(cursor_col.saturating_sub(1)).collect();
    let start = before
        .iter()
        .rposition(|c| !c.is_alphanumeric() && *c != '_')
        .map_or(0, |i| i + 1);
    before[start..].iter().collect()
}

/// Positions of tabs whose autosave was requested at least `interval` before
/// `now`. Tabs with no pending request (`None`) are never due.
fn due_autosave_indices(
    requested: impl IntoIterator<Item = Option<Instant>>,
    now: Instant,
    interval: Duration,
) -> Vec<usize> {
    requested
        .into_iter()
        .enumerate()
        .filter_map(|(idx, requested_at)| {
            requested_at
                .filter(|t| now.saturating_duration_since(*t) >= interval)
                .map(|_| idx)
        })
        .collect()
}

/// Whether results from a search for `completed_query` still match the
/// query currently in the search box; stale results must be discarded.
fn search_results_are_current(current_query: &str, completed_query: &str) -> bool {
    current_query == completed_query
}

// Find the slot beneath the dragged tab's center in the original strip.
fn tab_drop_index(widths: impl Iterator<Item = f32> + Clone, source: usize, offset: f32) -> usize {
    let center = widths.clone().take(source).sum::<f32>()
        + widths.clone().nth(source).unwrap_or_default() / 2.0;
    let mut right = 0.0;
    let mut target = 0;
    for (index, width) in widths.enumerate() {
        target = index;
        right += width;
        if center + offset < right {
            break;
        }
    }
    target
}

/// The position of the first path in `paths` equal to `target`, if any.
fn tab_index_for_path<'a>(
    paths: impl IntoIterator<Item = &'a Path>,
    target: &Path,
) -> Option<usize> {
    paths.into_iter().position(|path| path == target)
}

fn rebase_path(path: &Path, old: &Path, new: &Path) -> Option<PathBuf> {
    let rest = path.strip_prefix(old).ok()?;
    if rest.as_os_str().is_empty() {
        Some(new.to_path_buf())
    } else {
        Some(new.join(rest))
    }
}

/// points every tab at or under `old` to its new location under `new`
fn retarget_renamed_tabs(tabs: &mut [Tab], old: &Path, new: &Path) {
    for tab in tabs {
        let Some(moved) = rebase_path(&tab.path, old, new) else {
            continue;
        };
        if tab.path == old {
            tab.name = moved.file_name().unwrap_or_default().to_string_lossy().to_string();
        }
        tab.path = moved;
        // the write in flight targets the old path and its result won't find
        // this tab any more, so clear the flag and save again at the new path
        if tab.autosave_in_flight {
            tab.autosave_in_flight = false;
            tab.autosave_requested_at = Some(Instant::now());
        }
    }
}

fn apply_save_as(tabs: &mut [Tab], id: TabId, path: &Path, saved_content: &str) {
    let Some(tab) = tabs.iter_mut().find(|tab| tab.id == id) else {
        return;
    };
    tab.path = path.to_path_buf();
    tab.name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
    tab.autosave_in_flight = false;
    tab.autosave_requested_at = None;
    tab.disk_mtime = None;
    tab.disk_conflict = disk_sync::DiskConflict::None;
    if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
        if code_editor.content() == saved_content {
            code_editor.mark_saved();
            code_editor.lsp_did_save();
            tab.plugin_edited = false;
        } else {
            tab.autosave_requested_at = Some(Instant::now());
        }
    }
}

/// Marks the first tab at `path` as saved after a manual save wrote
/// `saved_content` to disk.
///
/// Always clears the tab's in-flight autosave flag. The editor is only marked
/// saved when its current content still equals `saved_content`, so edits
/// typed while the write was in progress keep the tab modified. Returns
/// `true` if the tab was marked saved.
fn mark_tab_saved(tabs: &mut [Tab], path: &Path, saved_content: &str) -> bool {
    let Some(tab) = tabs.iter_mut().find(|tab| tab.path == path) else {
        return false;
    };
    tab.autosave_in_flight = false;
    let TabKind::Editor { code_editor, .. } = &mut tab.kind else {
        return false;
    };
    if code_editor.content() != saved_content {
        return false;
    }
    code_editor.mark_saved();
    code_editor.lsp_did_save();
    tab.autosave_requested_at = None;
    tab.plugin_edited = false;
    true
}

/// Turns an icon/asset key like "cpp-h" or "javascript" into a readable
/// tooltip like "Cpp H" / "Javascript" for the Discord large image hover text.
fn prettify_icon_key(key: &str) -> String {
    key.split(['-', '_'])
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a finished branch read still describes the open folder: it is the
/// latest read started (`generation` matches) and it read the folder that is
/// open now.
fn git_branch_result_is_current(
    generation: u64,
    root: &Path,
    current_generation: u64,
    open_root: Option<&Path>,
) -> bool {
    generation == current_generation && open_root == Some(root)
}

/// The active tab index after closing the tab at `closed`, given the number
/// of tabs `remaining` once it is removed.
fn active_tab_after_close(active: Option<usize>, closed: usize, remaining: usize) -> Option<usize> {
    if remaining == 0 {
        return None;
    }
    match active {
        None => None,
        Some(a) if a >= remaining => Some(remaining - 1),
        Some(a) if a > closed => Some(a - 1),
        Some(a) => Some(a),
    }
}

/// builds the search and fuzzy finder lists from a remote walk of `root`
fn index_from_walk(root: &Path, files: Vec<PathBuf>) -> crate::message::WorkspaceIndex {
    let mut search = Vec::with_capacity(files.len());
    let mut fuzzy = Vec::with_capacity(files.len());
    for path in files {
        let display = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().to_string();
        search.push((display.clone(), path.clone()));
        fuzzy.push(crate::features::fuzzy_finder::FileEntry {
            path,
            display_name: display,
        });
    }
    (search, fuzzy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_index_from_walk_shows_paths_relative_to_the_root() {
        let (search, fuzzy) = index_from_walk(
            Path::new("/srv/app"),
            vec![PathBuf::from("/srv/app/src/main.rs")],
        );

        assert_eq!(
            search,
            [(
                "src/main.rs".to_string(),
                PathBuf::from("/srv/app/src/main.rs")
            )]
        );
        assert_eq!(fuzzy[0].display_name, "src/main.rs");
    }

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

    /// Types `text` into the tab's editor so it becomes modified, and returns
    /// the editor's new content.
    fn modify_tab(tab: &mut Tab, text: &str) -> String {
        match &mut tab.kind {
            TabKind::Editor { code_editor, .. } => {
                let _ = code_editor.update(&EditorMessage::Paste(text.to_string()));
                code_editor.content()
            },
            _ => String::new(),
        }
    }

    fn tab_is_modified(tab: &Tab) -> bool {
        match &tab.kind {
            TabKind::Editor { code_editor, .. } => code_editor.is_modified(),
            _ => false,
        }
    }

    #[test]
    fn test_mark_tab_saved_only_marks_matching_path() {
        let mut tabs = vec![
            editor_tab("/tmp/a.txt", "aaa"),
            editor_tab("/tmp/b.txt", "bbb"),
        ];
        let a_content = modify_tab(&mut tabs[0], "x");
        let _ = modify_tab(&mut tabs[1], "y");
        assert!(tab_is_modified(&tabs[0]));
        assert!(tab_is_modified(&tabs[1]));

        assert!(mark_tab_saved(
            &mut tabs,
            Path::new("/tmp/a.txt"),
            &a_content
        ));

        assert!(!tab_is_modified(&tabs[0]));
        assert!(tab_is_modified(&tabs[1]));
    }

    #[test]
    fn test_mark_tab_saved_keeps_tab_modified_when_content_changed() {
        let mut tabs = vec![editor_tab("/tmp/a.txt", "aaa")];
        let saved_content = modify_tab(&mut tabs[0], "x");
        let _ = modify_tab(&mut tabs[0], "z");
        assert!(tab_is_modified(&tabs[0]));

        assert!(!mark_tab_saved(
            &mut tabs,
            Path::new("/tmp/a.txt"),
            &saved_content
        ));
        assert!(tab_is_modified(&tabs[0]));
    }

    #[test]
    fn test_retarget_renamed_tabs_moves_tabs_inside_folder() {
        let mut tabs = vec![
            editor_tab("/p/src/a.rs", "a"),
            editor_tab("/p/src2/b.rs", "b"),
        ];
        retarget_renamed_tabs(&mut tabs, Path::new("/p/src"), Path::new("/p/lib"));
        assert_eq!(tabs[0].path, PathBuf::from("/p/lib/a.rs"));
        assert_eq!(tabs[1].path, PathBuf::from("/p/src2/b.rs"));
    }

    #[test]
    fn test_retarget_renamed_tabs_renames_file_tab() {
        let mut tabs = vec![editor_tab("/p/old.rs", "a")];
        retarget_renamed_tabs(&mut tabs, Path::new("/p/old.rs"), Path::new("/p/new.rs"));
        assert_eq!(tabs[0].path, PathBuf::from("/p/new.rs"));
        assert_eq!(tabs[0].name, "new.rs");
    }

    #[test]
    fn test_retarget_renamed_tabs_requeues_in_flight_autosave() {
        let mut tabs = vec![editor_tab("/p/src/a.rs", "a")];
        tabs[0].autosave_in_flight = true;
        retarget_renamed_tabs(&mut tabs, Path::new("/p/src"), Path::new("/p/lib"));
        assert!(!tabs[0].autosave_in_flight);
        assert!(tabs[0].autosave_requested_at.is_some());
    }

    #[test]
    fn test_apply_save_as_targets_tab_by_id_not_active() {
        let mut tabs = vec![editor_tab("untitled", "a"), editor_tab("untitled", "b")];
        let content = modify_tab(&mut tabs[0], "x");
        let _ = modify_tab(&mut tabs[1], "y");
        let id = tabs[0].id;
        apply_save_as(&mut tabs, id, Path::new("/p/a.txt"), &content);
        assert_eq!(tabs[0].path, PathBuf::from("/p/a.txt"));
        assert!(!tab_is_modified(&tabs[0]));
        assert_eq!(tabs[1].path, PathBuf::from("untitled"));
        assert!(tab_is_modified(&tabs[1]));
    }

    #[test]
    fn test_apply_save_as_keeps_tab_modified_when_content_changed() {
        let mut tabs = vec![editor_tab("untitled", "a")];
        let content = modify_tab(&mut tabs[0], "x");
        let _ = modify_tab(&mut tabs[0], "z");
        let id = tabs[0].id;
        apply_save_as(&mut tabs, id, Path::new("/p/a.txt"), &content);
        assert!(tab_is_modified(&tabs[0]));
        assert!(tabs[0].autosave_requested_at.is_some());
    }

    #[test]
    fn test_mark_tab_saved_unknown_path_returns_false() {
        let mut tabs = vec![editor_tab("/tmp/a.txt", "aaa")];
        let _ = modify_tab(&mut tabs[0], "x");

        assert!(!mark_tab_saved(
            &mut tabs,
            Path::new("/tmp/missing.txt"),
            "xaaa"
        ));
        assert!(tab_is_modified(&tabs[0]));
    }

    #[test]
    fn test_is_media_path_text_and_unknown_files_are_not_media() {
        assert!(!App::is_media_path(Path::new("notes.txt")));
        assert!(!App::is_media_path(Path::new("report.pdf")));
        assert!(!App::is_media_path(Path::new("Makefile")));
    }

    #[test]
    fn test_is_media_path_images_and_audio_are_media() {
        assert!(App::is_media_path(Path::new("photo.png")));
        assert!(App::is_media_path(Path::new("song.mp3")));
    }

    #[test]
    fn test_is_media_path_video_depends_on_feature() {
        assert_eq!(
            App::is_media_path(Path::new("clip.mp4")),
            cfg!(feature = "video")
        );
    }

    #[test]
    fn test_due_autosave_indices_includes_inactive_due_tab() {
        let start = Instant::now();
        let now = start + Duration::from_millis(600);
        let due = due_autosave_indices([None, Some(start)], now, Duration::from_millis(500));
        assert_eq!(due, vec![1]);
    }

    #[test]
    fn test_due_autosave_indices_excludes_not_yet_due() {
        let start = Instant::now();
        let now = start + Duration::from_millis(100);
        let due = due_autosave_indices([Some(start)], now, Duration::from_millis(500));
        assert!(due.is_empty());
    }

    #[test]
    fn test_due_autosave_indices_multiple_tabs() {
        let start = Instant::now();
        let now = start + Duration::from_millis(600);
        let requested = [Some(start), None, Some(start + Duration::from_millis(400))];
        let due = due_autosave_indices(requested, now, Duration::from_millis(500));
        assert_eq!(due, vec![0]);
    }

    #[test]
    fn test_due_autosave_indices_exactly_at_interval() {
        let start = Instant::now();
        let interval = Duration::from_millis(500);
        let now = start + interval;
        let due = due_autosave_indices([Some(start)], now, interval);
        assert_eq!(due, vec![0]);
    }

    #[test]
    fn test_search_results_are_current_matching_query() {
        assert!(search_results_are_current("foo", "foo"));
    }

    #[test]
    fn test_search_results_are_current_older_query_is_stale() {
        assert!(!search_results_are_current("foo", "fo"));
    }

    #[test]
    fn test_search_results_are_current_cleared_query_is_stale() {
        assert!(!search_results_are_current("", "foo"));
    }

    #[test]
    fn test_tab_drop_index_with_mixed_widths() {
        let widths = [112.0, 220.0, 144.0];
        assert_eq!(tab_drop_index(widths.into_iter(), 0, 55.0), 0);
        assert_eq!(tab_drop_index(widths.into_iter(), 0, 57.0), 1);
        assert_eq!(tab_drop_index(widths.into_iter(), 0, 278.0), 2);
        assert_eq!(tab_drop_index(widths.into_iter(), 2, -400.0), 0);
        assert_eq!(tab_drop_index(widths.into_iter(), 2, 400.0), 2);
    }

    #[test]
    fn test_tab_index_for_path_finds_middle_tab() {
        let paths = [Path::new("/a.rs"), Path::new("/b.rs"), Path::new("/c.rs")];
        assert_eq!(tab_index_for_path(paths, Path::new("/b.rs")), Some(1));
    }

    #[test]
    fn test_tab_index_for_path_missing_returns_none() {
        let paths = [Path::new("/a.rs"), Path::new("/b.rs")];
        assert_eq!(tab_index_for_path(paths, Path::new("/z.rs")), None);
    }

    #[test]
    fn test_tab_index_for_path_empty_list_returns_none() {
        let paths: [&Path; 0] = [];
        assert_eq!(tab_index_for_path(paths, Path::new("/a.rs")), None);
    }

    #[test]
    fn test_tab_index_for_path_duplicate_returns_first() {
        let paths = [Path::new("/a.rs"), Path::new("/b.rs"), Path::new("/b.rs")];
        assert_eq!(tab_index_for_path(paths, Path::new("/b.rs")), Some(1));
    }

    #[test]
    fn test_word_prefix_before_ascii() {
        assert_eq!(word_prefix_before("let foo", 8), "foo");
    }

    #[test]
    fn test_word_prefix_before_non_ascii_issue_repro() {
        assert_eq!(word_prefix_before("let café", 9), "café");
    }

    #[test]
    fn test_word_prefix_before_mid_word_multibyte() {
        assert_eq!(word_prefix_before("let café", 7), "ca");
    }

    #[test]
    fn test_word_prefix_before_multibyte_before_word() {
        assert_eq!(word_prefix_before("é = foo", 8), "foo");
    }

    #[test]
    fn test_word_prefix_before_past_end() {
        assert_eq!(word_prefix_before("let café", 50), "café");
    }

    #[test]
    fn test_word_prefix_before_start_of_line() {
        assert_eq!(word_prefix_before("let café", 1), "");
        assert_eq!(word_prefix_before("let café", 0), "");
    }

    #[test]
    fn test_word_prefix_before_after_separator() {
        assert_eq!(word_prefix_before("foo.", 5), "");
    }

    #[test]
    fn test_word_prefix_before_char_count_for_backspace() {
        assert_eq!(word_prefix_before("let café", 9).chars().count(), 4);
    }

    #[test]
    fn test_presence_details_commit_tab_shows_short_hash() {
        let (details, icon) =
            presence_details(Some("commit:34c2516f4c117e9aa18733fff7198feae7945a2a"));
        assert_eq!(details, "Viewing commit: 34c2516");
        assert_eq!(icon, "git");
    }

    #[test]
    fn test_presence_details_short_commit_hash_is_kept_whole() {
        let (details, _) = presence_details(Some("commit:abc"));
        assert_eq!(details, "Viewing commit: abc");
    }

    #[test]
    fn test_presence_details_file_tab_is_unchanged() {
        let (details, icon) = presence_details(Some("update.rs"));
        assert_eq!(details, "Editing update.rs");
        assert_eq!(icon, crate::features::icons::file_icon_key("update.rs"));
    }

    #[test]
    fn test_presence_details_non_ascii_name_does_not_panic() {
        let (details, _) = presence_details(Some("commit:éééééééé"));
        assert_eq!(details, "Viewing commit: ééééééé");
    }

    #[test]
    fn test_presence_details_no_tab_is_idle() {
        assert_eq!(presence_details(None), ("Idle".to_string(), "pinel"));
    }

    #[test]
    fn test_active_tab_after_close_before_active() {
        assert_eq!(active_tab_after_close(Some(1), 0, 1), Some(0));
    }

    #[test]
    fn test_active_tab_after_close_after_active() {
        assert_eq!(active_tab_after_close(Some(0), 1, 1), Some(0));
    }

    #[test]
    fn test_active_tab_after_close_active_last() {
        assert_eq!(active_tab_after_close(Some(2), 2, 2), Some(1));
    }

    #[test]
    fn test_active_tab_after_close_active_middle() {
        assert_eq!(active_tab_after_close(Some(1), 1, 2), Some(1));
    }

    #[test]
    fn test_active_tab_after_close_only_tab() {
        assert_eq!(active_tab_after_close(Some(0), 0, 0), None);
    }

    #[test]
    fn test_active_tab_after_close_none_active() {
        assert_eq!(active_tab_after_close(None, 0, 2), None);
    }

    #[test]
    fn test_active_tab_after_close_two_deleted_before_active() {
        let active = active_tab_after_close(Some(2), 1, 2);
        let active = active_tab_after_close(active, 0, 1);
        assert_eq!(active, Some(0));
    }

    #[test]
    fn test_git_branch_result_is_current_same_read_and_folder(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let root = Path::new("/work/repo");
        assert!(git_branch_result_is_current(3, root, 3, Some(root)));
        Ok(())
    }

    #[test]
    fn test_git_branch_result_is_current_older_generation() -> Result<(), Box<dyn std::error::Error>>
    {
        let root = Path::new("/work/repo");
        assert!(!git_branch_result_is_current(2, root, 3, Some(root)));
        Ok(())
    }

    #[test]
    fn test_git_branch_result_is_current_other_folder() -> Result<(), Box<dyn std::error::Error>> {
        let open = Path::new("/work/other");
        assert!(!git_branch_result_is_current(
            3,
            Path::new("/work/repo"),
            3,
            Some(open)
        ));
        Ok(())
    }

    #[test]
    fn test_git_branch_result_is_current_no_folder_open() -> Result<(), Box<dyn std::error::Error>>
    {
        assert!(!git_branch_result_is_current(
            3,
            Path::new("/work/repo"),
            3,
            None
        ));
        Ok(())
    }
}
