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

/// Something `init.lua` asked the editor to do. Lua calls queue these and
/// the app applies them afterwards, so Lua never touches the UI directly.
#[derive(Debug, Clone)]
pub enum EditorCommand {
    UseBuiltinTheme(String),
    SetThemeColor { name: String, value: String },
    SetSidebarVisible(bool),
    SetSidebarWidth(f32),
}

/// The result of loading `init.lua` at startup or on reload.
#[derive(Debug)]
pub struct StartupScriptLoad {
    pub path: PathBuf,
    pub source: Option<String>,
    /// Commands queued while the script ran, including those queued before
    /// an error stopped it.
    pub commands: Vec<EditorCommand>,
    pub error: Option<String>,
    /// The runtime the script ran in, kept for the session.
    pub runtime: Option<ScriptRuntime>,
}

/// Commands queued by Lua, waiting for the app to apply them.
type CommandQueue = Arc<Mutex<Vec<EditorCommand>>>;

/// The Lua runtime for the user's `init.lua`, kept for the whole session.
///
/// The `pinel.*` API queues [`EditorCommand`]s, which the app takes with
/// [`ScriptRuntime::take_commands`] and applies. Keeping the runtime alive
/// means Lua state (and, later, callbacks) survive after the script ends.
///
/// This runs the user's own config, so it has Lua's full standard library,
/// like Neovim's `init.lua`. Scripts that aren't the user's own use
/// [`restricted_lua`] instead.
pub struct ScriptRuntime {
    lua: Lua,
    queue: CommandQueue,
}

impl std::fmt::Debug for ScriptRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptRuntime").finish_non_exhaustive()
    }
}

impl ScriptRuntime {
    /// A fresh runtime with the `pinel` API installed.
    pub fn new() -> Result<Self, String> {
        let lua = Lua::new();
        let queue: CommandQueue = Arc::new(Mutex::new(Vec::new()));
        install_api(&lua, &queue).map_err(|e| lua_error_message(&e))?;
        Ok(Self { lua, queue })
    }

    /// Runs `source`, naming it `chunk_name` in error messages.
    pub fn run(&self, source: &str, chunk_name: &str) -> Result<(), String> {
        self.lua
            .load(source)
            .set_name(format!("={chunk_name}"))
            .exec()
            .map_err(|e| lua_error_message(&e))
    }

    /// Takes the commands queued since the last call.
    pub fn take_commands(&self) -> Vec<EditorCommand> {
        std::mem::take(&mut *self.queue.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Registers `pinel.<table>.<name>` as a Lua function that queues the
/// command `make` builds from its arguments.
fn queue_fn<A>(
    lua: &Lua,
    table: &mlua::Table,
    name: &str,
    queue: &CommandQueue,
    make: impl Fn(A) -> EditorCommand + 'static,
) -> LuaResult<()>
where
    A: mlua::FromLuaMulti,
{
    let queue = Arc::clone(queue);
    let f = lua.create_function(move |_, args: A| {
        queue.lock().unwrap_or_else(|e| e.into_inner()).push(make(args));
        Ok(())
    })?;
    table.set(name, f)
}

/// Installs the global `pinel` table.
fn install_api(lua: &Lua, queue: &CommandQueue) -> LuaResult<()> {
    let pinel = lua.create_table()?;
    let theme = lua.create_table()?;
    let ui = lua.create_table()?;

    queue_fn(
        lua,
        &theme,
        "use_builtin",
        queue,
        EditorCommand::UseBuiltinTheme,
    )?;
    queue_fn(
        lua,
        &theme,
        "set_color",
        queue,
        |(name, value): (String, String)| EditorCommand::SetThemeColor { name, value },
    )?;
    queue_fn(
        lua,
        &ui,
        "show_sidebar",
        queue,
        EditorCommand::SetSidebarVisible,
    )?;
    queue_fn(
        lua,
        &ui,
        "set_sidebar_width",
        queue,
        EditorCommand::SetSidebarWidth,
    )?;

    pinel.set("theme", theme)?;
    pinel.set("ui", ui)?;
    lua.globals().set("pinel", pinel)
}

/// Path of the user's `init.lua`.
pub fn startup_script_path() -> PathBuf {
    crate::config::theme_manager::get_config_dir().join("init.lua")
}

/// Loads `init.lua` into a new runtime.
pub fn load_startup_script() -> StartupScriptLoad {
    load_script_from(startup_script_path())
}

/// Reads the script at `path` and runs it in a new runtime. A missing file
/// gives a runtime with no commands and no error, so later API calls (and a
/// reload after the file is created) still have somewhere to run.
fn load_script_from(path: PathBuf) -> StartupScriptLoad {
    let runtime = match ScriptRuntime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: Some(format!("init.lua: couldn't start Lua: {err}")),
                runtime: None,
            };
        },
    };

    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        // No init.lua is the normal case, not an error.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: None,
                runtime: Some(runtime),
            };
        },
        Err(err) => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: Some(format!("init.lua: {err}")),
                runtime: Some(runtime),
            };
        },
    };

    let error = runtime.run(&source, "init.lua").err();
    StartupScriptLoad {
        path,
        commands: runtime.take_commands(),
        source: Some(source),
        error,
        runtime: Some(runtime),
    }
}

/// Runs `source` as `init.lua` in a throwaway runtime and returns the
/// commands it queued.
#[cfg(test)]
pub fn eval_script(source: &str) -> Result<Vec<EditorCommand>, String> {
    let runtime = ScriptRuntime::new()?;
    runtime.run(source, "init.lua")?;
    Ok(runtime.take_commands())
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
        assert!(load.runtime.is_some());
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
    fn test_script_runtime_keeps_state_between_runs() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run("counter = 1", "init.lua")?;
        runtime.run(
            "counter = counter + 1; pinel.ui.set_sidebar_width(counter * 100)",
            "x",
        )?;
        let commands = runtime.take_commands();
        assert!(matches!(commands.as_slice(), [EditorCommand::SetSidebarWidth(w)] if *w == 200.0));
        Ok(())
    }

    #[test]
    fn test_script_runtime_take_commands_drains_queue() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run("pinel.ui.show_sidebar(false)", "init.lua")?;
        assert_eq!(runtime.take_commands().len(), 1);
        assert!(runtime.take_commands().is_empty());
        Ok(())
    }

    #[test]
    fn test_load_script_from_keeps_commands_queued_before_an_error(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("init.lua");
        fs::write(&path, "pinel.ui.show_sidebar(false)\nerror('boom')\n")?;
        let load = load_script_from(path);
        assert_eq!(load.commands.len(), 1);
        let error = load.error.unwrap_or_default();
        assert!(error.starts_with("init.lua:2: boom"), "{error}");
        assert!(load.runtime.is_some());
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
