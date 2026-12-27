//! Application state and UI composition for Pinel.
//!
//! This module defines [`App`] and splits its behavior into focused submodules:
//! event updates, subscriptions, commands, and view builders.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use frostmark::MarkState;
use iced::{
    keyboard::Modifiers,
    widget::{button, column, container, markdown, mouse_area, row, scrollable, stack},
    window, Background, Color, Element, Length, Subscription,
};
use iced_code_editor::{CodeEditor, Message as EditorMessage};
use iced_term::Terminal as IcedTerminal;

use crate::{
    autocomplete::engine::Autocomplete,
    config::preferences::{self as prefs, EditorPreferences},
    features::{
        command_input::CommandInput, command_palette::CommandPalette, file_tree::FileTree,
        find_replace::FindReplace, fuzzy_finder::FuzzyFinder, terminal::Terminal,
        updater::UpdateInfo,
    },
    message::Message,
    scripting::{self, EditorCommand},
    theme::*,
    ui::{
        activity_panel_separator_style, editor_container_style, empty_editor,
        file_finder_item_style, file_finder_panel_style, search_input_style, search_panel_style,
        sidebar_editor_separator_style, status_bar_style, tab_button_style, tab_close_button_style,
        tree_button_style, view_sidebar,
    },
    wakatime::{self, WakaTimeConfig},
};

mod commands;
pub(crate) mod disk_sync;
mod lifecycle;
mod remote;
mod subscription;
mod update;
mod updates;
mod view_commit;
mod view_editor;
mod view_finders;
mod view_integrations;
mod view_overlays;
mod view_providers;
mod view_root;
mod view_settings;
mod view_tabs;

#[allow(clippy::large_enum_variant)]
pub enum TabKind {
    Editor {
        code_editor: CodeEditor,
        buffer: crate::features::editor_buffer::EditorBuffer,
    },
    /// Read-only Markdown page, used for installed-release notes.
    Preview {
        md_items: Vec<markdown::Item>,
    },
    Image {
        handle: iced::widget::image::Handle,
    },
    #[cfg(feature = "video")]
    Video {
        player: iced_video_player::Video,
    },
    Audio {
        file_path: std::path::PathBuf,
        sink: std::sync::Arc<std::sync::Mutex<Option<rodio::Sink>>>,
        stream: std::rc::Rc<(rodio::OutputStream, rodio::OutputStreamHandle)>,
        playing: bool,
        duration_secs: f32,
        position_secs: f32,
    },
    /// One commit's diff, opened from the git graph. Its details come from
    /// `App::git_commit_details`.
    Commit {
        hash: String,
        /// `None` until `git show` answers.
        diff: Option<Vec<crate::features::git_diff::FileDiff>>,
        /// Files folded away, by index into `diff`.
        collapsed: std::collections::HashSet<usize>,
        /// Whether the next commit clicked in the graph replaces this tab.
        preview: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    // there really are only two options for the active panel as of now
    // might be more with the lazygit integration
    Editor,
    Terminal,
}

impl std::fmt::Debug for TabKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TabKind::Editor { .. } => f.debug_struct("Editor").finish_non_exhaustive(),
            TabKind::Preview { .. } => f.debug_struct("Preview").finish_non_exhaustive(),
            TabKind::Image { .. } => f.debug_struct("Image").finish_non_exhaustive(),
            #[cfg(feature = "video")]
            TabKind::Video { .. } => f.debug_struct("Video").finish_non_exhaustive(),
            TabKind::Audio { .. } => f.debug_struct("Audio").finish_non_exhaustive(),
            TabKind::Commit { .. } => f.debug_struct("Commit").finish_non_exhaustive(),
        }
    }
}

/// Stable identity for an open tab, so async results find their tab even
/// after tabs are moved, closed, or renamed
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(u64);

impl TabId {
    /// returns an id no other tab in this process has used
    pub fn next() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }
}

#[derive(Debug)]
pub struct Tab {
    pub id: TabId,
    pub path: PathBuf,
    pub name: String,
    pub kind: TabKind,
    pub autosave_requested_at: Option<Instant>,
    pub autosave_in_flight: bool,
    pub plugin_edited: bool,
    pub disk_mtime: Option<std::time::SystemTime>,
    pub disk_conflict: disk_sync::DiskConflict,
}

#[derive(Debug, Clone)]
pub struct StartupRemote {
    pub target: String,
    pub folder: Option<PathBuf>,
}

pub struct MarkdownPreviewPane {
    pub source_path: PathBuf,
    pub state: MarkState,
}

/// Whether a toast reports a success or a problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationKind {
    /// Something finished as expected, e.g. "Preferences saved".
    Success,
    /// Something went wrong and the user should know about it.
    Error,
    /// Neutral information, e.g. from `pinel.ui.notify`.
    Info,
}

/// toast notification metadata.
#[derive(Debug, Clone)]
// `shown_at` is kept for a future auto-dismiss; nothing reads it yet.
#[allow(dead_code)]
pub struct Notification {
    pub message: String,
    pub kind: NotificationKind,
    pub shown_at: Instant,
}

impl Notification {
    /// A success toast showing `message`.
    pub fn success(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: NotificationKind::Success,
            shown_at: Instant::now(),
        }
    }

    /// A neutral toast showing `message`.
    pub fn info(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: NotificationKind::Info,
            shown_at: Instant::now(),
        }
    }

    /// An error toast showing `message`.
    pub fn error(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            kind: NotificationKind::Error,
            shown_at: Instant::now(),
        }
    }
}

#[derive(Debug, Clone)]
struct PendingHoverRequest {
    path: PathBuf,
    position: iced_code_editor::LspPosition,
    anchor_point: iced::Point,
    started_at: Instant,
    requested: bool,
}

const HOVER_TRIGGER_DELAY: Duration = Duration::from_secs(2);
/// Quiet time after an edit or tab switch before the outline is re-requested.
const SYMBOL_REFRESH_DELAY: Duration = Duration::from_millis(400);
/// Wait before asking again when a server answers with an empty outline,
/// which usually means it is still starting up.
const SYMBOL_RETRY_DELAY: Duration = Duration::from_secs(2);
/// Empty outline replies tolerated in a row before an empty outline is accepted.
const SYMBOL_MAX_EMPTY_REPLIES: u8 = 3;
/// How long the cursor rests on a commit before its card opens.
const GIT_CARD_OPEN_DELAY: Duration = Duration::from_millis(300);
/// How long the card stays after the cursor leaves the row and the card.
const GIT_CARD_CLOSE_DELAY: Duration = Duration::from_millis(150);
/// How long the WakaTime key's copy button reads "Copied".
const WAKATIME_COPIED_FLASH: Duration = Duration::from_millis(1500);
/// How long the window size must stay still before it is written to disk.
const WINDOW_SIZE_SAVE_DELAY: Duration = Duration::from_millis(500);
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// The commit card shown beside the git graph.
struct GitCard {
    hash: String,
    /// Where the cursor was when the card opened, in window coordinates.
    anchor: iced::Point,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivePanel {
    Files,
    Git,
    Chat,
}

pub struct App {
    tabs: Vec<Tab>,
    active_tab: Option<usize>,

    cursor_line: usize,
    cursor_col: usize,

    file_tree: Option<FileTree>,

    remote: Option<crate::features::remote::RemoteWorkspace>,
    remote_picker: crate::features::remote::RemotePicker,
    recent_remotes: Vec<crate::config::recent_remotes::RecentRemote>,
    remote_menu_open: bool,

    sidebar_visible: bool,
    sidebar_width: f32,
    chat_width: f32,

    resizing_sidebar: bool,
    resize_start_x: Option<f32>,
    resize_start_width: f32,

    search_visible: bool,
    search_query: String,
    search_results: Vec<crate::features::search::SearchResult>,
    search_input_id: iced::widget::Id,

    file_finder_visible: bool,
    file_finder_query: String,
    file_finder_results: Vec<(i64, String, PathBuf)>,
    file_finder_selected: usize,

    all_workspace_files: Vec<(String, PathBuf)>,
    /// Bumped each time a background workspace index starts; results tagged
    /// with an older generation are stale and dropped.
    workspace_index_generation: u64,
    recent_files: Vec<PathBuf>,
    /// Folders opened before, most recent first, offered on the empty-editor
    /// screen. Saved to disk each time a folder is opened.
    recent_folders: Vec<PathBuf>,

    file_finder_input_id: iced::widget::Id,
    fuzzy_finder: FuzzyFinder,

    command_palette: CommandPalette,
    command_palette_selected: usize,
    command_palette_input_id: iced::widget::Id,

    markdown_preview: Option<MarkdownPreviewPane>,

    terminal: Terminal,
    terminal_pane: Option<IcedTerminal>,
    terminal_open: bool,
    terminal_panel_height: f32,
    focused_pane: FocusPane,

    find_replace: FindReplace,
    find_input_id: iced::widget::Id,
    replace_input_id: iced::widget::Id,

    command_input: CommandInput,
    command_input_id: iced::widget::Id,

    active_panel: ActivePanel,
    git_changes: Vec<crate::features::git::FileChange>,
    git_tab_changes: HashMap<PathBuf, crate::features::git::ChangeKind>,
    git_history: Vec<crate::features::git::Commit>,
    git_graph: Vec<crate::features::git_graph::GraphRow>,
    git_graph_builder: crate::features::git_graph::GraphBuilder,
    git_history_exhausted: bool,
    git_history_generation: u64,
    git_history_page_loading: bool,
    git_scroll_offset: f32,
    git_show_all_changes: bool,
    git_status_guard: crate::features::git::RefreshGuard,
    git_history_guard: crate::features::git::RefreshGuard,
    /// The open folder's branch, or short hash when `HEAD` is detached, for
    /// the status bar. `None` with no folder open or outside a repository.
    git_branch: Option<String>,
    /// Bumped when a branch read starts and when a different folder opens,
    /// so a read that finishes for an older request is dropped.
    git_branch_generation: u64,
    /// Keeps a second branch read from starting while one is running.
    git_branch_guard: crate::features::git::RefreshGuard,
    git_viewport_h: f32,
    /// Full details of commits the cursor has rested on. A commit never
    /// changes, so entries are kept for the life of the app.
    git_commit_details: HashMap<String, crate::features::git_commit::CommitDetail>,
    git_detail_loading: std::collections::HashSet<String>,
    git_hover_hash: Option<String>,
    git_card: Option<GitCard>,
    git_card_hovered: bool,
    /// Bumped on every hover change, so a stale open or close timer is ignored.
    git_hover_token: u64,
    /// Bumped on every resize, so only the last resize's save timer writes.
    window_size_save_token: u64,
    /// The window size changed and has not been written to disk yet.
    window_size_dirty: bool,
    preview_tab_pressed_at: Option<Instant>,

    chat_sessions: Vec<crate::features::chat::ChatSession>,
    chat_markdown: crate::ui::chat_panel::ChatMarkdown,
    active_chat_session: Option<String>,
    chat_model_picker_open: bool,
    /// Which provider's models are shown in the open picker's right-hand
    /// list. Separate from the active session's provider so browsing
    /// doesn't commit anything until a model is actually picked.
    chat_picker_provider: Option<String>,
    chat_model_search: String,
    chat_input: String,
    chat_in_flight: Option<(String, iced::task::Handle)>,
    chat_rename_target: Option<String>,
    chat_rename_input: String,
    chat_rename_input_id: iced::widget::Id,

    provider_credentials: Vec<crate::config::provider_store::ProviderCredential>,
    provider_model_state: HashMap<String, crate::features::ai_client::ModelFetchState>,
    providers_selected: String,
    providers_key_input: String,
    providers_key_visible: bool,
    providers_sign_in_pending: Option<String>,

    last_cursor_position: iced::Point,
    context_menu: Option<crate::features::file_tree::ContextMenuTarget>,
    rename_target: Option<(std::path::PathBuf, bool)>,
    rename_input: String,
    rename_input_id: iced::widget::Id,

    activity_state: crate::features::activity_state::ActiveFileState,

    discord_rpc_client: Option<crate::discord_rpc::DiscordRpcClient>,
    discord_rpc_last_sent: Option<(Option<std::path::PathBuf>, Option<String>)>,

    last_persisted_session: Option<crate::config::session::SessionState>,
    /// False for windows that must not overwrite the saved session.
    persist_session: bool,

    pending_active_tab_path: Option<std::path::PathBuf>,
    pending_cursor_restores: std::collections::HashMap<std::path::PathBuf, (usize, usize)>,
    /// Definition target waiting for its file to finish opening.
    pending_definition_jump: Option<(std::path::PathBuf, iced_code_editor::LspPosition)>,

    closed_tabs: VecDeque<(std::path::PathBuf, (usize, usize))>,

    startup_page_open: bool,
    startup_vim_mode: bool,
    startup_run_on_startup: bool,
    startup_selected_theme: String,

    settings_open: bool,
    settings_section: String,
    editor_preferences: EditorPreferences,
    active_theme_name: String,
    theme_dropdown_open: bool,
    /// Theme names for the Settings picker, refreshed when it opens.
    theme_names: Vec<String>,
    /// Theme files as last seen, to notice saves (see `reload_theme_if_changed`).
    theme_files_fingerprint: crate::config::theme_manager::ThemeFilesFingerprint,
    /// Message of the last theme reload problem shown, so a clean reload can
    /// clear it.
    last_theme_problem: Option<String>,
    /// The operating system's appearance, once known.
    system_appearance: Option<iced::theme::Mode>,
    /// Lua runtimes kept for the session: the user's `init.lua` first, then
    /// each enabled plugin.
    script_hosts: Vec<ScriptHost>,
    /// For each published keymap binding: (host index, binding index).
    keymap_targets: Vec<(usize, usize)>,
    /// Plugins found on disk and whether each loaded, for Settings.
    plugin_listing: Vec<(
        crate::config::plugins::PluginInfo,
        crate::config::plugins::PluginStatus,
    )>,
    /// What scripts asked for, in order, carried out by `take_script_tasks`.
    pending_script_actions: Vec<ScriptAction>,
    /// How many more `pinel.commands.run` calls the current user action may
    /// make, so a command that runs itself can't loop forever.
    script_run_budget: u32,
    /// When `script_run_budget` was last refilled. It refills after a second,
    /// so loops through event handlers stop but normal use never runs out.
    script_run_budget_reset_at: Instant,
    /// `pinel.on` events waiting to be sent to handlers after this message.
    pending_events: Vec<(&'static str, scripting::EventPayload)>,
    /// State when events were last worked out, so changes made between
    /// messages (including by handlers) aren't missed.
    last_event_snapshot: Option<EventSnapshot>,
    /// Options `init.lua` set with `pinel.opt`, kept out of preferences.lua.
    script_option_overrides: Vec<crate::config::preferences::ScriptOverride>,

    wakatime: WakaTimeConfig,
    wakatime_key_visible: bool,
    wakatime_key_copied: bool,
    wakatime_copy_token: u64,
    last_wakatime_entity: Option<String>,
    last_wakatime_sent_at: Option<Instant>,

    notification: Option<Notification>,
    update_banner: Option<UpdateInfo>,
    update_state: crate::features::updater::UpdateState,
    update_check_in_flight: bool,
    update_status: String,
    startup_ready: bool,
    release_notes_in_flight: bool,
    release_notes_manual: bool,

    lsp: crate::features::lsp::LspManager,
    lsp_diagnostics: HashMap<PathBuf, Vec<crate::features::lsp::InlineDiagnostic>>,
    lsp_overlay: iced_code_editor::LspOverlayState,
    lsp_enabled: bool,
    lsp_server_keys: HashMap<PathBuf, &'static str>,
    pending_hover_request: Option<PendingHoverRequest>,
    /// Outline of each open document, keyed by LSP document URI.
    document_symbols: HashMap<String, Vec<iced_code_editor::LspSymbol>>,
    /// When the active document's outline should next be requested.
    symbols_refresh_at: Option<Instant>,
    /// Empty outline replies received in a row for the active document.
    symbols_empty_replies: u8,

    pending_sensitive_open: Option<PathBuf>,

    tab_pointer_press: Option<(usize, iced::Point)>,
    tab_drag_index: Option<usize>,
    tab_drag_start_x: f32,
    tab_drag_target: Option<usize>,
    tab_bar_scroll_x: f32,
    tab_hover_index: Option<usize>,

    autocomplete: Autocomplete,
    modifier_state: Modifiers,

    #[cfg(feature = "unstable-comet")]
    developer_logs: VecDeque<(Instant, String)>,
    #[cfg(feature = "unstable-comet")]
    developer_panel_visible: bool,
}

/// Open files, active file and theme, compared before and after each message
/// to raise `pinel.on` events.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct EventSnapshot {
    /// Files open in editor tabs.
    pub files: Vec<PathBuf>,
    /// File in the active tab.
    pub active: Option<PathBuf>,
    /// Active theme name.
    pub theme: String,
}

/// Events implied by going from `before` to `after`: files closed, then
/// opened, then a change of active tab and of theme.
pub(crate) fn diff_events(
    before: &EventSnapshot,
    after: &EventSnapshot,
) -> Vec<(&'static str, scripting::EventPayload)> {
    use scripting::EventPayload;
    let mut events = Vec::new();
    for path in before.files.iter().filter(|p| !after.files.contains(p)) {
        events.push(("buffer_close", EventPayload::buffer(path)));
    }
    for path in after.files.iter().filter(|p| !before.files.contains(p)) {
        events.push(("buffer_open", EventPayload::buffer(path)));
    }
    if before.active != after.active {
        let payload =
            after.active.as_deref().map(EventPayload::buffer).unwrap_or(EventPayload::None);
        events.push(("tab_changed", payload));
    }
    if before.theme != after.theme {
        events.push((
            "theme_changed",
            EventPayload::Theme {
                name: after.theme.clone(),
            },
        ));
    }
    events
}

/// A Lua runtime and whose script it runs.
pub(crate) struct ScriptHost {
    /// `init.lua`, or the plugin's name; prefixes problems it causes.
    pub label: String,
    /// The runtime, kept for the session.
    pub runtime: scripting::ScriptRuntime,
}

/// Something a script asked for that needs the app's update loop.
#[derive(Debug)]
pub(crate) enum ScriptAction {
    /// Run a command by name (`pinel.commands.run`).
    Run(String),
    /// Handle a message (editor edits, opening a file).
    Send(Message),
    SandboxedEdit(Message),
}

/// The editor message that puts `text` in place of the selection: a paste,
/// or a delete when `text` is empty.
fn paste_or_delete(text: String) -> EditorMessage {
    if text.is_empty() {
        EditorMessage::DeleteSelection
    } else {
        EditorMessage::Paste(text)
    }
}

/// How many `pinel.commands.run` calls one user action (a key press, a
/// palette pick, loading `init.lua`) may make in a row.
const SCRIPT_RUN_BUDGET: u32 = 64;

/// Saved theme names that mean "the default theme": empty, `default`, and
/// `Custom (init.lua)`, which older versions saved when `init.lua` set a
/// colour. `init.lua` reapplies its colours at startup anyway.
pub(crate) fn is_default_theme_alias(name: &str) -> bool {
    name.is_empty() || name == "default" || name == "Custom (init.lua)"
}

/// Whether `name` is a theme that comes from an editable file (`theme.lua`
/// or a user theme), rather than a built-in theme or `init.lua` overrides.
pub(crate) fn theme_name_is_file_theme(name: &str) -> bool {
    !crate::theme::BUILTIN_THEMES.contains(&name) && name != "Custom (init.lua)"
}

/// Joins config problems into one toast message, or `None` if there are none.
/// Shows at most five so the toast stays readable.
pub(crate) fn config_problems_message(problems: &[String]) -> Option<String> {
    const MAX_SHOWN: usize = 5;
    if problems.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = problems.iter().take(MAX_SHOWN).cloned().collect();
    if problems.len() > MAX_SHOWN {
        lines.push(format!("…and {} more", problems.len() - MAX_SHOWN));
    }
    Some(lines.join("\n"))
}

impl Default for App {
    fn default() -> Self {
        let editor_preferences = prefs::load_preferences();
        set_appearance(&editor_preferences);

        let mut startup_problems: Vec<String> = Vec::new();
        let active_theme_name = {
            let name = &editor_preferences.theme_name;
            if is_default_theme_alias(name) {
                // 'default' or empty → Pinel Blueberry Dark
                let t = crate::theme::pinel_blueberry_dark_theme();
                crate::theme::set_theme(t);
                "Pinel Blueberry Dark".to_string()
            } else if let Some((t, warnings)) = crate::config::theme_manager::load_named_theme(name)
            {
                // Built-in, user theme from ~/.config/pinel/themes, or theme.lua
                crate::theme::set_theme(t);
                startup_problems.extend(warnings);
                name.clone()
            } else {
                // Unknown theme name (e.g. a deleted user theme) → Blueberry Dark
                startup_problems.push(format!(
                    "theme \"{name}\" wasn't found, so Pinel Blueberry Dark is used instead"
                ));
                let t = crate::theme::builtin_theme("Pinel Blueberry Dark");
                crate::theme::set_theme(t);
                "Pinel Blueberry Dark".to_string()
            }
        };

        let mut app = Self {
            tabs: Vec::new(),
            active_tab: None,
            cursor_line: 1,
            cursor_col: 1,
            file_tree: None,
            remote: None,
            remote_picker: crate::features::remote::RemotePicker::default(),
            recent_remotes: crate::config::recent_remotes::load(),
            remote_menu_open: false,
            sidebar_visible: true,
            sidebar_width: editor_preferences.sidebar_width,
            chat_width: editor_preferences.chat_width,
            resizing_sidebar: false,
            resize_start_x: None,
            resize_start_width: SIDEBAR_DEFAULT_WIDTH,
            search_visible: false,
            search_query: String::new(),
            search_results: Vec::new(),
            search_input_id: iced::widget::Id::unique(),
            file_finder_visible: false,
            file_finder_query: String::new(),
            file_finder_results: Vec::new(),
            file_finder_selected: 0,
            all_workspace_files: Vec::new(),
            workspace_index_generation: 0, // no index started yet
            recent_files: Vec::new(),
            // Folders since moved or deleted would only fail to open.
            recent_folders: crate::config::recent_folders::load()
                .into_iter()
                .filter(|path| path.is_dir())
                .collect(),
            file_finder_input_id: iced::widget::Id::unique(),
            fuzzy_finder: FuzzyFinder::default(),

            command_palette: CommandPalette::default(),
            command_palette_selected: 0,
            command_palette_input_id: iced::widget::Id::unique(),

            markdown_preview: None,

            terminal: Terminal::default(),
            terminal_pane: {
                let shell = if cfg!(target_os = "windows") {
                    std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string())
                } else {
                    std::env::var("SHELL").unwrap_or_else(|_| "/bin/bash".to_string())
                };

                let settings = iced_term::settings::Settings {
                    font: editor_preferences.terminal_font(),
                    backend: iced_term::settings::BackendSettings {
                        program: shell,
                        ..Default::default()
                    },
                    ..Default::default()
                };

                match IcedTerminal::new(0, settings) {
                    Ok(term) => Some(term),
                    Err(err) => {
                        eprintln!("Failed to initialize embedded terminal: {err}");
                        None
                    },
                }
            },
            terminal_open: false,
            terminal_panel_height: 240.0,
            focused_pane: FocusPane::Editor,

            find_replace: FindReplace::default(),
            find_input_id: iced::widget::Id::unique(),
            replace_input_id: iced::widget::Id::unique(),

            command_input: CommandInput::default(),
            command_input_id: iced::widget::Id::unique(),

            active_panel: ActivePanel::Files,
            git_changes: Vec::new(),
            git_tab_changes: HashMap::new(),
            git_history: Vec::new(),
            git_graph: Vec::new(),
            git_graph_builder: crate::features::git_graph::GraphBuilder::default(),
            git_history_exhausted: false,
            git_history_generation: 0,
            git_history_page_loading: false,
            git_scroll_offset: 0.0,
            git_show_all_changes: false,
            git_status_guard: crate::features::git::RefreshGuard::default(),
            git_history_guard: crate::features::git::RefreshGuard::default(),
            git_branch: None,
            git_branch_generation: 0,
            git_branch_guard: crate::features::git::RefreshGuard::default(),
            // generous until the first scroll event reports the real height
            git_viewport_h: 1200.0,
            git_commit_details: HashMap::new(),
            git_detail_loading: std::collections::HashSet::new(),
            git_hover_hash: None,
            git_card: None,
            git_card_hovered: false,
            git_hover_token: 0,
            window_size_save_token: 0,
            window_size_dirty: false,
            preview_tab_pressed_at: None,

            chat_sessions: crate::config::chat_store::load_sessions(None),
            chat_markdown: crate::ui::chat_panel::ChatMarkdown::default(),
            active_chat_session: None,
            chat_model_picker_open: false,
            chat_picker_provider: None,
            chat_model_search: String::new(),
            chat_input: String::new(),
            chat_in_flight: None,
            chat_rename_target: None,
            chat_rename_input: String::new(),
            chat_rename_input_id: iced::widget::Id::unique(),

            provider_credentials: crate::config::provider_store::load(),
            provider_model_state: HashMap::new(),
            providers_selected: crate::features::chat_providers::PROVIDERS[0].id.to_string(),
            providers_key_input: String::new(),
            providers_key_visible: false,
            providers_sign_in_pending: None,

            last_cursor_position: iced::Point::ORIGIN,
            context_menu: None,
            rename_target: None,
            rename_input: String::new(),
            rename_input_id: iced::widget::Id::unique(),
            activity_state: crate::features::activity_state::ActiveFileState::empty(),
            discord_rpc_client: None,
            discord_rpc_last_sent: None,
            last_persisted_session: None,
            persist_session: true,

            pending_active_tab_path: None,
            pending_cursor_restores: std::collections::HashMap::new(),
            pending_definition_jump: None,
            closed_tabs: VecDeque::new(),

            startup_page_open: editor_preferences.first_launch,
            startup_vim_mode: false,
            startup_run_on_startup: true,
            startup_selected_theme: editor_preferences.theme_name.clone(),

            settings_open: false,
            settings_section: "general".to_string(),

            editor_preferences,
            active_theme_name,
            theme_dropdown_open: false,
            theme_names: crate::config::theme_manager::available_theme_names().0,
            theme_files_fingerprint: crate::config::theme_manager::theme_files_fingerprint(),
            last_theme_problem: None,
            system_appearance: None,
            script_hosts: Vec::new(),
            keymap_targets: Vec::new(),
            plugin_listing: Vec::new(),
            pending_script_actions: Vec::new(),
            script_run_budget: SCRIPT_RUN_BUDGET,
            script_run_budget_reset_at: Instant::now(),
            pending_events: Vec::new(),
            last_event_snapshot: None,
            script_option_overrides: Vec::new(),

            wakatime: wakatime::load(),
            wakatime_key_visible: false,
            wakatime_key_copied: false,
            wakatime_copy_token: 0,
            last_wakatime_entity: None,
            last_wakatime_sent_at: None,

            notification: None,
            update_banner: None,
            update_state: crate::features::updater::UpdateState::load(),
            update_check_in_flight: false,
            update_status: String::new(),
            startup_ready: false,
            release_notes_in_flight: false,
            release_notes_manual: false,

            lsp: crate::features::lsp::LspManager::new(),
            lsp_diagnostics: HashMap::new(),
            lsp_overlay: iced_code_editor::LspOverlayState::new(),
            lsp_enabled: true,
            lsp_server_keys: HashMap::new(),

            pending_hover_request: None,
            document_symbols: HashMap::new(),
            symbols_refresh_at: None,
            symbols_empty_replies: 0,
            pending_sensitive_open: None,

            tab_pointer_press: None,
            tab_drag_index: None,
            tab_drag_start_x: 0.0,
            tab_drag_target: None,
            tab_bar_scroll_x: 0.0,
            tab_hover_index: None,

            autocomplete: Autocomplete::new(),
            modifier_state: Modifiers::default(),
            #[cfg(feature = "unstable-comet")]
            developer_logs: VecDeque::new(),
            #[cfg(feature = "unstable-comet")]
            developer_panel_visible: false,
        };

        startup_problems.extend(app.run_init_script());

        if let Some(message) = config_problems_message(&startup_problems) {
            app.notification = Some(Notification::error(message));
        }

        app
    }
}

impl App {
    #[cfg(feature = "unstable-comet")]
    fn push_developer_log(&mut self, message: String) {
        let now = Instant::now();
        self.developer_logs.push_back((now, message));
        if self.developer_logs.len() > 1000 {
            self.developer_logs.pop_front();
        }
    }

    #[cfg(feature = "unstable-comet")]
    pub fn dev_log(&mut self, message: String) {
        if self.editor_preferences.developer_mode {
            self.push_developer_log(message);
        }
    }

    #[cfg(not(feature = "unstable-comet"))]
    pub fn dev_log(&mut self, _message: String) {}

    pub fn title(&self) -> String {
        let Some(remote) = &self.remote else {
            return String::from("Pinel");
        };
        let name = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.name.clone())
            .or_else(|| {
                let tree = self.file_tree.as_ref()?;
                Some(tree.root.file_name()?.to_string_lossy().into_owned())
            });
        crate::features::remote::describe(&remote.target, name.as_deref())
    }

    /// The iced theme for the active Pinel palette, which also sets the
    /// window's light or dark title bar.
    pub fn iced_theme(&self) -> iced::Theme {
        crate::theme::iced_theme(&crate::theme::theme())
    }

    /// Additional zoom applied on top of the operating system display scale.
    pub fn ui_scale(&self) -> f32 {
        self.editor_preferences.ui_scale
    }

    fn apply_typography_to_tabs(&mut self) {
        let font = self.editor_preferences.code_font();
        let size = self.editor_preferences.editor_font_size;
        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_font(font);
                apply_code_metrics(code_editor, size, self.editor_preferences.code_line_height);
            }
        }
        if let Some(terminal) = &mut self.terminal_pane {
            terminal.handle(iced_term::Command::ChangeFont(
                self.editor_preferences.terminal_font(),
            ));
        }
    }

    /// Width of the active sidebar, with a separate conversation width.
    fn active_panel_width(&self) -> f32 {
        if self.active_panel == ActivePanel::Chat {
            self.chat_width
        } else {
            self.sidebar_width
        }
    }

    fn set_active_panel_width(&mut self, width: f32) {
        if self.active_panel == ActivePanel::Chat {
            self.chat_width = width.clamp(320.0, 640.0);
            self.editor_preferences.chat_width = self.chat_width;
        } else {
            self.sidebar_width = width.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
            self.editor_preferences.sidebar_width = self.sidebar_width;
        }
    }

    pub(super) fn configured_code_editor(&self, content: &str, syntax: &str) -> CodeEditor {
        let mut editor = iced_code_editor::CodeEditor::new(content, syntax);
        apply_editor_theme(&mut editor, &theme());
        editor.set_font(self.editor_preferences.code_font());

        editor.set_search_replace_enabled(false);
        // Pinel draws its own themed palette (Cmd/Ctrl+Shift+P); stop the
        // editor's built-in one from opening alongside it.
        editor.set_command_palette_enabled(false);
        editor.set_line_numbers_enabled(true);
        editor.set_wrap_enabled(false);
        apply_code_metrics(
            &mut editor,
            self.editor_preferences.editor_font_size,
            self.editor_preferences.code_line_height,
        );

        // iced-code-editor builtin indentation
        let indent_style = if self.editor_preferences.use_spaces {
            iced_code_editor::IndentStyle::Spaces(self.editor_preferences.tab_size.clamp(1, 8) as u8)
        } else {
            iced_code_editor::IndentStyle::Tab
        };
        editor.set_indent_style(indent_style);
        editor.set_auto_indent_enabled(self.editor_preferences.auto_indent_enabled);
        editor.set_show_whitespace(self.editor_preferences.show_whitespace);
        editor.set_line_number_width(self.editor_preferences.line_number_width);
        editor.set_vim_enabled(self.editor_preferences.vim_mode_enabled);
        // The app's status bar shows the mode, pending keys and command line.
        editor.set_vim_status_line_visible(false);

        editor
    }

    /// Whether the active theme comes from a file the user can edit:
    /// `theme.lua` or a user theme. Those get reloaded when saved.
    pub(super) fn active_theme_is_file_theme(&self) -> bool {
        theme_name_is_file_theme(&self.active_theme_name)
    }

    /// Reloads the active theme if a theme file changed since last checked.
    ///
    /// A file that fails to run keeps the previous theme and shows the error;
    /// a clean reload clears the error shown by the previous attempt.
    pub(super) fn reload_theme_if_changed(&mut self) {
        let fingerprint = crate::config::theme_manager::theme_files_fingerprint();
        if fingerprint == self.theme_files_fingerprint {
            return;
        }
        self.theme_files_fingerprint = fingerprint;
        if !self.active_theme_is_file_theme() {
            return;
        }

        let Some(loaded) =
            crate::config::theme_manager::load_named_theme_checked(&self.active_theme_name)
        else {
            self.show_theme_problem(vec![format!(
                "theme \"{}\" is gone; keeping the current colours",
                self.active_theme_name
            )]);
            return;
        };

        if !loaded.broken {
            crate::theme::set_theme(loaded.colors);
            self.apply_editor_theme_to_tabs();
        }
        if loaded.warnings.is_empty() {
            if self.last_theme_problem.is_some()
                && self.notification.as_ref().map(|n| &n.message)
                    == self.last_theme_problem.as_ref()
            {
                self.notification = None;
            }
            self.last_theme_problem = None;
        } else {
            self.show_theme_problem(loaded.warnings);
        }
    }

    fn show_theme_problem(&mut self, problems: Vec<String>) {
        if let Some(message) = config_problems_message(&problems) {
            self.last_theme_problem = Some(message.clone());
            self.notification = Some(Notification::error(message));
        }
    }

    /// Runs `init.lua` in a new Lua runtime, replacing any previous one, and
    /// applies the commands it queued. Returns problems to show the user.
    pub(super) fn run_init_script(&mut self) -> Vec<String> {
        let mut problems = Vec::new();
        self.reset_script_run_budget();
        let startup_script = scripting::load_startup_script(&self.editor_preferences);
        // Only the unstable-comet developer log reads these.
        #[cfg(not(feature = "unstable-comet"))]
        let _ = (&startup_script.path, &startup_script.source);

        #[cfg(feature = "unstable-comet")]
        {
            self.push_developer_log(format!(
                "startup lua path: {}",
                startup_script.path.display()
            ));
            match &startup_script.source {
                Some(source) => {
                    self.push_developer_log("startup lua source begin".to_string());
                    for line in source.lines() {
                        self.push_developer_log(format!("lua> {line}"));
                    }
                    self.push_developer_log("startup lua source end".to_string());
                },
                None => self.push_developer_log("startup lua source not found".to_string()),
            }
            if let Some(error) = &startup_script.error {
                self.push_developer_log(format!("startup lua error: {error}"));
            }
        }

        // Then every enabled plugin, each in its own sandboxed runtime.
        use crate::config::plugins::{self, PluginStatus};
        let mut loads = vec![("init.lua".to_string(), startup_script)];
        let settings = plugins::load_plugin_settings();
        let mut listing = Vec::new();
        for info in plugins::discover_plugins() {
            let status =
                plugins::plugin_status(&info, &settings, crate::features::updater::CURRENT_VERSION);
            if status == PluginStatus::Enabled {
                let load = scripting::load_plugin(
                    &info.dir,
                    &info.id,
                    &info.permissions,
                    &self.editor_preferences,
                );
                loads.push((info.name.clone(), load));
            } else if let PluginStatus::NeedsApproval(missing) = &status {
                let names: Vec<&str> = missing.iter().map(scripting::Permission::name).collect();
                problems.push(format!(
                    "{}: not loaded; it now asks for {} (approve it in Settings › Plugins)",
                    info.name,
                    names.join(", ")
                ));
            }
            listing.push((info, status));
        }
        self.plugin_listing = listing;

        self.script_hosts.clear();
        for (label, load) in loads {
            if let Some(error) = &load.error {
                problems.push(error.clone());
            }
            let trust = load.runtime.as_ref().map_or(
                scripting::ScriptTrust::NONE,
                scripting::ScriptRuntime::trust,
            );
            for command in load.commands {
                #[cfg(feature = "unstable-comet")]
                self.push_developer_log(format!("startup lua command: {:?}", command));
                if let Err(err) = self.apply_editor_command(command, trust) {
                    problems.push(format!("{label}: {err}"));
                }
            }
            if let Some(runtime) = load.runtime {
                self.script_hosts.push(ScriptHost { label, runtime });
            }
        }
        self.publish_script_registrations();
        problems
    }

    /// Re-reads the plugins folder for Settings, without loading anything.
    pub(super) fn refresh_plugin_listing(&mut self) {
        use crate::config::plugins;
        let settings = plugins::load_plugin_settings();
        self.plugin_listing = plugins::discover_plugins()
            .into_iter()
            .map(|info| {
                let status = plugins::plugin_status(
                    &info,
                    &settings,
                    crate::features::updater::CURRENT_VERSION,
                );
                (info, status)
            })
            .collect();
    }

    /// Enables plugin `id` (approving the permissions it asks for) or
    /// disables it, then reloads config so the change applies now.
    pub(super) fn toggle_plugin(&mut self, id: &str) -> iced::Task<Message> {
        use crate::config::plugins::{self, PluginStatus};
        self.refresh_plugin_listing();
        let Some((info, status)) =
            self.plugin_listing.iter().find(|(info, _)| info.id == id).cloned()
        else {
            return iced::Task::none();
        };
        let mut settings = plugins::load_plugin_settings();
        let enabling = !matches!(status, PluginStatus::Enabled);
        if enabling {
            settings.enable(&info);
        } else {
            settings.disable(id);
        }
        if let Err(err) = plugins::save_plugin_settings(&settings) {
            self.notification = Some(Notification::error(format!(
                "couldn't save plugins.json: {err}"
            )));
            return iced::Task::none();
        }
        let task = self.reload_config();
        if self.notification.as_ref().is_some_and(|n| n.kind == NotificationKind::Success) {
            let verb = if enabling {
                "enabled"
            } else {
                "disabled"
            };
            self.notification = Some(Notification::success(format!("{} {verb}", info.name)));
        }
        task
    }

    /// Gives the command palette and keyboard every command and keymap the
    /// script hosts registered.
    fn publish_script_registrations(&mut self) {
        let mut commands = Vec::new();
        let mut keymap = scripting::keymap::UserKeymap::default();
        self.keymap_targets.clear();
        for (host_index, host) in self.script_hosts.iter().enumerate() {
            commands.extend(
                host.runtime.user_commands().into_iter().map(|(name, description)| {
                    crate::features::command_palette::Command { name, description }
                }),
            );
            let host_keymap = host.runtime.user_keymap();
            for (chord, local) in host_keymap.bindings {
                keymap.bindings.push((chord, self.keymap_targets.len()));
                self.keymap_targets.push((host_index, local));
            }
            for chord in host_keymap.disabled {
                if !keymap.disabled.contains(&chord) {
                    keymap.disabled.push(chord);
                }
            }
        }
        self.command_palette.set_user_commands(commands);
        scripting::keymap::publish(keymap);
    }

    /// Runs the `pinel.keymap` binding at `index`: a command, or a Lua
    /// function whose queued commands are then applied.
    pub(super) fn run_keymap_binding(&mut self, index: usize) -> iced::Task<Message> {
        self.reset_script_run_budget();
        self.refresh_script_buffer();
        let Some(&(host, local)) = self.keymap_targets.get(index) else {
            return iced::Task::none();
        };
        let Some(host) = self.script_hosts.get(host) else {
            return iced::Task::none();
        };
        let outcome = host.runtime.run_binding(local);
        self.finish_script_action(outcome)
    }

    /// Runs what clicking status bar item `id` of script host `host` does.
    pub(super) fn click_status_item(&mut self, host: usize, id: u64) -> iced::Task<Message> {
        self.reset_script_run_budget();
        self.refresh_script_buffer();
        let Some(host) = self.script_hosts.get(host) else {
            return iced::Task::none();
        };
        let outcome = host.runtime.click_status_item(id);
        self.finish_script_action(outcome)
    }

    /// Carries out the result of a keymap binding or status item click:
    /// run the named command, or apply what the Lua function queued.
    fn finish_script_action(
        &mut self,
        outcome: Result<scripting::BindingOutcome, String>,
    ) -> iced::Task<Message> {
        match outcome {
            Ok(scripting::BindingOutcome::RunCommand(name)) => self.execute_palette_command(&name),
            Ok(scripting::BindingOutcome::Ran) => {
                self.apply_queued_script_commands();
                self.take_script_tasks()
            },
            Err(err) => {
                // Anything queued before the error still applies.
                self.apply_queued_script_commands();
                self.notification = Some(Notification::error(err));
                iced::Task::none()
            },
        }
    }

    /// Runs the command registered as `name` with `pinel.commands.register`.
    pub(super) fn run_user_command(&mut self, name: &str) -> iced::Task<Message> {
        self.refresh_script_buffer();
        // The first host that registered `name` runs it.
        let result = self
            .script_hosts
            .iter()
            .map(|host| host.runtime.run_user_command(name))
            .find(|result| !matches!(result, Ok(false)));
        match result {
            Some(Ok(_)) => {
                self.apply_queued_script_commands();
                self.take_script_tasks()
            },
            None => iced::Task::none(),
            Some(Err(err)) => {
                self.apply_queued_script_commands();
                self.notification = Some(Notification::error(err));
                iced::Task::none()
            },
        }
    }

    /// `Ok` if an editor tab is active, for `pinel.buffer` edits.
    fn require_active_editor(&self) -> Result<(), String> {
        match self.active_tab.and_then(|i| self.tabs.get(i)) {
            Some(Tab {
                kind: TabKind::Editor { .. },
                ..
            }) => Ok(()),
            _ => Err("no file is open in the editor".to_string()),
        }
    }

    fn send_to_editor(&mut self, message: EditorMessage, trust: scripting::ScriptTrust) {
        let message = Message::CodeEditorEvent(message);
        self.pending_script_actions.push(if trust.fs {
            ScriptAction::Send(message)
        } else {
            ScriptAction::SandboxedEdit(message)
        });
    }

    /// `path` resolved inside the open folder, or an error naming `what`
    /// Refuses paths outside the folder and anything under `.git/`, which
    /// can make git run commands
    fn workspace_path(&self, what: &str, path: &Path) -> Result<PathBuf, String> {
        let root = self.file_tree.as_ref().map(|tree| tree.root.clone()).ok_or_else(|| {
            format!("{what}: no folder is open and other files need the fs permission")
        })?;
        let outside = || {
            format!(
                "{what}: {} is outside the open folder (needs the fs permission)",
                path.display()
            )
        };
        let (Ok(root), Ok(real)) = (root.canonicalize(), path.canonicalize()) else {
            return Err(outside());
        };
        let relative = real.strip_prefix(&root).map_err(|_| outside())?;
        if relative.components().any(|c| c.as_os_str() == ".git") {
            return Err(format!(
                "{what}: {} is inside .git (needs the fs permission)",
                path.display()
            ));
        }
        Ok(real)
    }

    fn allow_sandboxed_edit(&mut self) -> Result<(), String> {
        let idx = self.active_tab.ok_or("no file is open in the editor")?;
        let path = self.tabs.get(idx).map(|tab| tab.path.clone()).unwrap_or_default();
        if path != Path::new("untitled") {
            self.workspace_path("edit", &path)?;
        }
        if let Some(tab) = self.tabs.get_mut(idx) {
            tab.plugin_edited = true;
        }
        Ok(())
    }

    /// Gives the script runtime the active editor's text, cursor and
    /// selection before Lua runs, for `pinel.buffer.current()`.
    pub(super) fn refresh_script_buffer(&self) {
        if self.script_hosts.is_empty() {
            return;
        }
        let snapshot = self.active_tab.and_then(|i| self.tabs.get(i)).and_then(|tab| {
            let TabKind::Editor { code_editor, .. } = &tab.kind else {
                return None;
            };
            let (line, column) = code_editor.cursor_position();
            Some(scripting::BufferSnapshot {
                path: tab.path.is_absolute().then(|| tab.path.clone()),
                name: tab.name.clone(),
                language: tab
                    .path
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                text: code_editor.content(),
                line: line + 1,
                column: column + 1,
                selection: code_editor.selected_text().unwrap_or_default(),
            })
        });
        for host in &self.script_hosts {
            host.runtime.set_buffer(snapshot.clone());
        }
    }

    /// Whether `init.lua` registered any `pinel.on` handler.
    pub(super) fn has_event_handlers(&self) -> bool {
        self.script_hosts.iter().any(|host| host.runtime.has_handlers())
    }

    /// The state `pinel.on` events are worked out from.
    pub(super) fn event_snapshot(&self) -> EventSnapshot {
        EventSnapshot {
            files: self
                .tabs
                .iter()
                .filter(|tab| matches!(tab.kind, TabKind::Editor { .. }) && tab.path.is_absolute())
                .map(|tab| tab.path.clone())
                .collect(),
            active: self
                .active_tab
                .and_then(|idx| self.tabs.get(idx))
                .filter(|tab| tab.path.is_absolute())
                .map(|tab| tab.path.clone()),
            theme: self.active_theme_name.clone(),
        }
    }

    /// Queues an event for `pinel.on` handlers, if any are listening.
    pub(super) fn queue_event(&mut self, event: &'static str, payload: scripting::EventPayload) {
        if self.has_event_handlers() {
            self.pending_events.push((event, payload));
        }
    }

    /// Works out events since the last call and sends them to `pinel.on`
    /// handlers. Handlers can change things too (open a file, switch theme),
    /// so this repeats until nothing new happens, up to a few rounds.
    pub(super) fn raise_script_events(&mut self) -> iced::Task<Message> {
        const MAX_ROUNDS: usize = 8;
        if !self.has_event_handlers() {
            self.last_event_snapshot = None;
            self.pending_events.clear();
            return iced::Task::none();
        }
        let mut tasks = Vec::new();
        for _ in 0..MAX_ROUNDS {
            let now = self.event_snapshot();
            // No baseline yet (handlers just registered): start from here.
            let before =
                self.last_event_snapshot.replace(now.clone()).unwrap_or_else(|| now.clone());
            for (event, payload) in diff_events(&before, &now) {
                self.queue_event(event, payload);
            }
            if self.pending_events.is_empty() {
                break;
            }
            tasks.push(self.emit_pending_events());
        }
        iced::Task::batch(tasks)
    }

    /// Sends queued events to their handlers, applies what the handlers
    /// asked for, and shows handler errors.
    pub(super) fn emit_pending_events(&mut self) -> iced::Task<Message> {
        if self.pending_events.is_empty() {
            return iced::Task::none();
        }
        let events = std::mem::take(&mut self.pending_events);
        self.refresh_script_buffer();
        let mut errors = Vec::new();
        for host in &self.script_hosts {
            for (event, payload) in &events {
                errors.extend(host.runtime.emit(event, payload));
            }
        }
        self.apply_queued_script_commands();
        if let Some(message) = config_problems_message(&errors) {
            self.notification = Some(Notification::error(message));
        }
        self.take_script_tasks()
    }

    /// Runs the commands `pinel.commands.run` queued, returning their tasks.
    pub(super) fn take_script_tasks(&mut self) -> iced::Task<Message> {
        let mut tasks = Vec::new();
        // Running one can queue more; the run budget bounds this.
        while !self.pending_script_actions.is_empty() {
            for action in std::mem::take(&mut self.pending_script_actions) {
                tasks.push(match action {
                    ScriptAction::Run(name) => self.execute_palette_command(&name),
                    // Straight to the handler, not `update`, so event handlers
                    // aren't re-entered; `update` raises events afterwards.
                    ScriptAction::Send(message) => self.update_message(message),
                    ScriptAction::SandboxedEdit(message) => match self.allow_sandboxed_edit() {
                        Ok(()) => self.update_message(message),
                        Err(err) => {
                            self.notification = Some(Notification::error(err));
                            iced::Task::none()
                        },
                    },
                });
            }
        }
        iced::Task::batch(tasks)
    }

    /// Resets the `pinel.commands.run` budget at the start of a user action.
    pub(super) fn reset_script_run_budget(&mut self) {
        self.script_run_budget = SCRIPT_RUN_BUDGET;
        self.script_run_budget_reset_at = Instant::now();
    }

    /// Applies commands Lua queued since the last call, reporting problems.
    pub(super) fn apply_queued_script_commands(&mut self) {
        let queued: Vec<(
            String,
            scripting::ScriptTrust,
            Vec<scripting::EditorCommand>,
        )> = self
            .script_hosts
            .iter()
            .map(|host| {
                (
                    host.label.clone(),
                    host.runtime.trust(),
                    host.runtime.take_commands(),
                )
            })
            .collect();
        let mut problems = Vec::new();
        for (label, trust, commands) in queued {
            for command in commands {
                if let Err(err) = self.apply_editor_command(command, trust) {
                    problems.push(format!("{label}: {err}"));
                }
            }
        }
        if let Some(message) = config_problems_message(&problems) {
            self.notification = Some(Notification::error(message));
        }
    }

    /// Preferences as they should be written to disk: without options
    /// `init.lua` set (see [`crate::config::preferences::preferences_to_save`]).
    pub(super) fn preferences_to_save(&self) -> crate::config::preferences::EditorPreferences {
        crate::config::preferences::preferences_to_save(
            &self.editor_preferences,
            &self.script_option_overrides,
        )
    }

    /// Writes preferences.lua, leaving out options `init.lua` set.
    pub(super) fn save_preferences(&self) -> std::io::Result<()> {
        prefs::save_preferences(&self.preferences_to_save())
    }

    /// Updates whatever depends on option `name` after it changed: open
    /// editors, the terminal, or the active theme.
    pub(super) fn apply_option_change(&mut self, name: &str) {
        set_appearance(&self.editor_preferences);
        match name {
            "sidebar_width" => self.sidebar_width = self.editor_preferences.sidebar_width,
            "font_size" | "terminal_font_size" | "medium_code_font" | "code_font_family"
            | "code_line_height" => self.apply_typography_to_tabs(),
            "tab_size" | "use_spaces" => self.apply_indent_style_to_tabs(),
            "auto_indent" => self.apply_auto_indent_to_tabs(),
            "show_whitespace" => self.apply_show_whitespace_to_tabs(),
            "line_number_width" => self.apply_line_number_width_to_tabs(),
            "vim_mode" => self.apply_vim_mode_to_tabs(),
            "theme" | "follow_system_appearance" | "light_theme" | "dark_theme" => {
                self.apply_preferred_theme()
            },
            // Read directly where they're used.
            _ => {},
        }
    }

    /// Reapplies the theme from preferences, then reruns `init.lua` in a fresh
    /// runtime, so edits to `init.lua` take effect without restarting and
    /// removed lines stop applying.
    pub(super) fn reload_config(&mut self) -> iced::Task<Message> {
        // Undo what the old init.lua set with pinel.opt, so removed lines stop
        // applying; the new run sets them again.
        let saved = self.preferences_to_save();
        for o in std::mem::take(&mut self.script_option_overrides) {
            if let Some(value) = saved.get_option(&o.name) {
                if self.editor_preferences.set_option(&o.name, value).is_ok() {
                    self.apply_option_change(&o.name);
                }
            }
        }
        self.apply_preferred_theme();
        let problems = self.run_init_script();
        self.notification = Some(match config_problems_message(&problems) {
            Some(message) => Notification::error(message),
            None => Notification::success("Config reloaded"),
        });
        self.take_script_tasks()
    }

    /// Applies the theme chosen in preferences: the light or dark theme when
    /// following the system appearance, otherwise `theme_name`.
    pub(super) fn apply_preferred_theme(&mut self) {
        let prefs = &self.editor_preferences;
        let name = match self.system_appearance {
            Some(mode) if prefs.follow_system_appearance => {
                prefs.theme_for_appearance(mode).to_string()
            },
            _ => prefs.theme_name.clone(),
        };
        let name = if is_default_theme_alias(&name) {
            "Pinel Blueberry Dark".to_string()
        } else {
            name
        };
        self.apply_named_theme(&name);
    }

    /// Switches to the theme called `name` (built-in, user theme or
    /// `theme.lua`), showing any problems. Returns `false`, leaving the theme
    /// alone, if there's no such theme.
    pub(super) fn apply_named_theme(&mut self, name: &str) -> bool {
        let Some((colors, warnings)) = crate::config::theme_manager::load_named_theme(name) else {
            self.notification = Some(Notification::error(format!(
                "theme \"{name}\" wasn't found"
            )));
            return false;
        };
        crate::theme::set_theme(colors);
        self.apply_editor_theme_to_tabs();
        self.active_theme_name = name.to_string();
        if let Some(message) = config_problems_message(&warnings) {
            self.notification = Some(Notification::error(message));
        }
        true
    }

    /// Applies the light or dark theme for the current system appearance,
    /// if following it is on and the appearance is known.
    pub(super) fn apply_system_appearance_theme(&mut self) {
        if !self.editor_preferences.follow_system_appearance {
            return;
        }
        let Some(mode) = self.system_appearance else {
            return;
        };
        let name = self.editor_preferences.theme_for_appearance(mode).to_string();
        if name != self.active_theme_name {
            self.apply_named_theme(&name);
        }
    }

    pub(super) fn apply_editor_theme_to_tabs(&mut self) {
        let colors = theme().clone();

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                apply_editor_theme(code_editor, &colors);
            }
        }
    }

    pub(super) fn apply_indent_style_to_tabs(&mut self) {
        let indent_style = if self.editor_preferences.use_spaces {
            iced_code_editor::IndentStyle::Spaces(self.editor_preferences.tab_size.clamp(1, 8) as u8)
        } else {
            iced_code_editor::IndentStyle::Tab
        };

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_indent_style(indent_style);
            }
        }
    }

    pub(super) fn apply_auto_indent_to_tabs(&mut self) {
        let enabled = self.editor_preferences.auto_indent_enabled;

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_auto_indent_enabled(enabled);
            }
        }
    }

    /// Asks for the active document's outline once `delay` has passed.
    ///
    /// Calling again before then pushes the request back, so a burst of
    /// keystrokes produces a single request.
    pub(super) fn schedule_symbol_refresh(&mut self, delay: Duration) {
        self.symbols_refresh_at = Some(Instant::now() + delay);
    }

    /// Sends the outline request scheduled by [`Self::schedule_symbol_refresh`]
    /// once it is due. Does nothing while breadcrumbs are hidden.
    pub(super) fn request_due_document_symbols(&mut self) {
        let Some(due_at) = self.symbols_refresh_at else {
            return;
        };
        if Instant::now() < due_at {
            return;
        }
        self.symbols_refresh_at = None;
        if !self.editor_preferences.show_breadcrumbs {
            return;
        }
        if let Some(tab) = self.active_tab.and_then(|idx| self.tabs.get_mut(idx)) {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.lsp_request_document_symbols();
            }
        }
    }

    /// Stores an outline reply, retrying a few times when the active
    /// document's server answers with nothing (common while it is indexing).
    pub(super) fn receive_document_symbols(
        &mut self,
        uri: String,
        symbols: Vec<iced_code_editor::LspSymbol>,
    ) {
        let is_active = self
            .active_tab
            .and_then(|idx| self.tabs.get(idx))
            .is_some_and(|tab| crate::features::lsp::document_uri(&tab.path) == uri);

        if symbols.is_empty() && is_active && self.symbols_empty_replies < SYMBOL_MAX_EMPTY_REPLIES
        {
            // Keep showing the previous outline until the retry answers.
            self.symbols_empty_replies += 1;
            self.schedule_symbol_refresh(SYMBOL_RETRY_DELAY);
            return;
        }

        if !symbols.is_empty() {
            self.symbols_empty_replies = 0;
        }
        self.document_symbols.insert(uri, symbols);
    }

    /// Opens the file a definition reply points at and moves the cursor there.
    ///
    /// If the file is already open, its tab is focused and the cursor moves
    /// straight away. Otherwise the file is opened and the jump waits in
    /// `pending_definition_jump` until `FileOpened` arrives.
    pub(super) fn open_definition(
        &mut self,
        uri: &str,
        position: iced_code_editor::LspPosition,
    ) -> iced::Task<Message> {
        let Some(path) = crate::features::definition::file_uri_to_path(uri) else {
            self.dev_log(format!("LSP: can't open definition at {uri}"));
            return iced::Task::none();
        };

        if let Some(idx) = self.tabs.iter().position(|tab| tab.path == path) {
            // Selecting the tab that is already active would restart its
            // language server (#114), so only switch when it's a different tab.
            let select = if self.active_tab == Some(idx) {
                iced::Task::none()
            } else {
                self.update(Message::TabSelected(idx))
            };
            return iced::Task::batch([select, self.jump_to_position(idx, position)]);
        }

        self.pending_definition_jump = Some((path.clone(), position));
        self.update(Message::FileClicked(path))
    }

    /// Moves the cursor of the tab at `idx` to an LSP `position` and scrolls
    /// it into view.
    ///
    /// The column is converted from UTF-16 code units to characters first.
    pub(super) fn jump_to_position(
        &mut self,
        idx: usize,
        position: iced_code_editor::LspPosition,
    ) -> iced::Task<Message> {
        let Some(tab) = self.tabs.get_mut(idx) else {
            return iced::Task::none();
        };
        let TabKind::Editor {
            ref mut code_editor,
            ref buffer,
        } = tab.kind
        else {
            return iced::Task::none();
        };

        let line = position.line as usize;
        let line_text = if line < buffer.line_count() {
            buffer.line(line)
        } else {
            String::new()
        };

        let col =
            crate::features::definition::utf16_col_to_char_col(&line_text, position.character);

        let task = code_editor.set_cursor(line, col);
        let (line, col) = code_editor.cursor_position();
        self.cursor_line = line + 1;
        self.cursor_col = col + 1;
        task.map(Message::CodeEditorEvent)
    }

    pub(super) fn apply_show_whitespace_to_tabs(&mut self) {
        let enabled = self.editor_preferences.show_whitespace;

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_show_whitespace(enabled);
            }
        }
    }

    pub(super) fn apply_line_number_width_to_tabs(&mut self) {
        let width = self.editor_preferences.line_number_width;

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_line_number_width(width);
            }
        }
    }

    pub(super) fn apply_vim_mode_to_tabs(&mut self) {
        let enabled = self.editor_preferences.vim_mode_enabled;

        for tab in &mut self.tabs {
            if let TabKind::Editor { code_editor, .. } = &mut tab.kind {
                code_editor.set_vim_enabled(enabled);
            }
        }
    }

    /// Snapshots the current workspace - open folder, open tabs in order,
    /// which oen is active, and each editor tab's cursor position
    pub(super) fn current_session_state(&self) -> crate::config::session::SessionState {
        let folder = self.file_tree.as_ref().map(|tree| tree.root.clone());

        let open_tabs: Vec<std::path::PathBuf> = self
            .tabs
            .iter()
            .filter(|tab| !matches!(tab.kind, TabKind::Commit { .. } | TabKind::Preview { .. }))
            .map(|tab| tab.path.clone())
            .collect();

        let cursor_position = self
            .tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Editor { code_editor, .. } => {
                    Some((tab.path.clone(), code_editor.cursor_position()))
                },
                _ => None,
            })
            .collect();

        crate::config::session::SessionState {
            folder,
            open_tabs,
            active_tab_index: self
                .active_tab
                .and_then(|idx| self.tabs.get(idx))
                .filter(|tab| !matches!(tab.kind, TabKind::Commit { .. } | TabKind::Preview { .. }))
                .map(|tab| tab.path.clone()),
            cursor_position,
        }
    }

    pub(super) fn sync_session_state(&mut self) {
        if !self.persist_session || self.remote.is_some() {
            return;
        }

        let current = self.current_session_state();

        if self.last_persisted_session.as_ref() == Some(&current) {
            return;
        }

        if crate::config::session::save_session(&current).is_ok() {
            self.last_persisted_session = Some(current);
        }
    }

    /// Saves all chat sessions, scoped to the currently open workspace
    /// (or the shared no-workspace bucket when no folder is open).
    pub(super) fn persist_chat_sessions(&self) {
        let workspace = self.file_tree.as_ref().map(|tree| tree.root.as_path());
        let _ = crate::config::chat_store::save_sessions(workspace, &self.chat_sessions);
    }

    /// Returns a mutable reference to the currently active chat session,
    /// if one is selected and still exists.
    pub(super) fn active_chat_session_mut(
        &mut self,
    ) -> Option<&mut crate::features::chat::ChatSession> {
        let id = self.active_chat_session.as_ref()?;
        self.chat_sessions.iter_mut().find(|s| &s.id == id)
    }

    /// Returns the currently active chat session, if one is selected and
    /// still exists.
    pub(super) fn active_chat_session(&self) -> Option<&crate::features::chat::ChatSession> {
        let id = self.active_chat_session.as_ref()?;
        self.chat_sessions.iter().find(|s| &s.id == id)
    }

    /// Returns the saved API key for a provider (by stable id), if any.
    pub(super) fn provider_api_key(&self, provider_id: &str) -> Option<&str> {
        self.provider_credentials
            .iter()
            .find(|c| c.provider_id == provider_id)
            .map(|c| c.api_key.as_str())
    }

    pub(super) fn has_any_chat_provider(&self) -> bool {
        !self.provider_credentials.is_empty()
            || crate::features::chat_providers::PROVIDERS.iter().any(|p| {
                p.uses_account()
                    && matches!(
                        self.provider_model_state.get(p.id),
                        Some(crate::features::ai_client::ModelFetchState::Loaded(_))
                    )
            })
    }

    /// Persists the current set of provider credentials to disk.
    pub(super) fn persist_provider_credentials(&self) {
        let _ = crate::config::provider_store::save(&self.provider_credentials);
    }

    /// Reloads the Providers settings form's key field from whatever is
    /// saved for the currently selected provider, so switching into the
    /// panel always reflects the on-disk state.
    pub(super) fn refresh_providers_key_input(&mut self) {
        let selected = self.providers_selected.clone();
        self.providers_key_input = self.provider_api_key(&selected).unwrap_or_default().to_string();
    }

    /// Kicks off (or reuses a cached) model list fetch for the given
    /// provider name, as shown in the chat model picker. No-ops if the
    /// provider has no saved key, or a fetch for it is already in flight
    /// or done.
    pub(super) fn ensure_models_fetched(&mut self, provider_name: &str) -> iced::Task<Message> {
        let Some(provider) = crate::features::chat_providers::by_name(provider_name) else {
            return iced::Task::none();
        };

        match self.provider_model_state.get(provider.id) {
            Some(crate::features::ai_client::ModelFetchState::Error(_))
                if provider.uses_account() => {},
            Some(_) => return iced::Task::none(),
            None => {},
        }

        if provider.uses_account() {
            return self.fetch_account_models(provider);
        }

        let Some(api_key) = self.provider_api_key(provider.id) else {
            self.provider_model_state.insert(
                provider.id.to_string(),
                crate::features::ai_client::ModelFetchState::Error(
                    "no API key attached".to_string(),
                ),
            );
            return iced::Task::none();
        };

        let api_key = api_key.to_string();
        let provider_id = provider.id.to_string();
        self.provider_model_state.insert(
            provider_id.clone(),
            crate::features::ai_client::ModelFetchState::Loading,
        );

        iced::Task::perform(
            async move {
                let provider = crate::features::chat_providers::by_id(&provider_id)
                    .expect("provider id was resolved just before spawning this task");
                let result = crate::features::ai_client::list_models(provider, &api_key).await;
                (provider_id, result)
            },
            |(provider_id, result)| Message::ProviderModelsFetched(provider_id, result),
        )
    }

    pub(super) fn track_chat_request(
        &mut self,
        session_id: String,
        task: iced::Task<Message>,
    ) -> iced::Task<Message> {
        let (task, handle) = task.abortable();
        self.chat_in_flight = Some((session_id, handle));
        task
    }

    pub(super) fn fetch_account_models(
        &mut self,
        provider: &crate::features::chat_providers::ProviderInfo,
    ) -> iced::Task<Message> {
        let provider_id = provider.id.to_string();
        let api = provider.api;
        self.provider_model_state.insert(
            provider_id.clone(),
            crate::features::ai_client::ModelFetchState::Loading,
        );
        iced::Task::perform(
            async move {
                let result = crate::features::account_chat::list_models(api).await;
                (provider_id, result)
            },
            |(provider_id, result)| Message::ProviderModelsFetched(provider_id, result),
        )
    }

    /// Records a tabs path and cursor position (if its an editor tab)
    /// into the closed-tabs ring buffer, for Cntrl/Cmd+Shift+T to reopen
    pub(super) fn record_closed_tab(&mut self, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else {
            return;
        };

        if matches!(tab.kind, TabKind::Commit { .. } | TabKind::Preview { .. }) {
            return;
        }

        let cursor = match &tab.kind {
            TabKind::Editor { code_editor, .. } => code_editor.cursor_position(),
            _ => (0, 0),
        };

        self.closed_tabs.push_back((tab.path.clone(), cursor));
        if self.closed_tabs.len() > 20 {
            self.closed_tabs.pop_front();
        }
    }

    /// Applies one command queued by `init.lua`. Returns a message for the
    /// user when the command can't be applied (unknown theme or colour name,
    /// invalid colour value); the editor state is left unchanged then.
    pub fn apply_editor_command(
        &mut self,
        command: EditorCommand,
        trust: scripting::ScriptTrust,
    ) -> Result<(), String> {
        match command {
            EditorCommand::UseBuiltinTheme(name) => {
                crate::theme::check_builtin_theme_name(&name)?;
                let new_theme = crate::theme::builtin_theme(&name);
                crate::theme::set_theme(new_theme);
                self.apply_editor_theme_to_tabs();
                // Not saved to preferences: init.lua applies it on every start,
                // and removing the line should stop it applying.
                self.active_theme_name = name;
            },
            EditorCommand::SetThemeColor { name, value } => {
                let color = crate::theme::parse_hex_color(&value)
                    .map_err(|err| format!("set_color(\"{name}\"): {err}"))?;

                let mut current = crate::theme::theme().clone();
                current.set_named_color(&name, color)?;

                crate::theme::set_theme(current);
                self.apply_editor_theme_to_tabs();
                self.active_theme_name = "Custom (init.lua)".to_string();
            },
            EditorCommand::SetSidebarVisible(visible) => {
                self.sidebar_visible = visible;
            },
            EditorCommand::SetSidebarWidth(width) => {
                self.set_active_panel_width(width);
            },
            EditorCommand::RunCommand(name) => {
                if self.script_run_budget_reset_at.elapsed() >= Duration::from_secs(1) {
                    self.reset_script_run_budget();
                }
                if self.script_run_budget == 0 {
                    return Err(format!(
                        "pinel.commands.run(\"{name}\"): stopped after {SCRIPT_RUN_BUDGET} runs in a row; does a command run itself?"
                    ));
                }
                self.script_run_budget -= 1;
                self.pending_script_actions.push(ScriptAction::Run(name));
            },
            EditorCommand::InsertText { text, at } => {
                self.require_active_editor()?;
                if let Some((line, column)) = at {
                    self.send_to_editor(EditorMessage::GotoPosition(line - 1, column - 1), trust);
                }
                self.send_to_editor(paste_or_delete(text), trust);
            },
            EditorCommand::ReplaceAllText(text) => {
                self.require_active_editor()?;
                self.send_to_editor(EditorMessage::SelectAll, trust);
                self.send_to_editor(paste_or_delete(text), trust);
            },
            EditorCommand::GotoPosition { line, column } => {
                self.require_active_editor()?;
                self.send_to_editor(EditorMessage::GotoPosition(line - 1, column - 1), trust);
            },
            EditorCommand::Notify { message, level } => {
                self.notification = Some(match level {
                    scripting::NotifyLevel::Info => Notification::info(message),
                    scripting::NotifyLevel::Success => Notification::success(message),
                    scripting::NotifyLevel::Error => Notification::error(message),
                });
            },
            EditorCommand::OpenPath {
                path,
                workspace_only,
            } => {
                let root = self.file_tree.as_ref().map(|tree| tree.root.clone());
                let mut path = match (&root, path.is_relative()) {
                    (Some(root), true) => root.join(path),
                    _ => path,
                };
                if workspace_only || !trust.fs {
                    path = self.workspace_path("open", &path)?;
                }
                self.pending_script_actions.push(ScriptAction::Send(Message::FileClicked(path)));
            },
            EditorCommand::SetOption { name, value } => {
                if !trust.user_config {
                    return Err(format!(
                        "pinel.opt.{name} can only be set from your own init.lua"
                    ));
                }
                let file_value = match self.script_option_overrides.iter().find(|o| o.name == name)
                {
                    Some(existing) => existing.file_value.clone(),
                    None => self
                        .editor_preferences
                        .get_option(&name)
                        .ok_or_else(|| format!("unknown option {name}"))?,
                };
                self.editor_preferences.set_option(&name, value.clone())?;
                self.script_option_overrides.retain(|o| o.name != name);
                self.script_option_overrides.push(crate::config::preferences::ScriptOverride {
                    name: name.clone(),
                    file_value,
                    script_value: value,
                });
                self.apply_option_change(&name);
            },
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_problems_message_empty_is_none() {
        assert_eq!(config_problems_message(&[]), None);
    }

    #[test]
    fn test_config_problems_message_joins_lines() {
        let problems = vec!["a".to_string(), "b".to_string()];
        assert_eq!(config_problems_message(&problems).as_deref(), Some("a\nb"));
    }

    #[test]
    fn test_config_problems_message_caps_long_lists() {
        let problems: Vec<String> = (1..=8).map(|n| format!("problem {n}")).collect();
        let message = config_problems_message(&problems).unwrap_or_default();
        assert_eq!(message.lines().count(), 6);
        assert!(message.ends_with("…and 3 more"), "{message}");
    }

    fn snapshot(files: &[&str], active: Option<&str>, theme: &str) -> EventSnapshot {
        EventSnapshot {
            files: files.iter().map(PathBuf::from).collect(),
            active: active.map(PathBuf::from),
            theme: theme.to_string(),
        }
    }

    #[test]
    fn test_diff_events_open_close_and_switch() {
        let before = snapshot(&["/p/a.rs", "/p/b.rs"], Some("/p/a.rs"), "Nord");
        let after = snapshot(&["/p/b.rs", "/p/c.md"], Some("/p/c.md"), "Nord");
        let events: Vec<&str> = diff_events(&before, &after).into_iter().map(|(e, _)| e).collect();
        assert_eq!(events, vec!["buffer_close", "buffer_open", "tab_changed"]);
    }

    #[test]
    fn test_diff_events_payloads() {
        let before = snapshot(&[], None, "Nord");
        let after = snapshot(&["/p/a.rs"], Some("/p/a.rs"), "Ayu Dark");
        let events = diff_events(&before, &after);
        assert_eq!(
            events[0].1,
            scripting::EventPayload::buffer(std::path::Path::new("/p/a.rs"))
        );
        assert_eq!(
            events[2],
            (
                "theme_changed",
                scripting::EventPayload::Theme {
                    name: "Ayu Dark".to_string()
                }
            )
        );
    }

    #[test]
    fn test_diff_events_closing_last_tab_reports_no_active_file() {
        let before = snapshot(&["/p/a.rs"], Some("/p/a.rs"), "Nord");
        let after = snapshot(&[], None, "Nord");
        let events = diff_events(&before, &after);
        assert_eq!(events[1], ("tab_changed", scripting::EventPayload::None));
    }

    #[test]
    fn test_diff_events_nothing_changed() {
        let s = snapshot(&["/p/a.rs"], Some("/p/a.rs"), "Nord");
        assert!(diff_events(&s, &s).is_empty());
    }

    #[test]
    fn test_is_default_theme_alias() {
        assert!(is_default_theme_alias(""));
        assert!(is_default_theme_alias("default"));
        assert!(is_default_theme_alias("Custom (init.lua)"));
        assert!(!is_default_theme_alias("Nord"));
        assert!(!is_default_theme_alias("Custom (theme.lua)"));
    }

    #[test]
    fn test_theme_name_is_file_theme() {
        assert!(theme_name_is_file_theme("Custom (theme.lua)"));
        assert!(theme_name_is_file_theme("Deep Ocean"));
        assert!(!theme_name_is_file_theme("Nord"));
        assert!(!theme_name_is_file_theme("Custom (init.lua)"));
    }

    #[test]
    fn test_notification_constructors_set_kind() {
        assert_eq!(Notification::success("ok").kind, NotificationKind::Success);
        assert_eq!(Notification::error("bad").kind, NotificationKind::Error);
    }
}
