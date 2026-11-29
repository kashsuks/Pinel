use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use mlua::{Lua, Result as LuaResult};

#[derive(Debug, Clone)]
pub enum EditorCommand {
    UseBuiltinTheme(String),
    SetThemeColor { name: String, value: String },
    SetSidebarVisible(bool),
    SetSidebarWidth(f32),
}

#[derive(Debug, Clone)]
pub struct StartupScriptLoad {
    pub path: PathBuf,
    pub source: Option<String>,
    pub commands: Vec<EditorCommand>,
    pub error: Option<String>,
}

pub fn startup_script_path() -> PathBuf {
    crate::config::theme_manager::get_config_dir().join("init.lua")
}

pub fn load_startup_script() -> StartupScriptLoad {
    load_script_from(startup_script_path())
}

/// Reads and runs the script at `path`. A missing file gives no commands and
/// no error.
fn load_script_from(path: PathBuf) -> StartupScriptLoad {
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        // No init.lua is the normal case, not an error.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: None,
            };
        },
        Err(err) => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: Some(err.to_string()),
            };
        },
    };

    match eval_script(&source) {
        Ok(commands) => StartupScriptLoad {
            path,
            source: Some(source),
            commands,
            error: None,
        },
        Err(err) => StartupScriptLoad {
            path,
            source: Some(source),
            commands: Vec::new(),
            error: Some(err),
        },
    }
}

pub fn eval_script(source: &str) -> Result<Vec<EditorCommand>, String> {
    let lua = Lua::new();
    let commands = Arc::new(Mutex::new(Vec::<EditorCommand>::new()));

    let pinel = lua.create_table().map_err(|e| e.to_string())?;
    let theme = lua.create_table().map_err(|e| e.to_string())?;
    let ui = lua.create_table().map_err(|e| e.to_string())?;

    {
        let commands = Arc::clone(&commands);
        let f = lua
            .create_function(move |_, name: String| -> LuaResult<()> {
                commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(EditorCommand::UseBuiltinTheme(name));
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        theme.set("use_builtin", f).map_err(|e| e.to_string())?;
    }

    {
        let commands = Arc::clone(&commands);
        let f = lua
            .create_function(move |_, (name, value): (String, String)| -> LuaResult<()> {
                commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(EditorCommand::SetThemeColor { name, value });
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        theme.set("set_color", f).map_err(|e| e.to_string())?;
    }

    {
        let commands = Arc::clone(&commands);
        let f = lua
            .create_function(move |_, visible: bool| -> LuaResult<()> {
                commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(EditorCommand::SetSidebarVisible(visible));
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        ui.set("show_sidebar", f).map_err(|e| e.to_string())?;
    }

    {
        let commands = Arc::clone(&commands);
        let f = lua
            .create_function(move |_, width: f32| -> LuaResult<()> {
                commands
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(EditorCommand::SetSidebarWidth(width));
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        ui.set("set_sidebar_width", f).map_err(|e| e.to_string())?;
    }

    pinel.set("theme", theme).map_err(|e| e.to_string())?;
    pinel.set("ui", ui).map_err(|e| e.to_string())?;
    lua.globals().set("pinel", pinel).map_err(|e| e.to_string())?;

    lua.load(source).exec().map_err(|e| e.to_string())?;

    let queued_commands = commands.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(queued_commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_load_script_from_missing_file_is_not_an_error() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let load = load_script_from(dir.path().join("init.lua"));
        assert!(load.error.is_none());
        assert!(load.source.is_none());
        assert!(load.commands.is_empty());
        Ok(())
    }

    #[test]
    fn test_load_script_from_syntax_error_is_reported() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("init.lua");
        fs::write(&path, "pinel.theme.use_builtin(")?;
        let load = load_script_from(path);
        assert!(load.error.is_some());
        assert!(load.commands.is_empty());
        Ok(())
    }

    #[test]
    fn test_eval_script_queues_commands_in_order() -> Result<(), String> {
        let commands = eval_script(
            r##"pinel.theme.use_builtin("Nord")
               pinel.theme.set_color("bg_primary", "#000000")"##,
        )?;
        assert_eq!(commands.len(), 2);
        assert!(matches!(&commands[0], EditorCommand::UseBuiltinTheme(n) if n == "Nord"));
        Ok(())
    }
}
