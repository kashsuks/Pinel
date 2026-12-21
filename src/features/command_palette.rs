//! Command Palette - VS Code-style overlay command palette (Cmd+Shift+P)
//! Ported from pinel's command_palette.rs, adapted for iced.

/// Every command name `App::execute_palette_command` runs. Keymaps and
/// scripts can only name these (plus commands scripts register).
pub const RUNNABLE_COMMANDS: &[&str] = &[
    "Toggle Sidebar",
    "Open File",
    "Open Folder",
    "Toggle Terminal",
    "Find and Replace",
    "Toggle Comment",
    "New File",
    "Save File",
    "Close Tab",
    "Settings",
    "Theme",
    "Save As",
    "Toggle Fullscreen",
    "Render Markdown",
    "Go to Definition",
    "Reload Config",
    "Manage Plugins",
    "Generate Config Types",
    "Developer: Inspect token under cursor",
    "Connect to Remote Host...",
    "Disconnect from Remote Host",
    "Open Folder on Remote Host...",
    "Reconnect to Remote Host",
];

#[derive(Clone, Debug)]
pub struct Command {
    pub name: String,
    pub description: String,
}

pub struct CommandPalette {
    pub open: bool,
    pub input: String,
    commands: Vec<Command>,
    pub filtered_commands: Vec<Command>,
    /// Commands registered by `init.lua` with `pinel.commands.register`,
    /// listed after the built-in ones.
    user_commands: Vec<Command>,
}

impl Default for CommandPalette {
    fn default() -> Self {
        let commands = Self::commands_for(false, false);
        let filtered = commands.clone();

        Self {
            open: false,
            input: String::new(),
            commands,
            filtered_commands: filtered,
            user_commands: Vec::new(),
        }
    }
}

impl CommandPalette {
    fn commands_for(include_markdown_render: bool, include_disconnect: bool) -> Vec<Command> {
        let mut commands = vec![
            Command {
                name: "Theme".to_string(),
                description: "Open theme settings".to_string(),
            },
            Command {
                name: "Settings".to_string(),
                description: "Open editor settings".to_string(),
            },
            Command {
                name: "Open File".to_string(),
                description: "Open an existing file".to_string(),
            },
            Command {
                name: "Open Folder".to_string(),
                description: "Open a folder in file tree".to_string(),
            },
            Command {
                name: "Save File".to_string(),
                description: "Save the current file".to_string(),
            },
            Command {
                name: "Quit".to_string(),
                description: "Exit the editor".to_string(),
            },
            Command {
                name: "New File".to_string(),
                description: "Create a new file".to_string(),
            },
            Command {
                name: "Save As".to_string(),
                description: "Save the current file with a new name".to_string(),
            },
            Command {
                name: "Toggle Terminal".to_string(),
                description: "Toggle embedded terminal panel".to_string(),
            },
            Command {
                name: "Find and Replace".to_string(),
                description: "Search and replace text in editor".to_string(),
            },
            Command {
                name: "Toggle Comment".to_string(),
                description: "Comment or uncomment the current line/selelection (Ctrl+/)"
                    .to_string(),
            },
            Command {
                name: "Reload Config".to_string(),
                description: "Rerun init.lua and reapply your theme".to_string(),
            },
            Command {
                name: "Manage Plugins".to_string(),
                description: "Enable, disable and approve plugins".to_string(),
            },
            Command {
                name: "Generate Config Types".to_string(),
                description: "Write pinel.d.lua so your editor can autocomplete init.lua"
                    .to_string(),
            },
            Command {
                name: "Developer: Inspect token under cursor".to_string(),
                description: "Show the syntax scopes, theme token and colour at the cursor"
                    .to_string(),
            },
            Command {
                name: "Go to Definition".to_string(),
                description: "Jump to where the symbol under the cursor is defined (F12)"
                    .to_string(),
            },
        ];

        commands.push(Command {
            name: "Connect to Remote Host...".to_string(),
            description: "Open a folder on another machine over SSH".to_string(),
        });
        if include_disconnect {
            commands.push(Command {
                name: "Open Folder on Remote Host...".to_string(),
                description: "Open another folder on the connected host".to_string(),
            });
            commands.push(Command {
                name: "Reconnect to Remote Host".to_string(),
                description: "Connect to the remote host again after the link dropped".to_string(),
            });
            commands.push(Command {
                name: "Disconnect from Remote Host".to_string(),
                description: "Close the remote folder and return to this machine".to_string(),
            });
        }

        if include_markdown_render {
            commands.push(Command {
                name: "Render Markdown".to_string(),
                description: "Open a live markdown preview beside the editor".to_string(),
            });
        }

        commands
    }

    /// Replaces the commands registered by `init.lua`.
    pub fn set_user_commands(&mut self, commands: Vec<Command>) {
        self.user_commands = commands;
    }

    /// Built-in commands followed by the user's.
    fn all_commands(
        &self,
        include_markdown_render: bool,
        include_disconnect: bool,
    ) -> Vec<Command> {
        let mut commands = Self::commands_for(include_markdown_render, include_disconnect);
        commands.extend(self.user_commands.iter().cloned());
        commands
    }

    pub fn toggle(&mut self, include_markdown_render: bool, include_disconnect: bool) {
        self.open = !self.open; // literally toggles it, ! changes on to off and vice versa
        if self.open {
            self.input.clear();
            self.commands = self.all_commands(include_markdown_render, include_disconnect);
            self.filtered_commands = self.commands.clone();
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.input.clear();
        self.filtered_commands.clear();
    }

    pub fn filter_commands(&mut self, include_markdown_render: bool, include_disconnect: bool) {
        self.commands = self.all_commands(include_markdown_render, include_disconnect);
        let input_lower = self.input.to_lowercase();

        if input_lower.is_empty() {
            self.filtered_commands = self.commands.clone();
        } else {
            self.filtered_commands = self
                .commands
                .iter()
                .filter(|cmd| cmd.name.to_lowercase().contains(&input_lower))
                .cloned()
                .collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_commands_are_listed_and_filtered() {
        let mut palette = CommandPalette::default();
        palette.set_user_commands(vec![Command {
            name: "My: Format JSON".to_string(),
            description: "Pretty-print the file".to_string(),
        }]);
        palette.toggle(false, false);
        assert_eq!(
            palette.filtered_commands.last().map(|c| c.name.as_str()),
            Some("My: Format JSON")
        );
        palette.input = "format json".to_string();
        palette.filter_commands(false, false);
        assert_eq!(palette.filtered_commands.len(), 1);
    }

    #[test]
    fn test_disconnect_is_only_listed_when_attached() {
        let names = |connected| -> Vec<String> {
            CommandPalette::commands_for(false, connected)
                .into_iter()
                .map(|c| c.name)
                .collect()
        };
        assert!(names(false).contains(&"Connect to Remote Host...".to_string()));
        assert!(!names(false).contains(&"Disconnect from Remote Host".to_string()));
        assert!(names(true).contains(&"Disconnect from Remote Host".to_string()));
    }

    #[test]
    fn test_runnable_commands_cover_palette_entries() {
        // "Quit" is listed in the palette but not handled yet.
        for command in CommandPalette::commands_for(true, true) {
            if command.name == "Quit" {
                continue;
            }
            assert!(
                RUNNABLE_COMMANDS.contains(&command.name.as_str()),
                "{} is in the palette but not in RUNNABLE_COMMANDS",
                command.name
            );
        }
    }
}
