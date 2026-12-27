use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};

use mlua::{HookTriggers, Lua, LuaOptions, Result as LuaResult, StdLib, Value, VmState};

use crate::config::preferences::OptionValue;

pub mod keymap;
pub mod stubs;

#[cfg(test)]
mod documentation_tests;

use keymap::{KeyChord, UserKeymap};

/// Instructions a restricted script may run before it's stopped, so a loop
/// in a config file can't freeze Pinel.
pub const RESTRICTED_INSTRUCTION_LIMIT: u64 = 50_000_000;

/// Memory a restricted script may allocate.
pub const RESTRICTED_MEMORY_LIMIT: usize = 32 * 1024 * 1024;

/// A readable message for a Lua error: Lua's own `file:line: message`
/// without mlua's "syntax error:" / "runtime error:" prefix or traceback.
pub fn lua_error_message(err: &mlua::Error) -> String {
    let message = match err {
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::RuntimeError(message) => message.clone(),
        mlua::Error::CallbackError { cause, .. } => return lua_error_message(cause),
        other => other.to_string(),
    };
    // Errors from Lua functions called from Rust carry a traceback; the first
    // line already says where it went wrong.
    match message.split_once("\nstack traceback:") {
        Some((first, _)) => first.to_string(),
        None => message,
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
    lua.set_app_data(InstructionBudget(Arc::clone(&executed)));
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

/// Instructions run so far in a [`restricted_lua`] engine.
struct InstructionBudget(Arc<AtomicU64>);

/// Gives a [`restricted_lua`] engine its full instruction budget again, so
/// the cap applies to each call rather than the engine's whole life. Does
/// nothing for other engines.
pub fn reset_instruction_budget(lua: &Lua) {
    if let Some(budget) = lua.app_data_ref::<InstructionBudget>() {
        budget.0.store(0, Ordering::Relaxed);
    }
}

/// Something a plugin may be allowed to do beyond the `pinel` API. Plugins
/// list what they need in `plugin.toml`, and the user approves it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Permission {
    /// Read and write files: `pinel.fs`.
    Fs,
    /// Run programs: `pinel.shell`.
    Shell,
    /// Reserved for a future network API; grants nothing yet.
    Network,
}

impl Permission {
    /// Every permission.
    pub const ALL: [Permission; 3] = [Permission::Fs, Permission::Shell, Permission::Network];

    /// Parses a manifest name: `fs`, `shell` or `network`.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    /// Name used in `plugin.toml`.
    pub fn name(&self) -> &'static str {
        match self {
            Permission::Fs => "fs",
            Permission::Shell => "shell",
            Permission::Network => "network",
        }
    }

    /// What granting it allows, for the approval prompt.
    pub fn describe(&self) -> &'static str {
        match self {
            Permission::Fs => "read and write any file you can",
            Permission::Shell => "run programs on your computer",
            Permission::Network => "use the network (not available yet)",
        }
    }
}

/// How long `pinel.shell.run` waits for a program before stopping it.
const SHELL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Installs `pinel.fs` (with [`Permission::Fs`]) and `pinel.shell` (with
/// [`Permission::Shell`]). Without them those tables don't exist at all.
fn install_permissions(lua: &Lua, permissions: &[Permission]) -> LuaResult<()> {
    let pinel: mlua::Table = lua.globals().get("pinel")?;

    if permissions.contains(&Permission::Fs) {
        let fs_table = lua.create_table()?;
        fs_table.set(
            "read",
            lua.create_function(|lua, path: String| {
                fs::read_to_string(&path)
                    .map_err(|e| located_error(lua, format!("fs.read {path}: {e}")))
            })?,
        )?;
        fs_table.set(
            "write",
            lua.create_function(|lua, (path, text): (String, String)| {
                fs::write(&path, text)
                    .map_err(|e| located_error(lua, format!("fs.write {path}: {e}")))
            })?,
        )?;
        fs_table.set(
            "exists",
            lua.create_function(|_, path: String| Ok(std::path::Path::new(&path).exists()))?,
        )?;
        fs_table.set(
            "list",
            lua.create_function(|lua, path: String| {
                let entries = fs::read_dir(&path)
                    .map_err(|e| located_error(lua, format!("fs.list {path}: {e}")))?;
                let mut names: Vec<String> = entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect();
                names.sort();
                Ok(names)
            })?,
        )?;
        pinel.set("fs", fs_table)?;
    }

    if permissions.contains(&Permission::Shell) {
        let shell = lua.create_table()?;
        shell.set(
            "run",
            lua.create_function(|lua, (program, args): (String, Option<Vec<String>>)| {
                let output =
                    run_with_timeout(&program, &args.unwrap_or_default(), SHELL_TIMEOUT)
                        .map_err(|e| located_error(lua, format!("shell.run {program}: {e}")))?;
                let result = lua.create_table()?;
                result.set("status", output.status.code())?;
                result.set(
                    "stdout",
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                )?;
                result.set(
                    "stderr",
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                )?;
                Ok(result)
            })?,
        )?;
        pinel.set("shell", shell)?;
    }

    Ok(())
}

/// Runs `program` with `args` (no shell, so nothing in them is
/// interpreted), stopping it after `timeout`.
fn run_with_timeout(
    program: &str,
    args: &[String],
    timeout: std::time::Duration,
) -> std::io::Result<std::process::Output> {
    use std::process::{Command, Stdio};
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let started = std::time::Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return child.wait_with_output();
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("stopped after {}s", timeout.as_secs()),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Something `init.lua` asked the editor to do. Lua calls queue these and
/// the app applies them afterwards, so Lua never touches the UI directly.
#[derive(Debug, Clone)]
pub enum EditorCommand {
    UseBuiltinTheme(String),
    SetThemeColor {
        name: String,
        value: String,
    },
    SetSidebarVisible(bool),
    SetSidebarWidth(f32),
    /// `pinel.opt.<name> = value`, already checked against the option's spec.
    SetOption {
        name: String,
        value: crate::config::preferences::OptionValue,
    },
    /// `pinel.commands.run(name)`: a built-in or registered command.
    RunCommand(String),
    /// Insert text in the active editor, replacing its selection, after
    /// moving the cursor to `at` (1-based line, column) if given.
    InsertText {
        text: String,
        at: Option<(usize, usize)>,
    },
    /// Replace the whole text of the active editor.
    ReplaceAllText(String),
    /// Move the cursor in the active editor (1-based line, column).
    GotoPosition {
        line: usize,
        column: usize,
    },
    /// open a file in a tab. with `workspace_only`, the app refuses paths
    /// outside the open folder (plugins without [`Permission::Fs`]).
    OpenPath {
        path: PathBuf,
        workspace_only: bool,
    },
    /// `pinel.ui.notify`: show a toast.
    Notify {
        message: String,
        level: NotifyLevel,
    },
}

/// How a `pinel.ui.notify` toast looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyLevel {
    /// Neutral information.
    Info,
    /// Something worked.
    Success,
    /// Something went wrong.
    Error,
}

/// Which end of the status bar an item sits at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusAlign {
    Left,
    Right,
}

/// A status bar item a script added, as the status bar draws it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusItemView {
    /// Identifies the item when it's clicked.
    pub id: u64,
    pub text: String,
    pub align: StatusAlign,
    /// Whether clicking runs something.
    pub clickable: bool,
}

/// A status bar item and what clicking it does.
struct StatusItem {
    id: u64,
    text: String,
    align: StatusAlign,
    on_click: Option<BindingAction>,
}

#[derive(Default)]
struct StatusState {
    next_id: u64,
    items: Vec<StatusItem>,
}

type SharedStatus = Arc<Mutex<StatusState>>;

/// The active editor as `pinel.buffer.current()` sees it. Lines and
/// columns are 1-based, like in the status bar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BufferSnapshot {
    /// File path, or `None` for an unsaved new file.
    pub path: Option<PathBuf>,
    /// Name shown on the tab.
    pub name: String,
    /// File extension, e.g. `rs`, or empty.
    pub language: String,
    /// Whole text.
    pub text: String,
    /// Cursor line.
    pub line: usize,
    /// Cursor column.
    pub column: usize,
    /// Selected text, or empty.
    pub selection: String,
}

type SharedBuffer = Arc<Mutex<Option<BufferSnapshot>>>;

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

/// Current option values, as `pinel.opt` reads them.
type OptionSnapshot = Arc<Mutex<Vec<(&'static str, OptionValue)>>>;

/// What a `pinel.keymap` binding does.
enum BindingAction {
    /// Run a command by name, like the command palette.
    Command(String),
    /// Call a Lua function kept in the registry.
    Lua(mlua::RegistryKey),
}

/// Keymap state built up by `pinel.keymap` calls.
#[derive(Default)]
struct KeymapState {
    bindings: Vec<(KeyChord, BindingAction)>,
    disabled: Vec<KeyChord>,
}

type SharedKeymap = Arc<Mutex<KeymapState>>;

/// A command registered with `pinel.commands.register`.
struct UserCommand {
    name: String,
    description: String,
    function: mlua::RegistryKey,
}

type SharedCommands = Arc<Mutex<Vec<UserCommand>>>;

/// Event handlers registered with `pinel.on`, in registration order.
type SharedHandlers = Arc<Mutex<Vec<(String, mlua::RegistryKey)>>>;

/// Events `pinel.on` accepts.
pub const EVENTS: &[&str] = &[
    "buffer_open",
    "buffer_save",
    "buffer_close",
    "tab_changed",
    "theme_changed",
    "startup_done",
];

/// What an event handler is told about the event.
#[derive(Debug, Clone, PartialEq)]
pub enum EventPayload {
    /// No details (`startup_done`, or `tab_changed` to no tab).
    None,
    /// A file in an editor tab.
    Buffer {
        /// Absolute path.
        path: PathBuf,
        /// File name shown on the tab.
        name: String,
        /// File extension, e.g. `rs`, or empty.
        language: String,
    },
    /// The active theme.
    Theme {
        /// Theme name.
        name: String,
    },
}

impl EventPayload {
    /// The payload for the file at `path`.
    pub fn buffer(path: &std::path::Path) -> Self {
        EventPayload::Buffer {
            path: path.to_path_buf(),
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            language: path
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default(),
        }
    }

    fn to_lua(&self, lua: &Lua) -> LuaResult<Value> {
        match self {
            EventPayload::None => Ok(Value::Nil),
            EventPayload::Buffer {
                path,
                name,
                language,
            } => {
                let t = lua.create_table()?;
                t.set("path", path.to_string_lossy().into_owned())?;
                t.set("name", name.as_str())?;
                t.set("language", language.as_str())?;
                Ok(Value::Table(t))
            },
            EventPayload::Theme { name } => {
                let t = lua.create_table()?;
                t.set("name", name.as_str())?;
                Ok(Value::Table(t))
            },
        }
    }
}

/// What running a keymap binding asks the app to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingOutcome {
    /// Run the named command.
    RunCommand(String),
    /// A Lua function ran; apply the commands it queued.
    Ran,
}

/// What a script host is allowed to do, so the app can check the commands that it queues
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptTrust {
    pub user_config: bool,
    pub fs: bool,
}

impl ScriptTrust {
    pub const NONE: ScriptTrust = ScriptTrust {
        // should be a plugin without any perms
        user_config: false,
        fs: false,
    };
}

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
    options: OptionSnapshot,
    keymap: SharedKeymap,
    commands: SharedCommands,
    handlers: SharedHandlers,
    buffer: SharedBuffer,
    status: SharedStatus,
    trust: ScriptTrust,
}

impl std::fmt::Debug for ScriptRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptRuntime").finish_non_exhaustive()
    }
}

impl ScriptRuntime {
    /// A fresh runtime with the `pinel` API installed.
    pub fn new() -> Result<Self, String> {
        Self::with_lua(
            Lua::new(),
            ScriptTrust {
                user_config: true,
                fs: true,
            },
        )
    }

    /// A runtime for a third-party plugin: the `pinel` API on a
    /// [`restricted_lua`] engine (no `os`, `io`, `require` or `load`; memory
    /// and per-call instruction limits), plus only the APIs `permissions`
    /// grant.
    pub fn sandboxed(permissions: &[Permission]) -> Result<Self, String> {
        let lua = restricted_lua().map_err(|e| lua_error_message(&e))?;
        let trust = ScriptTrust {
            user_config: false,
            fs: permissions.contains(&Permission::Fs),
        };
        let runtime = Self::with_lua(lua, trust)?;
        install_permissions(&runtime.lua, permissions).map_err(|e| lua_error_message(&e))?;
        Ok(runtime)
    }

    fn with_lua(lua: Lua, trust: ScriptTrust) -> Result<Self, String> {
        let queue: CommandQueue = Arc::new(Mutex::new(Vec::new()));
        let options: OptionSnapshot = Arc::new(Mutex::new(Vec::new()));
        let keymap: SharedKeymap = Arc::new(Mutex::new(KeymapState::default()));
        let commands: SharedCommands = Arc::new(Mutex::new(Vec::new()));
        let handlers: SharedHandlers = Arc::new(Mutex::new(Vec::new()));
        let buffer: SharedBuffer = Arc::new(Mutex::new(None));
        install_api(&lua, &queue, &options, &keymap, &commands, trust)
            .map_err(|e| lua_error_message(&e))?;
        install_events(&lua, &handlers).map_err(|e| lua_error_message(&e))?;
        install_buffer(&lua, &queue, &buffer, trust.fs).map_err(|e| lua_error_message(&e))?;
        let status: SharedStatus = Arc::new(Mutex::new(StatusState::default()));
        install_ui_extras(&lua, &queue, &status, &commands, trust.fs)
            .map_err(|e| lua_error_message(&e))?;
        Ok(Self {
            lua,
            queue,
            options,
            keymap,
            commands,
            handlers,
            buffer,
            status,
            trust,
        })
    }

    pub fn trust(&self) -> ScriptTrust {
        self.trust
    }

    /// Status bar items scripts added, in the order they were added.
    pub fn status_items(&self) -> Vec<StatusItemView> {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .items
            .iter()
            .map(|item| StatusItemView {
                id: item.id,
                text: item.text.clone(),
                align: item.align,
                clickable: item.on_click.is_some(),
            })
            .collect()
    }

    /// Runs what clicking status item `id` does, like a keymap binding.
    pub fn click_status_item(&self, id: u64) -> Result<BindingOutcome, String> {
        let status = self.status.lock().unwrap_or_else(|e| e.into_inner());
        let Some(item) = status.items.iter().find(|item| item.id == id) else {
            return Err("that status bar item was removed".to_string());
        };
        match &item.on_click {
            None => Err("that status bar item does nothing when clicked".to_string()),
            Some(BindingAction::Command(name)) => Ok(BindingOutcome::RunCommand(name.clone())),
            Some(BindingAction::Lua(key)) => {
                let function: mlua::Function =
                    self.lua.registry_value(key).map_err(|e| lua_error_message(&e))?;
                // Release the lock: the function may update this item.
                drop(status);
                reset_instruction_budget(&self.lua);
                function.call::<()>(()).map_err(|e| lua_error_message(&e))?;
                Ok(BindingOutcome::Ran)
            },
        }
    }

    /// Sets the active editor `pinel.buffer.current()` returns; `None` when
    /// no editor tab is active.
    pub fn set_buffer(&self, snapshot: Option<BufferSnapshot>) {
        *self.buffer.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }

    /// Whether any `pinel.on` handler is registered, so the app can skip
    /// tracking events nobody listens to.
    pub fn has_handlers(&self) -> bool {
        !self.handlers.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    /// Calls every handler for `event` with `payload`, in registration order.
    /// A handler that errors doesn't stop the others; its error is returned,
    /// naming the event.
    pub fn emit(&self, event: &str, payload: &EventPayload) -> Vec<String> {
        let functions: Vec<mlua::Function> = {
            let handlers = self.handlers.lock().unwrap_or_else(|e| e.into_inner());
            handlers
                .iter()
                .filter(|(name, _)| name == event)
                .filter_map(|(_, key)| self.lua.registry_value(key).ok())
                .collect()
        };
        if functions.is_empty() {
            return Vec::new();
        }
        let argument = match payload.to_lua(&self.lua) {
            Ok(argument) => argument,
            Err(err) => return vec![format!("{event}: {}", lua_error_message(&err))],
        };
        functions
            .into_iter()
            .filter_map(|function| {
                reset_instruction_budget(&self.lua);
                function
                    .call::<()>(argument.clone())
                    .err()
                    .map(|err| format!("{} (in {event} handler)", lua_error_message(&err)))
            })
            .collect()
    }

    /// Name and description of every registered command, in order.
    pub fn user_commands(&self) -> Vec<(String, String)> {
        self.commands
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|c| (c.name.clone(), c.description.clone()))
            .collect()
    }

    /// Calls the registered command `name`. Returns `Ok(false)` if there's no
    /// such command; its queued commands are then in
    /// [`take_commands`](Self::take_commands).
    pub fn run_user_command(&self, name: &str) -> Result<bool, String> {
        let commands = self.commands.lock().unwrap_or_else(|e| e.into_inner());
        let Some(command) = commands.iter().find(|c| c.name == name) else {
            return Ok(false);
        };
        let function: mlua::Function =
            self.lua.registry_value(&command.function).map_err(|e| lua_error_message(&e))?;
        // Release the lock: the command may register or list commands itself.
        drop(commands);
        reset_instruction_budget(&self.lua);
        function.call::<()>(()).map_err(|e| lua_error_message(&e))?;
        Ok(true)
    }

    /// The keymap `pinel.keymap` built, for [`keymap::publish`].
    pub fn user_keymap(&self) -> UserKeymap {
        let state = self.keymap.lock().unwrap_or_else(|e| e.into_inner());
        UserKeymap {
            bindings: state
                .bindings
                .iter()
                .enumerate()
                .map(|(index, (chord, _))| (chord.clone(), index))
                .collect(),
            disabled: state.disabled.clone(),
        }
    }

    /// Runs keymap binding `index`: returns the command to run, or calls the
    /// Lua function (whose queued commands [`take_commands`](Self::take_commands)
    /// then returns).
    pub fn run_binding(&self, index: usize) -> Result<BindingOutcome, String> {
        let state = self.keymap.lock().unwrap_or_else(|e| e.into_inner());
        match state.bindings.get(index) {
            Some((_, BindingAction::Command(name))) => Ok(BindingOutcome::RunCommand(name.clone())),
            Some((_, BindingAction::Lua(key))) => {
                let function: mlua::Function =
                    self.lua.registry_value(key).map_err(|e| lua_error_message(&e))?;
                // Release the lock: the function may call pinel.keymap itself.
                drop(state);
                reset_instruction_budget(&self.lua);
                function.call::<()>(()).map_err(|e| lua_error_message(&e))?;
                Ok(BindingOutcome::Ran)
            },
            None => Err(format!("keymap binding {index} no longer exists")),
        }
    }

    /// Sets the option values `pinel.opt` reads, e.g. from preferences
    /// before running `init.lua`.
    pub fn set_options(&self, snapshot: Vec<(&'static str, OptionValue)>) {
        *self.options.lock().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }

    /// Runs `source`, naming it `chunk_name` in error messages.
    pub fn run(&self, source: &str, chunk_name: &str) -> Result<(), String> {
        reset_instruction_budget(&self.lua);
        self.lua
            .load(source)
            .set_name(format!("={chunk_name}"))
            .exec()
            .map_err(|e| lua_error_message(&e))
    }

    /// The value of global `name` as text, for tests.
    #[cfg(test)]
    pub fn global_string(&self, name: &str) -> Result<String, String> {
        self.lua.globals().get::<String>(name).map_err(|e| lua_error_message(&e))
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

/// Installs `pinel.opt`: reading an option returns its current value,
/// assigning checks the type and range (raising a Lua error with the line
/// number if wrong) and queues [`EditorCommand::SetOption`].
fn install_opt(
    lua: &Lua,
    pinel: &mlua::Table,
    queue: &CommandQueue,
    options: &OptionSnapshot,
    user_config: bool,
) -> LuaResult<()> {
    let opt = lua.create_table()?;
    let meta = lua.create_table()?;

    let read = Arc::clone(options);
    meta.set(
        "__index",
        lua.create_function(move |lua, (_, name): (mlua::Table, String)| {
            let spec = lookup_option(lua, &name)?;
            let snapshot = read.lock().unwrap_or_else(|e| e.into_inner());
            let value = snapshot.iter().find(|(n, _)| *n == spec.name).map(|(_, v)| v.clone());
            match value {
                Some(OptionValue::Bool(b)) => Ok(Value::Boolean(b)),
                Some(OptionValue::Number(n)) => Ok(Value::Number(n)),
                Some(OptionValue::Text(t)) => Ok(Value::String(lua.create_string(&t)?)),
                None => Ok(Value::Nil),
            }
        })?,
    )?;

    let write = Arc::clone(options);
    let queue = Arc::clone(queue);
    meta.set(
        "__newindex",
        lua.create_function(move |lua, (_, name, value): (mlua::Table, String, Value)| {
            let spec = lookup_option(lua, &name)?;
            if !user_config {
                return Err(located_error(
                    lua,
                    format!(
                        "pinel.opt.{} can only be set from your own init.lua",
                        spec.name
                    ),
                ));
            }
            let value = match value {
                Value::Boolean(b) => OptionValue::Bool(b),
                Value::Integer(i) => OptionValue::Number(i as f64),
                Value::Number(n) => OptionValue::Number(n),
                Value::String(s) => OptionValue::Text(s.to_str()?.to_string()),
                other => {
                    return Err(located_error(
                        lua,
                        format!("{} can't be set to a {}", spec.name, other.type_name()),
                    ))
                },
            };
            spec.check(&value).map_err(|e| located_error(lua, e))?;

            let mut snapshot = write.lock().unwrap_or_else(|e| e.into_inner());
            match snapshot.iter_mut().find(|(n, _)| *n == spec.name) {
                Some((_, slot)) => *slot = value.clone(),
                None => snapshot.push((spec.name, value.clone())),
            }
            queue.lock().unwrap_or_else(|e| e.into_inner()).push(EditorCommand::SetOption {
                name: spec.name.to_string(),
                value,
            });
            Ok(())
        })?,
    )?;

    opt.set_metatable(Some(meta));
    pinel.set("opt", opt)
}

/// A Lua error for `message`, prefixed with the calling Lua code's
/// `file:line:` like `error(message, 2)` would, so mistakes in `init.lua`
/// point at the right line.
fn located_error(lua: &Lua, message: impl std::fmt::Display) -> mlua::Error {
    let location = (1..4).find_map(|level| {
        let frame = lua.inspect_stack(level)?;
        let line = frame.curr_line();
        let src = frame.source().short_src.map(|s| s.into_owned())?;
        (line > 0).then(|| format!("{src}:{line}: "))
    });
    mlua::Error::runtime(format!("{}{message}", location.unwrap_or_default()))
}

/// The spec for option `name`, or a Lua error suggesting the closest name.
fn lookup_option(
    lua: &Lua,
    name: &str,
) -> LuaResult<&'static crate::config::preferences::OptionSpec> {
    use crate::config::preferences::{option_spec, OPTIONS};
    option_spec(name).ok_or_else(|| {
        let guess = OPTIONS
            .iter()
            .map(|o| (crate::theme::edit_distance(name, o.name), o.name))
            .filter(|(d, _)| *d <= 3)
            .min_by_key(|(d, _)| *d);
        located_error(
            lua,
            match guess {
                Some((_, guess)) => format!("unknown option {name} (did you mean {guess}?)"),
                None => format!("unknown option {name}"),
            },
        )
    })
}

/// A command name that can be run or bound (built-in or registered), or a
/// Lua error suggesting the closest one.
fn check_command_name(lua: &Lua, name: &str, commands: &SharedCommands) -> LuaResult<()> {
    use crate::features::command_palette::RUNNABLE_COMMANDS;
    let registered: Vec<String> = commands
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|c| c.name.clone())
        .collect();
    if RUNNABLE_COMMANDS.contains(&name) || registered.iter().any(|c| c == name) {
        return Ok(());
    }
    let guess = RUNNABLE_COMMANDS
        .iter()
        .map(|c| (*c).to_string())
        .chain(registered)
        .map(|c| {
            (
                crate::theme::edit_distance(&name.to_lowercase(), &c.to_lowercase()),
                c,
            )
        })
        .filter(|(d, _)| *d <= 3)
        .min_by_key(|(d, _)| *d);
    Err(located_error(
        lua,
        match guess {
            Some((_, guess)) => format!("unknown command \"{name}\" (did you mean \"{guess}\"?)"),
            None => format!("unknown command \"{name}\""),
        },
    ))
}

/// Installs `pinel.keymap.set(chord, command_or_function)` and
/// `pinel.keymap.del(chord)`.
fn install_keymap(
    lua: &Lua,
    pinel: &mlua::Table,
    keymap: &SharedKeymap,
    commands: &SharedCommands,
    any_file: bool,
) -> LuaResult<()> {
    let table = lua.create_table()?;

    let state = Arc::clone(keymap);
    let known = Arc::clone(commands);
    table.set(
        "set",
        lua.create_function(move |lua, (chord, action): (String, Value)| {
            let chord = KeyChord::parse(&chord).map_err(|e| located_error(lua, e))?;
            let action = match action {
                Value::String(name) => {
                    let name = name.to_str()?.to_string();
                    check_command_name(lua, &name, &known)?;
                    check_fs_command(lua, "keymap.set", &name, any_file)?;
                    BindingAction::Command(name)
                },
                Value::Function(function) => {
                    BindingAction::Lua(lua.create_registry_value(function)?)
                },
                other => {
                    return Err(located_error(
                        lua,
                        format!(
                            "pinel.keymap.set needs a command name or a function, got a {}",
                            other.type_name()
                        ),
                    ))
                },
            };
            state.lock().unwrap_or_else(|e| e.into_inner()).bindings.push((chord, action));
            Ok(())
        })?,
    )?;

    let state = Arc::clone(keymap);
    table.set(
        "del",
        lua.create_function(move |lua, chord: String| {
            let chord = KeyChord::parse(&chord).map_err(|e| located_error(lua, e))?;
            let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
            state.bindings.retain(|(c, _)| *c != chord);
            if !state.disabled.contains(&chord) {
                state.disabled.push(chord);
            }
            Ok(())
        })?,
    )?;

    pinel.set("keymap", table)
}

const FS_COMMANDS: &[&str] = &["Save File", "Save As", "Go to Definition"];

fn check_fs_command(lua: &Lua, what: &str, name: &str, any_file: bool) -> LuaResult<()> {
    if !any_file && FS_COMMANDS.contains(&name) {
        return Err(located_error(
            lua,
            format!("{what}: \"{name}\" needs the fs permission"),
        ));
    }
    Ok(())
}

/// Installs `pinel.commands.register(name, function, description?)` and
/// `pinel.commands.run(name)`.
fn install_commands(
    lua: &Lua,
    pinel: &mlua::Table,
    queue: &CommandQueue,
    commands: &SharedCommands,
    any_file: bool,
) -> LuaResult<()> {
    let table = lua.create_table()?;

    let registry = Arc::clone(commands);
    table.set(
        "register",
        lua.create_function(
            move |lua, (name, function, description): (String, mlua::Function, Option<String>)| {
                let name = name.trim().to_string();
                if name.is_empty() {
                    return Err(located_error(lua, "a command needs a name"));
                }
                if crate::features::command_palette::RUNNABLE_COMMANDS.contains(&name.as_str()) {
                    return Err(located_error(
                        lua,
                        format!("\"{name}\" is a built-in command; pick another name"),
                    ));
                }
                let command = UserCommand {
                    name: name.clone(),
                    description: description.unwrap_or_default(),
                    function: lua.create_registry_value(function)?,
                };
                let mut registry = registry.lock().unwrap_or_else(|e| e.into_inner());
                // Registering a name again replaces it, so reloading is harmless.
                match registry.iter_mut().find(|c| c.name == name) {
                    Some(existing) => *existing = command,
                    None => registry.push(command),
                }
                Ok(())
            },
        )?,
    )?;

    let known = Arc::clone(commands);
    let queue = Arc::clone(queue);
    table.set(
        "run",
        lua.create_function(move |lua, name: String| {
            check_command_name(lua, &name, &known)?;
            check_fs_command(lua, "commands.run", &name, any_file)?;
            queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(EditorCommand::RunCommand(name));
            Ok(())
        })?,
    )?;

    pinel.set("commands", table)
}

/// Registers `table.<name>` as a Lua function that, given a valid active
/// editor, queues the command `make` builds; errors otherwise.
fn editor_fn<A>(
    lua: &Lua,
    table: &mlua::Table,
    name: &'static str,
    queue: &CommandQueue,
    buffer: &SharedBuffer,
    make: impl Fn(&Lua, A) -> LuaResult<EditorCommand> + 'static,
) -> LuaResult<()>
where
    A: mlua::FromLuaMulti,
{
    let queue = Arc::clone(queue);
    let buffer = Arc::clone(buffer);
    let f = lua.create_function(move |lua, args: A| {
        if buffer.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            return Err(located_error(
                lua,
                format!("{name}: no file is open in the editor"),
            ));
        }
        let command = make(lua, args)?;
        queue.lock().unwrap_or_else(|e| e.into_inner()).push(command);
        Ok(())
    })?;
    table.set(name, f)
}

/// A 1-based line or column from Lua, or an error naming `what`.
fn position(lua: &Lua, what: &str, value: i64) -> LuaResult<usize> {
    usize::try_from(value)
        .ok()
        .filter(|v| *v >= 1)
        .ok_or_else(|| located_error(lua, format!("{what} must be 1 or more, got {value}")))
}

/// Installs `pinel.buffer` (read and edit the active file) and
/// `pinel.editor` (cursor and opening files). Edits are queued and go
/// through the editor like typing, so undo works; they apply after the Lua
/// function returns.
fn install_buffer(
    lua: &Lua,
    queue: &CommandQueue,
    buffer: &SharedBuffer,
    any_file: bool,
) -> LuaResult<()> {
    let pinel: mlua::Table = lua.globals().get("pinel")?;
    let buf = lua.create_table()?;
    let editor = lua.create_table()?;

    let read = Arc::clone(buffer);
    buf.set(
        "current",
        lua.create_function(move |lua, ()| {
            let snapshot = read.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(s) = snapshot else {
                return Ok(Value::Nil);
            };
            let t = lua.create_table()?;
            if let Some(path) = &s.path {
                t.set("path", path.to_string_lossy().into_owned())?;
            }
            t.set("name", s.name)?;
            t.set("language", s.language)?;
            t.set("text", s.text)?;
            t.set("line", s.line)?;
            t.set("column", s.column)?;
            t.set("selection", s.selection)?;
            Ok(Value::Table(t))
        })?,
    )?;

    editor_fn(
        lua,
        &buf,
        "insert",
        queue,
        buffer,
        |lua, (text, line, column): (String, Option<i64>, Option<i64>)| {
            let at = match (line, column) {
                (Some(line), column) => Some((
                    position(lua, "line", line)?,
                    position(lua, "column", column.unwrap_or(1))?,
                )),
                (None, Some(_)) => {
                    return Err(located_error(lua, "insert: a column needs a line too"))
                },
                (None, None) => None,
            };
            Ok(EditorCommand::InsertText { text, at })
        },
    )?;
    editor_fn(
        lua,
        &buf,
        "replace_selection",
        queue,
        buffer,
        |_, text: String| Ok(EditorCommand::InsertText { text, at: None }),
    )?;
    editor_fn(lua, &buf, "set_text", queue, buffer, |_, text: String| {
        Ok(EditorCommand::ReplaceAllText(text))
    })?;

    editor_fn(
        lua,
        &editor,
        "set_cursor",
        queue,
        buffer,
        |lua, (line, column): (i64, Option<i64>)| {
            Ok(EditorCommand::GotoPosition {
                line: position(lua, "line", line)?,
                column: position(lua, "column", column.unwrap_or(1))?,
            })
        },
    )?;

    let read = Arc::clone(buffer);
    editor.set(
        "cursor",
        lua.create_function(move |_, ()| {
            let snapshot = read.lock().unwrap_or_else(|e| e.into_inner()).clone();
            Ok(snapshot.map(|s| (s.line, s.column)).unwrap_or((0, 0)))
        })?,
    )?;

    let open_queue = Arc::clone(queue);
    editor.set(
        "open",
        lua.create_function(move |lua, path: String| {
            if path.trim().is_empty() {
                return Err(located_error(lua, "open: the path is empty"));
            }
            open_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(EditorCommand::OpenPath {
                    path: PathBuf::from(path),
                    workspace_only: !any_file,
                });
            Ok(())
        })?,
    )?;

    pinel.set("buffer", buf)?;
    pinel.set("editor", editor)
}

/// Installs `pinel.ui.notify(message, { level = ... })` and
/// `pinel.ui.status_item({ text, align, command | on_click })`.
fn install_ui_extras(
    lua: &Lua,
    queue: &CommandQueue,
    status: &SharedStatus,
    commands: &SharedCommands,
    any_file: bool,
) -> LuaResult<()> {
    let pinel: mlua::Table = lua.globals().get("pinel")?;
    let ui: mlua::Table = pinel.get("ui")?;

    let notify_queue = Arc::clone(queue);
    ui.set(
        "notify",
        lua.create_function(move |lua, (message, opts): (String, Option<mlua::Table>)| {
            let level = match opts.map(|o| o.get::<Option<String>>("level")).transpose()?.flatten() {
                None => NotifyLevel::Info,
                Some(level) => match level.as_str() {
                    "info" => NotifyLevel::Info,
                    "success" => NotifyLevel::Success,
                    "error" => NotifyLevel::Error,
                    other => {
                        return Err(located_error(
                            lua,
                            format!("notify: level must be \"info\", \"success\" or \"error\", got \"{other}\""),
                        ))
                    },
                },
            };
            notify_queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(EditorCommand::Notify { message, level });
            Ok(())
        })?,
    )?;

    let items = Arc::clone(status);
    let known = Arc::clone(commands);
    ui.set(
        "status_item",
        lua.create_function(move |lua, spec: mlua::Table| {
            let text: String = spec
                .get::<Option<String>>("text")?
                .ok_or_else(|| located_error(lua, "status_item needs `text`"))?;
            let align = match spec.get::<Option<String>>("align")?.as_deref() {
                None | Some("right") => StatusAlign::Right,
                Some("left") => StatusAlign::Left,
                Some(other) => {
                    return Err(located_error(
                        lua,
                        format!(
                            "status_item: align must be \"left\" or \"right\", got \"{other}\""
                        ),
                    ))
                },
            };
            let command = spec.get::<Option<String>>("command")?;
            let on_click = spec.get::<Option<mlua::Function>>("on_click")?;
            let action = match (command, on_click) {
                (Some(_), Some(_)) => {
                    return Err(located_error(
                        lua,
                        "status_item: give `command` or `on_click`, not both",
                    ))
                },
                (Some(name), None) => {
                    check_command_name(lua, &name, &known)?;
                    check_fs_command(lua, "status_item", &name, any_file)?;
                    Some(BindingAction::Command(name))
                },
                (None, Some(function)) => {
                    Some(BindingAction::Lua(lua.create_registry_value(function)?))
                },
                (None, None) => None,
            };

            let id = {
                let mut state = items.lock().unwrap_or_else(|e| e.into_inner());
                state.next_id += 1;
                let id = state.next_id;
                state.items.push(StatusItem {
                    id,
                    text,
                    align,
                    on_click: action,
                });
                id
            };

            // The handle scripts keep: item:set_text("…"), item:remove().
            let handle = lua.create_table()?;
            handle.set("id", id)?;
            let state = Arc::clone(&items);
            handle.set(
                "set_text",
                lua.create_function(move |_, (_, text): (mlua::Table, String)| {
                    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(item) = state.items.iter_mut().find(|i| i.id == id) {
                        item.text = text;
                    }
                    Ok(())
                })?,
            )?;
            let state = Arc::clone(&items);
            handle.set(
                "remove",
                lua.create_function(move |_, _: mlua::Table| {
                    state.lock().unwrap_or_else(|e| e.into_inner()).items.retain(|i| i.id != id);
                    Ok(())
                })?,
            )?;
            Ok(handle)
        })?,
    )
}

/// Installs `pinel.on(event, function)`. Needs `pinel` to exist already.
fn install_events(lua: &Lua, handlers: &SharedHandlers) -> LuaResult<()> {
    let pinel: mlua::Table = lua.globals().get("pinel")?;
    let handlers = Arc::clone(handlers);
    pinel.set(
        "on",
        lua.create_function(move |lua, (event, function): (String, mlua::Function)| {
            if !EVENTS.contains(&event.as_str()) {
                let guess = EVENTS
                    .iter()
                    .map(|e| (crate::theme::edit_distance(&event, e), *e))
                    .filter(|(d, _)| *d <= 3)
                    .min_by_key(|(d, _)| *d);
                return Err(located_error(
                    lua,
                    match guess {
                        Some((_, guess)) => {
                            format!("unknown event {event} (did you mean {guess}?)")
                        },
                        None => format!("unknown event {event} (events: {})", EVENTS.join(", ")),
                    },
                ));
            }
            let key = lua.create_registry_value(function)?;
            handlers.lock().unwrap_or_else(|e| e.into_inner()).push((event, key));
            Ok(())
        })?,
    )
}

/// Installs the global `pinel` table.
fn install_api(
    lua: &Lua,
    queue: &CommandQueue,
    options: &OptionSnapshot,
    keymap: &SharedKeymap,
    commands: &SharedCommands,
    trust: ScriptTrust,
) -> LuaResult<()> {
    let pinel = lua.create_table()?;
    install_opt(lua, &pinel, queue, options, trust.user_config)?;
    install_keymap(lua, &pinel, keymap, commands, trust.fs)?;
    install_commands(lua, &pinel, queue, commands, trust.fs)?;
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

/// Loads `init.lua` into a new runtime, with `pinel.opt` reading `prefs`.
pub fn load_startup_script(
    prefs: &crate::config::preferences::EditorPreferences,
) -> StartupScriptLoad {
    load_script_from(startup_script_path(), prefs.option_snapshot())
}

/// Reads the script at `path` and runs it in a new runtime. A missing file
/// gives a runtime with no commands and no error, so later API calls (and a
/// reload after the file is created) still have somewhere to run.
fn load_script_from(path: PathBuf, options: Vec<(&'static str, OptionValue)>) -> StartupScriptLoad {
    load_into(ScriptRuntime::new(), path, "init.lua", options)
}

/// Loads an enabled plugin's `init.lua` from `dir` into its own sandboxed
/// runtime with `permissions`. Errors name it `<id>/init.lua`.
pub fn load_plugin(
    dir: &std::path::Path,
    id: &str,
    permissions: &[Permission],
    prefs: &crate::config::preferences::EditorPreferences,
) -> StartupScriptLoad {
    load_into(
        ScriptRuntime::sandboxed(permissions),
        dir.join("init.lua"),
        &format!("{id}/init.lua"),
        prefs.option_snapshot(),
    )
}

/// Reads `path` and runs it as `chunk_name` in `runtime`.
fn load_into(
    runtime: Result<ScriptRuntime, String>,
    path: PathBuf,
    chunk_name: &str,
    options: Vec<(&'static str, OptionValue)>,
) -> StartupScriptLoad {
    let runtime = match runtime {
        Ok(runtime) => {
            runtime.set_options(options);
            runtime
        },
        Err(err) => {
            return StartupScriptLoad {
                path,
                source: None,
                commands: Vec::new(),
                error: Some(format!("{chunk_name}: couldn't start Lua: {err}")),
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
                error: Some(format!("{chunk_name}: {err}")),
                runtime: Some(runtime),
            };
        },
    };

    let error = runtime.run(&source, chunk_name).err();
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
    fn test_lua_error_message_drops_traceback() -> LuaResult<()> {
        let lua = Lua::new();
        let f: mlua::Function =
            lua.load("return function() error('bad') end").set_name("=x.lua").eval()?;
        let message = f.call::<()>(()).err().as_ref().map(lua_error_message).unwrap_or_default();
        assert_eq!(message, "x.lua:1: bad");
        Ok(())
    }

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
        let load = load_script_from(dir.path().join("init.lua"), Vec::new());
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
        let load = load_script_from(path, Vec::new());
        assert!(load.error.is_some());
        assert!(load.commands.is_empty());
        Ok(())
    }

    fn runtime_with_defaults() -> Result<ScriptRuntime, String> {
        let runtime = ScriptRuntime::new()?;
        runtime.set_options(
            crate::config::preferences::EditorPreferences::default().option_snapshot(),
        );
        Ok(runtime)
    }

    #[test]
    fn test_opt_reads_current_values() -> Result<(), String> {
        let runtime = runtime_with_defaults()?;
        runtime.run(
            r#"assert(pinel.opt.font_size == 16, "font") assert(pinel.opt.vim_mode == false, "vim")
               assert(pinel.opt.theme == "Pinel Blueberry Dark", "theme")"#,
            "init.lua",
        )
    }

    #[test]
    fn test_opt_assignment_queues_set_option_and_updates_reads() -> Result<(), String> {
        let runtime = runtime_with_defaults()?;
        runtime.run(
            "pinel.opt.font_size = 18 pinel.opt.vim_mode = true assert(pinel.opt.font_size == 18)",
            "init.lua",
        )?;
        let commands = runtime.take_commands();
        assert_eq!(commands.len(), 2);
        assert!(
            matches!(&commands[0], EditorCommand::SetOption { name, value: OptionValue::Number(n) } if name == "font_size" && *n == 18.0)
        );
        assert!(
            matches!(&commands[1], EditorCommand::SetOption { name, value: OptionValue::Bool(true) } if name == "vim_mode")
        );
        Ok(())
    }

    #[test]
    fn test_opt_out_of_range_is_a_lua_error_with_line() -> Result<(), String> {
        let runtime = runtime_with_defaults()?;
        let err = runtime.run("\npinel.opt.font_size = 40", "init.lua").err().unwrap_or_default();
        assert!(err.starts_with("init.lua:2:"), "{err}");
        assert!(err.contains("between 12 and 24"), "{err}");
        assert!(runtime.take_commands().is_empty());
        Ok(())
    }

    #[test]
    fn test_opt_unknown_name_suggests() -> Result<(), String> {
        let runtime = runtime_with_defaults()?;
        let err = runtime.run("pinel.opt.fnot_size = 14", "init.lua").err().unwrap_or_default();
        assert!(
            err.contains("unknown option fnot_size (did you mean font_size?)"),
            "{err}"
        );
        let err = runtime.run("print(pinel.opt.vim)", "init.lua").err().unwrap_or_default();
        assert!(err.contains("unknown option vim"), "{err}");
        Ok(())
    }

    #[test]
    fn test_opt_wrong_type_is_an_error() -> Result<(), String> {
        let runtime = runtime_with_defaults()?;
        let err = runtime.run("pinel.opt.vim_mode = 'yes'", "init.lua").err().unwrap_or_default();
        assert!(err.contains("vim_mode must be true or false"), "{err}");
        let err = runtime.run("pinel.opt.theme = {}", "init.lua").err().unwrap_or_default();
        assert!(err.contains("theme can't be set to a table"), "{err}");
        Ok(())
    }

    fn runtime_with_buffer() -> Result<ScriptRuntime, String> {
        let runtime = ScriptRuntime::new()?;
        runtime.set_buffer(Some(BufferSnapshot {
            path: Some(PathBuf::from("/p/main.rs")),
            name: "main.rs".into(),
            language: "rs".into(),
            text: "fn main() {}\n".into(),
            line: 1,
            column: 4,
            selection: "main".into(),
        }));
        Ok(runtime)
    }

    #[test]
    fn test_load_plugin_runs_sandboxed_with_plugin_chunk_name(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("init.lua"),
            "pinel.ui.show_sidebar(false)\nassert(os == nil)\nerror('boom')\n",
        )?;
        let prefs = crate::config::preferences::EditorPreferences::default();
        let load = load_plugin(dir.path(), "word-count", &[], &prefs);
        assert_eq!(load.commands.len(), 1);
        assert_eq!(load.error.as_deref(), Some("word-count/init.lua:3: boom"));
        Ok(())
    }

    #[test]
    fn test_sandboxed_runtime_has_api_but_no_os_io() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[])?;
        runtime.run(
            r#"assert(os == nil and io == nil and require == nil and load == nil)
               assert(pinel.fs == nil and pinel.shell == nil)
               pinel.ui.show_sidebar(false)"#,
            "plugin.lua",
        )?;
        assert_eq!(runtime.take_commands().len(), 1);
        Ok(())
    }

    #[test]
    fn test_sandboxed_instruction_limit_is_per_call() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[])?;
        // ~3 instructions per iteration: 10M iterations is about 30M of the
        // 50M budget, so it only passes twice if the budget resets per call.
        let busy = "local x = 0 for i = 1, 10000000 do x = x + 1 end";
        runtime.run(busy, "plugin.lua")?;
        runtime.run(busy, "plugin.lua")?;
        let err = runtime.run("while true do end", "plugin.lua").err().unwrap_or_default();
        assert!(err.contains("ran too long"), "{err}");
        Ok(())
    }

    #[test]
    fn test_sandboxed_fs_permission() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("note.txt");
        let runtime = ScriptRuntime::sandboxed(&[Permission::Fs])?;
        runtime.run(
            &format!(
                r#"local p = {path:?}
                   pinel.fs.write(p, "hello")
                   assert(pinel.fs.exists(p) and pinel.fs.read(p) == "hello")
                   assert(pinel.fs.list({dir:?})[1] == "note.txt")
                   assert(pinel.shell == nil)"#,
                path = file.to_string_lossy(),
                dir = dir.path().to_string_lossy()
            ),
            "plugin.lua",
        )?;
        assert_eq!(fs::read_to_string(&file)?, "hello");
        Ok(())
    }

    #[test]
    fn test_sandboxed_commands_run_save_needs_fs() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[])?;
        for name in FS_COMMANDS {
            let err = runtime
                .run(&format!("pinel.commands.run({name:?})"), "plugin.lua")
                .err()
                .unwrap_or_default();
            assert!(err.contains("needs the fs permission"), "{err}");
        }
        assert!(runtime.take_commands().is_empty());

        let runtime = ScriptRuntime::sandboxed(&[Permission::Fs])?;
        runtime.run(r#"pinel.commands.run("Save File")"#, "plugin.lua")?;
        assert!(matches!(runtime.take_commands().as_slice(),
            [EditorCommand::RunCommand(name)] if name == "Save File"));
        Ok(())
    }

    #[test]
    fn test_sandboxed_keymap_and_status_item_fs_commands_need_fs() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[])?;
        for name in FS_COMMANDS {
            for source in [
                format!("pinel.keymap.set(\"ctrl+shift+9\", {name:?})"),
                format!("pinel.ui.status_item({{ text = \"x\", command = {name:?} }})"),
            ] {
                let err = runtime.run(&source, "plugin.lua").err().unwrap_or_default();
                assert!(err.contains("needs the fs permission"), "{err}");
            }
        }
        assert!(runtime.user_keymap().bindings.is_empty());
        assert!(runtime.status_items().is_empty());

        let runtime = ScriptRuntime::sandboxed(&[Permission::Fs])?;
        runtime.run(
            r#"pinel.keymap.set("ctrl+shift+9", "Save File")
               pinel.ui.status_item({ text = "x", command = "Save File" })"#,
            "plugin.lua",
        )?;
        assert_eq!(runtime.user_keymap().bindings.len(), 1);
        assert_eq!(runtime.status_items().len(), 1);
        Ok(())
    }

    #[test]
    fn test_sandboxed_opt_is_read_only() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[Permission::Fs, Permission::Shell])?;
        runtime.set_options(vec![("autosave", OptionValue::Bool(false))]);
        runtime.run("assert(pinel.opt.autosave == false)", "plugin.lua")?;
        let err = runtime.run("pinel.opt.autosave = true", "plugin.lua").err().unwrap_or_default();
        assert!(
            err.contains("can only be set from your own init.lua"),
            "{err}"
        );
        assert!(runtime.take_commands().is_empty());
        runtime.run("assert(pinel.opt.autosave == false)", "plugin.lua")
    }

    #[test]
    fn test_script_runtime_trust() -> Result<(), String> {
        assert_eq!(
            ScriptRuntime::new()?.trust(),
            ScriptTrust {
                user_config: true,
                fs: true
            }
        );
        assert_eq!(ScriptRuntime::sandboxed(&[])?.trust(), ScriptTrust::NONE);
        assert!(ScriptRuntime::sandboxed(&[Permission::Fs])?.trust().fs);
        Ok(())
    }

    #[test]
    fn test_sandboxed_open_is_workspace_only() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[])?;
        runtime.run(r#"pinel.editor.open("/etc/hosts")"#, "plugin.lua")?;
        assert!(matches!(
            runtime.take_commands().as_slice(),
            [EditorCommand::OpenPath {
                workspace_only: true,
                ..
            }]
        ));

        let runtime = ScriptRuntime::sandboxed(&[Permission::Fs])?;
        runtime.run(r#"pinel.editor.open("/etc/hosts")"#, "plugin.lua")?;
        assert!(matches!(
            runtime.take_commands().as_slice(),
            [EditorCommand::OpenPath {
                workspace_only: false,
                ..
            }]
        ));
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn test_sandboxed_shell_permission() -> Result<(), String> {
        let runtime = ScriptRuntime::sandboxed(&[Permission::Shell])?;
        runtime.run(
            r#"local r = pinel.shell.run("echo", { "hi; rm -rf /" })
               assert(r.status == 0, tostring(r.status))
               assert(r.stdout == "hi; rm -rf /\n", r.stdout)
               assert(pinel.fs == nil)"#,
            "plugin.lua",
        )
    }

    #[test]
    #[cfg(unix)]
    fn test_run_with_timeout_stops_slow_programs() {
        let result = run_with_timeout(
            "sleep",
            &["5".to_string()],
            std::time::Duration::from_millis(100),
        );
        assert!(matches!(result, Err(e) if e.kind() == std::io::ErrorKind::TimedOut));
    }

    #[test]
    fn test_permission_parse_and_names() {
        for permission in Permission::ALL {
            assert_eq!(Permission::parse(permission.name()), Some(permission));
            assert!(!permission.describe().is_empty());
        }
        assert_eq!(Permission::parse("root"), None);
    }

    #[test]
    fn test_notify_levels() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.ui.notify("hi") pinel.ui.notify("ok", { level = "success" })
               pinel.ui.notify("bad", { level = "error" })"#,
            "init.lua",
        )?;
        let levels: Vec<NotifyLevel> = runtime
            .take_commands()
            .into_iter()
            .filter_map(|c| match c {
                EditorCommand::Notify { level, .. } => Some(level),
                _ => None,
            })
            .collect();
        assert_eq!(
            levels,
            vec![NotifyLevel::Info, NotifyLevel::Success, NotifyLevel::Error]
        );
        let err = runtime
            .run(r#"pinel.ui.notify("x", { level = "warn" })"#, "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("level must be"), "{err}");
        Ok(())
    }

    #[test]
    fn test_status_item_add_update_remove() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"branch = pinel.ui.status_item({ text = "main", align = "left" })
               clock = pinel.ui.status_item({ text = "12:00", command = "Toggle Terminal" })
               branch:set_text("dev")"#,
            "init.lua",
        )?;
        let items = runtime.status_items();
        assert_eq!(items.len(), 2);
        assert_eq!(
            (items[0].text.as_str(), items[0].align, items[0].clickable),
            ("dev", StatusAlign::Left, false)
        );
        assert_eq!(
            (items[1].align, items[1].clickable),
            (StatusAlign::Right, true)
        );
        assert_eq!(
            runtime.click_status_item(items[1].id)?,
            BindingOutcome::RunCommand("Toggle Terminal".into())
        );
        runtime.run("branch:remove() branch:set_text('gone')", "x")?;
        assert_eq!(runtime.status_items().len(), 1);
        Ok(())
    }

    #[test]
    fn test_status_item_on_click_runs_lua() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"item = pinel.ui.status_item({ text = "0", on_click = function()
                   item:set_text("1") pinel.ui.notify("clicked") end })"#,
            "init.lua",
        )?;
        let id = runtime.status_items()[0].id;
        assert_eq!(runtime.click_status_item(id)?, BindingOutcome::Ran);
        assert_eq!(runtime.status_items()[0].text, "1");
        assert_eq!(runtime.take_commands().len(), 1);
        Ok(())
    }

    #[test]
    fn test_status_item_rejects_bad_specs() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        for (script, expected) in [
            ("pinel.ui.status_item({})", "needs `text`"),
            ("pinel.ui.status_item({ text = 'x', align = 'top' })", "align must be"),
            ("pinel.ui.status_item({ text = 'x', command = 'Nope' })", "unknown command"),
            ("pinel.ui.status_item({ text = 'x', command = 'Save File', on_click = function() end })", "not both"),
        ] {
            let err = runtime.run(script, "init.lua").err().unwrap_or_default();
            assert!(err.contains(expected), "{script}: {err}");
        }
        Ok(())
    }

    #[test]
    fn test_buffer_current_reads_snapshot() -> Result<(), String> {
        let runtime = runtime_with_buffer()?;
        runtime.run(
            r#"local b = pinel.buffer.current()
               assert(b.path == "/p/main.rs" and b.name == "main.rs" and b.language == "rs")
               assert(b.text == "fn main() {}\n" and b.selection == "main")
               assert(b.line == 1 and b.column == 4)
               local l, c = pinel.editor.cursor() assert(l == 1 and c == 4)"#,
            "init.lua",
        )
    }

    #[test]
    fn test_buffer_current_is_nil_without_editor() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run("assert(pinel.buffer.current() == nil)", "init.lua")?;
        let err = runtime.run("pinel.buffer.insert('x')", "init.lua").err().unwrap_or_default();
        assert!(err.contains("insert: no file is open"), "{err}");
        Ok(())
    }

    #[test]
    fn test_buffer_edits_queue_commands() -> Result<(), String> {
        let runtime = runtime_with_buffer()?;
        runtime.run(
            r#"pinel.buffer.insert("// hi\n", 1)
               pinel.buffer.replace_selection("start")
               pinel.buffer.set_text("all new")
               pinel.editor.set_cursor(3, 2)
               pinel.editor.open("notes.md")"#,
            "init.lua",
        )?;
        let commands = runtime.take_commands();
        assert!(
            matches!(&commands[0], EditorCommand::InsertText { text, at: Some((1, 1)) } if text == "// hi\n")
        );
        assert!(
            matches!(&commands[1], EditorCommand::InsertText { text, at: None } if text == "start")
        );
        assert!(matches!(&commands[2], EditorCommand::ReplaceAllText(t) if t == "all new"));
        assert!(matches!(
            &commands[3],
            EditorCommand::GotoPosition { line: 3, column: 2 }
        ));
        assert!(
            matches!(&commands[4], EditorCommand::OpenPath { path, workspace_only: false } if path == std::path::Path::new("notes.md"))
        );
        Ok(())
    }

    #[test]
    fn test_buffer_positions_are_checked() -> Result<(), String> {
        let runtime = runtime_with_buffer()?;
        let err = runtime.run("pinel.editor.set_cursor(0)", "init.lua").err().unwrap_or_default();
        assert!(err.contains("line must be 1 or more, got 0"), "{err}");
        let err = runtime
            .run("pinel.buffer.insert('x', nil, 3)", "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("a column needs a line"), "{err}");
        Ok(())
    }

    #[test]
    fn test_on_handlers_receive_payload_in_order() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"seen = {}
               pinel.on("buffer_save", function(buf) table.insert(seen, "a:" .. buf.name .. ":" .. buf.language) end)
               pinel.on("buffer_save", function(buf) table.insert(seen, "b:" .. buf.path) end)
               pinel.on("buffer_open", function() table.insert(seen, "open") end)"#,
            "init.lua",
        )?;
        assert!(runtime.has_handlers());
        let errors = runtime.emit(
            "buffer_save",
            &EventPayload::buffer(std::path::Path::new("/tmp/x/main.rs")),
        );
        assert!(errors.is_empty(), "{errors:?}");
        runtime.run(
            r#"assert(#seen == 2, "count " .. #seen) assert(seen[1] == "a:main.rs:rs", seen[1])
               assert(seen[2] == "b:/tmp/x/main.rs", seen[2])"#,
            "check",
        )
    }

    #[test]
    fn test_on_handler_error_does_not_stop_others() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.on("theme_changed", function() error("boom") end)
               pinel.on("theme_changed", function(t) pinel.ui.set_sidebar_width(#t.name * 100) end)"#,
            "init.lua",
        )?;
        let errors = runtime.emit(
            "theme_changed",
            &EventPayload::Theme {
                name: "Nord".into(),
            },
        );
        assert_eq!(
            errors,
            vec!["init.lua:1: boom (in theme_changed handler)".to_string()]
        );
        assert!(matches!(
            runtime.take_commands().as_slice(),
            [EditorCommand::SetSidebarWidth(w)] if *w == 400.0
        ));
        Ok(())
    }

    #[test]
    fn test_on_unknown_event_suggests() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        assert!(!runtime.has_handlers());
        let err = runtime
            .run(r#"pinel.on("buffer_saved", function() end)"#, "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("did you mean buffer_save?"), "{err}");
        Ok(())
    }

    #[test]
    fn test_emit_with_no_payload_passes_nil() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.on("startup_done", function(x) assert(x == nil) ok = true end)"#,
            "init.lua",
        )?;
        assert!(runtime.emit("startup_done", &EventPayload::None).is_empty());
        runtime.run("assert(ok)", "check")
    }

    #[test]
    fn test_commands_register_and_run_user_command() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.commands.register("My: Hide Sidebar", function() pinel.ui.show_sidebar(false) end, "Hide it")"#,
            "init.lua",
        )?;
        assert_eq!(
            runtime.user_commands(),
            vec![("My: Hide Sidebar".to_string(), "Hide it".to_string())]
        );
        assert!(runtime.run_user_command("My: Hide Sidebar")?);
        assert!(matches!(
            runtime.take_commands().as_slice(),
            [EditorCommand::SetSidebarVisible(false)]
        ));
        assert!(!runtime.run_user_command("Nope")?);
        Ok(())
    }

    #[test]
    fn test_commands_register_again_replaces() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.commands.register("X", function() end)
               pinel.commands.register("X", function() end, "second")"#,
            "init.lua",
        )?;
        assert_eq!(
            runtime.user_commands(),
            vec![("X".to_string(), "second".to_string())]
        );
        Ok(())
    }

    #[test]
    fn test_commands_register_rejects_builtin_name() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        let err = runtime
            .run(
                r#"pinel.commands.register("Save File", function() end)"#,
                "init.lua",
            )
            .err()
            .unwrap_or_default();
        assert!(err.contains("is a built-in command"), "{err}");
        Ok(())
    }

    #[test]
    fn test_commands_run_queues_builtin_and_registered() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.commands.register("Mine", function() end)
               pinel.commands.run("Toggle Terminal")
               pinel.commands.run("Mine")"#,
            "init.lua",
        )?;
        let commands = runtime.take_commands();
        assert!(matches!(commands.as_slice(),
            [EditorCommand::RunCommand(a), EditorCommand::RunCommand(b)] if a == "Toggle Terminal" && b == "Mine"));
        let err = runtime
            .run(r#"pinel.commands.run("Mien")"#, "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("did you mean \"Mine\"?"), "{err}");
        Ok(())
    }

    #[test]
    fn test_keymap_can_bind_registered_command() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.commands.register("Mine", function() end)
               pinel.keymap.set("ctrl+m", "Mine")"#,
            "init.lua",
        )?;
        assert_eq!(
            runtime.run_binding(0)?,
            BindingOutcome::RunCommand("Mine".into())
        );
        Ok(())
    }

    #[test]
    fn test_keymap_set_command_and_function() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.keymap.set("ctrl+alt+t", "Toggle Terminal")
               pinel.keymap.set("f5", function() pinel.ui.show_sidebar(false) end)"#,
            "init.lua",
        )?;
        let keymap = runtime.user_keymap();
        assert_eq!(keymap.bindings.len(), 2);
        assert_eq!(
            runtime.run_binding(0)?,
            BindingOutcome::RunCommand("Toggle Terminal".into())
        );
        assert_eq!(runtime.run_binding(1)?, BindingOutcome::Ran);
        assert!(matches!(
            runtime.take_commands().as_slice(),
            [EditorCommand::SetSidebarVisible(false)]
        ));
        Ok(())
    }

    #[test]
    fn test_keymap_del_disables_and_removes() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            r#"pinel.keymap.set("cmd+w", "Save File") pinel.keymap.del("cmd+w")"#,
            "init.lua",
        )?;
        let keymap = runtime.user_keymap();
        assert!(keymap.bindings.is_empty());
        assert_eq!(keymap.disabled, vec![KeyChord::parse("cmd+w")?]);
        Ok(())
    }

    #[test]
    fn test_keymap_errors_point_at_the_line() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        let err = runtime
            .run("\npinel.keymap.set('ctrl+k', 'Toggle Termnal')", "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.starts_with("init.lua:2:"), "{err}");
        assert!(err.contains("did you mean \"Toggle Terminal\"?"), "{err}");

        let err = runtime
            .run("pinel.keymap.set('j', 'Save File')", "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("doesn't block typing"), "{err}");

        let err = runtime
            .run("pinel.keymap.set('ctrl+k', 42)", "init.lua")
            .err()
            .unwrap_or_default();
        assert!(err.contains("needs a command name or a function"), "{err}");
        Ok(())
    }

    #[test]
    fn test_keymap_lua_error_is_reported() -> Result<(), String> {
        let runtime = ScriptRuntime::new()?;
        runtime.run(
            "pinel.keymap.set('f6', function() error('nope') end)",
            "init.lua",
        )?;
        let err = runtime.run_binding(0).err().unwrap_or_default();
        assert!(err.contains("init.lua:1: nope"), "{err}");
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
        let load = load_script_from(path, Vec::new());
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
