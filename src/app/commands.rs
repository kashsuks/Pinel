//! This module is used for defining some basic commands
//! Such as opening files, sidebar, terminal access
//! TODO: More commands for commands access and other
//!
//! Example file usage:
//!
//! This code is used in `terminal.rs` under the root
//!
//! ```rust
//! "Toggle Terminal" => {
//!     return self.toggle_terminal_panel();
//! }
//! ```
//!
//! A simple implementation is being used to invoke
//! a command action

use super::*;
use iced_code_editor::Message as EditorMessage;

impl App {
    pub(super) fn execute_palette_command(&mut self, command: &str) -> iced::Task<Message> {
        match command {
            "Toggle Sidebar" => {
                self.sidebar_visible = !self.sidebar_visible;
            },
            "Open File" => {
                return iced::Task::perform(async {}, |_| Message::OpenFileOrFolder);
            },
            "Open Folder" => {
                return iced::Task::perform(async {}, |_| Message::OpenFolderDialog);
            },
            "Toggle Terminal" => {
                return self.toggle_terminal_panel();
            },
            "Find and Replace" => {
                self.find_replace.toggle();
                if self.find_replace.open {
                    self.vim_refresh_cursor_style();
                    return iced::widget::operation::focus(self.find_input_id.clone());
                }
            },
            "Toggle Comment" => {
                return iced::Task::perform(async {}, |_| {
                    Message::CodeEditorEvent(EditorMessage::ToggleComment)
                });
            },
            "New File" => {
                let editor = self.configured_code_editor("", "txt");
                self.tabs.push(Tab {
                    id: TabId::next(),
                    path: PathBuf::from("untitled"),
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
                self.vim_refresh_cursor_style();
            },
            "Save File" => {
                return iced::Task::perform(async {}, |_| Message::SaveFile);
            },
            "Close Tab" => {
                return iced::Task::perform(async {}, |_| Message::CloseActiveTab);
            },
            "Settings" => {
                self.settings_open = !self.settings_open;
            },
            "Theme" => {
                self.settings_open = true;
                self.settings_section = "theme".to_string();
                self.theme_dropdown_open = false;
            },
            "Save As" => {
                return iced::Task::perform(async {}, |_| Message::SaveAs);
            },
            "Toggle Fullscreen" => {
                return iced::Task::perform(async {}, |_| {
                    Message::ToggleFullscreen(window::Mode::Fullscreen)
                });
            },
            "Render Markdown" => {
                return iced::Task::perform(async {}, |_| Message::PreviewMarkdown);
            },
            "Reload Config" => {
                return self.reload_config();
            },
            "Generate Config Types" => {
                let dir = crate::config::theme_manager::get_config_dir();
                self.notification = Some(match crate::scripting::stubs::write_stubs(&dir) {
                    Ok(path) => Notification::success(format!("Wrote {}", path.display())),
                    Err(err) => Notification::error(format!("Couldn't write config types: {err}")),
                });
            },
            "Developer: Inspect token under cursor" => {
                self.notification = Some(match self.active_tab.and_then(|i| self.tabs.get(i)) {
                    Some(Tab {
                        path,
                        kind: TabKind::Editor { code_editor, .. },
                        ..
                    }) => {
                        let (line, column) = code_editor.cursor_position();
                        let inspection = crate::features::token_inspector::inspect(
                            &code_editor.content(),
                            path.extension().and_then(|ext| ext.to_str()).unwrap_or("txt"),
                            line,
                            column,
                            &theme().syntax,
                        );
                        Notification::info(inspection.describe())
                    },
                    _ => Notification::error("Open a file to inspect its syntax token"),
                });
            },
            "Manage Plugins" => {
                self.settings_open = true;
                self.settings_section = "plugins".to_string();
                self.theme_dropdown_open = false;
                self.refresh_plugin_listing();
            },
            "Go to Definition" => {
                return iced::Task::perform(async {}, |_| Message::GoToDefinition);
            },
            "Connect to Remote Host..." => {
                return self.open_remote_host_picker();
            },
            "Disconnect from Remote Host" => {
                return self.disconnect_remote();
            },
            "Open Folder on Remote Host..." => {
                return self.open_remote_folder_picker();
            },
            "Reconnect to Remote Host" => {
                return self.reconnect_remote();
            },
            // Anything else may be a command registered by init.lua.
            other => {
                let task = self.run_user_command(other);
                self.vim_refresh_cursor_style();
                return task;
            },
        }
        self.vim_refresh_cursor_style();
        iced::Task::none()
    }
}
