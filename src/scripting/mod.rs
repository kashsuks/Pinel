use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use mlua::{HookTriggers, Lua, LuaOptions, Result as LuaResult, StdLib, Value, VmState};

/// Instructions a restricted script may run before it's stopped, so a loop
/// in a config file can't freeze Pinel.
pub const RESTRICTED_INSTRUCTION_LIMIT: u64 = 50_000_000;

/// Memory a restricted script may allocate.
pub const RESTRICTED_MEMORY_LIMIT: usize = 32 * 1024 * 1024;

/// A readable message for a Lua error: Lua's own `file:line: message`
/// without mlua's "syntax error:" / "runtime error:" prefix or traceback.
pub fn lua_error_message(err: &mlua::Error) -> String {
    match err {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => lua_error_message(cause),
        other => other.to_string(),
    }
}

/// A Lua engine for scripts that only describe data, like theme files.
///
/// It has the base library plus `string`, `table`, `math` and `utf8`, but
/// no `os`, `io` or `package`, and no `dofile`, `loadfile`, `load` or
/// `require`, so a script can't touch files or run programs. Memory and
/// instruction count are capped.
pub fn restricted_lua() -> LuaResult<Lua> {
    let lua = Lua::new_with(
        StdLib::STRING | StdLib::TABLE | StdLib::MATH | StdLib::UTF8,
        LuaOptions::default(),
    )?;

    let globals = lua.globals();
    for name in ["dofile", "loadfile", "load", "require", "collectgarbage"] {
        globals.set(name, Value::Nil)?;
    }

    lua.set_memory_limit(RESTRICTED_MEMORY_LIMIT)?;

    const STEP: u32 = 10_000;
    let executed = Arc::new(AtomicU64::new(0));
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(STEP),
        move |_, _| {
            let total = executed.fetch_add(u64::from(STEP), Ordering::Relaxed) + u64::from(STEP);
            if total > RESTRICTED_INSTRUCTION_LIMIT {
                Err(mlua::Error::runtime("script ran too long and was stopped"))
            } else {
                Ok(VmState::Continue)
            }
        },
    );

    Ok(lua)
}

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
                error: Some(format!("init.lua: {err}")),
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

    lua.load(source)
        .set_name("=init.lua")
        .exec()
        .map_err(|e| lua_error_message(&e))?;

    let queued_commands = commands.lock().unwrap_or_else(|e| e.into_inner()).clone();
    Ok(queued_commands)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_lua_error_message_strips_prefix() -> LuaResult<()> {
        let lua = Lua::new();
        let err = lua.load("x = ").set_name("=init.lua").exec().err();
        let message = err.as_ref().map(lua_error_message).unwrap_or_default();
        assert!(message.starts_with("init.lua:1:"), "{message}");

        let err = lua.load("error('boom')").set_name("=init.lua").exec().err();
        let message = err.as_ref().map(lua_error_message).unwrap_or_default();
        assert!(message.starts_with("init.lua:1: boom"), "{message}");
        Ok(())
    }

    #[test]
    fn test_restricted_lua_has_no_os_io_or_file_loading() -> LuaResult<()> {
        let lua = restricted_lua()?;
        for name in [
            "os", "io", "package", "require", "dofile", "loadfile", "load", "debug",
        ] {
            let value: Value = lua.globals().get(name)?;
            assert!(value.is_nil(), "{name} should not be available");
        }
        Ok(())
    }

    #[test]
    fn test_restricted_lua_keeps_string_table_math() -> LuaResult<()> {
        let lua = restricted_lua()?;
        let out: String = lua
            .load(r#"return string.format("%d-%s", math.floor(2.5), table.concat({"a", "b"}))"#)
            .eval()?;
        assert_eq!(out, "2-ab");
        Ok(())
    }

    #[test]
    fn test_restricted_lua_stops_infinite_loops() -> LuaResult<()> {
        let lua = restricted_lua()?;
        let err = lua.load("while true do end").exec().err();
        let message = err.map(|e| e.to_string()).unwrap_or_default();
        assert!(message.contains("ran too long"), "{message}");
        Ok(())
    }

    #[test]
    fn test_restricted_lua_caps_memory() -> LuaResult<()> {
        let lua = restricted_lua()?;
        let result = lua
            .load("local t = {} for i = 1, 1e9 do t[i] = string.rep('x', 1024) .. i end")
            .exec();
        assert!(result.is_err());
        Ok(())
    }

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
