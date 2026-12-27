use std::{path::PathBuf, time::SystemTime};

use iced_code_editor::LspOverlayMessage;
use iced_term::Event as TerminalEvent;

use crate::app::{
    disk_sync::{ConflictChoice, WriteError},
    TabId,
};

/// This file is responsible for internal messages
/// Used to send internal flags and data transfer to trigger
/// Other instances of Message types.
use crate::features::search::SearchResult;

/// The two file lists a background workspace index produces: the search
/// list (relative display path, absolute path) and the fuzzy finder entries.
pub type WorkspaceIndex = (
    Vec<(String, PathBuf)>,
    Vec<crate::features::fuzzy_finder::FileEntry>,
);

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum Message {
    CodeEditorEvent(iced_code_editor::Message),

    LspOverlay(LspOverlayMessage),

    CodeEditorContentChanged,
    FileClicked(PathBuf),
    /// A file finished loading: its text, or why it could not be read as text.
    FileOpened(PathBuf, Result<String, String>, Option<SystemTime>),
    /// Session restore opened all its tabs; carries the path that was active when the session was saved.
    SessionRestoreFinished(Option<PathBuf>),
    SensitiveFileOpenConfirm(bool),
    FolderToggled(PathBuf),
    /// A file tree folder was listed: (workspace root, folder, its entries
    /// or why they could not be read).
    FileTreeLoaded(PathBuf, PathBuf, Result<Vec<crate::vfs::DirEntry>, String>),

    FileTreeRefresh,

    RemoteConnectStart,
    RemotePickerInputChanged(String),
    RemotePickerChoose(usize),
    RemoteConnect(String, Option<PathBuf>),
    RemoteHomeResolved(String, Result<PathBuf, String>),
    RemoteOpenFolderPicker,
    RemoteFolderListing(PathBuf, Result<Vec<crate::vfs::DirEntry>, String>),
    RemoteConnected(String, Result<crate::ssh::session::SshSession, String>),
    RemoteFolderOpened(String, Result<PathBuf, String>),
    RemoteDisconnect,
    RemoteMenuToggle,
    RemoteHealthTick,
    RemoteHealthChecked(String, Result<(), String>),
    RemoteReconnect,
    RemoteReconnected(String, Result<crate::ssh::session::SshSession, String>),
    CursorPositionTracked(f32, f32),
    FileTreeContextMenuOpen(PathBuf, bool),
    FileTreeContextMenuClose,
    FileTreeEntryCreated(bool, Result<PathBuf, String>),
    FileTreeRenamed(PathBuf, Result<PathBuf, String>),
    FileTreeNewFile,
    FileTreeNewFolder,
    /// Create a folder (`true`) or file (`false`) in the project root, from
    /// the file tree header.
    FileTreeNewInRoot(bool),
    FileTreeRenameStart,
    FileTreeRenameInputChanged(String),
    FileTreeRenameSubmit,
    FileTreeRenameCancel,
    FileTreeReveal,
    FileTreeCopyPath,
    FileTreeDelete,
    FileTreeDeleted(PathBuf, bool),
    /// Fired whenever the active file or open workspace changes, from any
    /// code path. Carries no data — consumers read the new state from
    /// `App::activity_state` when they receive this.
    ActiveFileChanged,
    ToggleSidebar,
    SetActivePanel(crate::app::ActivePanel),

    OpenFolderDialog,
    OpenFileOrFolder,
    FolderOpened(PathBuf),
    /// A background workspace index finished: the generation it was started
    /// with, the root it walked, and either the search file list and the
    /// fuzzy finder entries or the error from the indexing task.
    WorkspaceIndexed(u64, PathBuf, Result<WorkspaceIndex, String>),

    SaveFile,
    SaveCurrentFileAs(TabId, PathBuf),
    CurrentFileSavedAs(TabId, PathBuf, String),
    /// A manual save finished for the tab at this path; carries the content that was written.
    FileSaved(PathBuf, String, Result<Option<SystemTime>, WriteError>),
    WindowFocused,
    DiskMtimesCheck(Vec<(PathBuf, Option<SystemTime>)>),
    DiskConflictResolved(PathBuf, ConflictChoice),
    FileReloaded(PathBuf, Result<String, String>, Option<SystemTime>, bool),

    TabSelected(usize),
    TabClosed(usize),
    /// the user agreed to throw away unsaved edits in the tab at this index
    /// the path makes sure the index still points at the same tab
    TabCloseConfirmed(usize, PathBuf),
    ReopenClosedTab,
    CloseActiveTab,

    /// Ask the language server where the symbol under the cursor is defined.
    GoToDefinition,

    SidebarResizeStart,
    SidebarResizing(f32),
    SidebarResizeEnd,

    PreviewMarkdown,
    MarkdownLinkClicked(iced::widget::markdown::Uri),
    /// A link clicked in the side-by-side Markdown preview, as written in
    /// the document (relative paths resolve against the previewed file).
    MarkdownPreviewLinkClicked(String),

    ToggleSearch,
    SearchQueryChanged(String),
    /// A workspace search finished; carries the query it ran for and its results.
    SearchCompleted(String, Vec<SearchResult>),
    SearchResultClicked(PathBuf, usize),

    ToggleFileFinder,
    FileFinderQueryChanged(String),
    FileFinderSelect,
    FileFinderNavigate(i32),

    ToggleFuzzyFinder,
    FuzzyFinderQueryChanged(String),
    FuzzyFinderSelect,
    FuzzyFinderNavigate(i32),

    ToggleFullscreen(iced::window::Mode),
    EscapePressed,

    ToggleCommandPalette,
    CommandPaletteQueryChanged(String),
    CommandPaletteSelect(String),
    CommandPaletteNavigate(i32),

    TerminalEvent(TerminalEvent),
    ToggleTerminal,
    FocusEditor,
    FocusTerminal,

    ToggleFindReplace,
    FindQueryChanged(String),
    ReplaceQueryChanged(String),
    FindNext,
    FindPrev,
    ReplaceOne,
    ReplaceAll,
    ToggleCaseSensitive,

    ToggleSettings,
    SettingsNavigate(String),
    /// Set additional UI zoom, preserving the OS display scale.
    SettingsUiScaleChanged(f32),
    /// Updates a validated appearance preference from Settings.
    SettingsAppearanceChanged(&'static str, crate::config::preferences::OptionValue),
    /// Set the source text size in all open editors.
    SettingsEditorFontSizeChanged(f32),
    /// Set the embedded terminal size without restarting its shell.
    SettingsTerminalFontSizeChanged(f32),
    /// Switch source text between Regular and Medium weight.
    SettingsToggleCodeWeight,
    SettingsTabSizeChanged(String),
    SettingsToggleUseSpaces,
    SettingsToggleAutoIndent,
    SettingsToggleShowWhitespace,
    SettingsToggleShowBreadcrumbs,
    /// Turn "Match system appearance" on or off.
    SettingsToggleFollowSystemAppearance,
    /// Theme to use in light mode when following the system appearance.
    SettingsSelectLightTheme(String),
    /// Theme to use in dark mode when following the system appearance.
    SettingsSelectDarkTheme(String),
    /// The operating system's light or dark appearance, at startup or after
    /// it changed.
    SystemAppearanceChanged(iced::theme::Mode),
    SettingsToggleVimMode,
    SettingsToggleDiscordRpc,
    SettingsToggleRestoreSession,
    ToggleLineComment,
    SettingsToggleAutosave,
    SettingsAutosaveIntervalChanged(String),
    SettingsSavePreferences,
    SettingsSelectTheme(String),
    SettingsReloadTheme,
    SettingsLineNumberWidthChanged(String),
    SettingsToggleTabDragFloating,

    ToggleCommandInput,
    CommandInputChanged(String),
    CommandInputSubmit,
    WindowResized(u32, u32),
    /// The window size save delay ran out. The number says which resize it was for.
    WindowSizeSave(u64),
    WindowCloseRequested(iced::window::Id),
    WindowCloseConfirmed(iced::window::Id),

    NewFile,
    SaveAs,
    SelectTabByIndex(usize),
    TabHoverEnter(usize),
    TabHoverExit(usize),
    /// Left press on a tab body.
    TabPointerPressed(usize),
    /// Current horizontal scroll position of the editor tab strip.
    TabBarScrolled(f32),
    /// Horizontal tab scroll synthesized from a vertical mouse-wheel gesture.
    TabBarWheel(f32),
    TabDragEnd,
    /// The window lost focus during a tab click or drag.
    TabDragCancelled,

    WakaTimeApiKeyChanged(String),
    /// Toggle the WakaTime API key between masked and plain text.
    WakaTimeToggleKeyVisibility,
    /// Copy the WakaTime API key to the clipboard.
    WakaTimeCopyKey,
    /// Clear the "Copied" label, if no newer copy happened since (token).
    WakaTimeCopiedReset(u64),
    WakaTimeApiUrlChanged(String),
    SaveWakaTimeSettings,

    DismissNotification,
    /// Periodic check for saved theme files, to reload the active theme.
    ThemeFilesTick,
    /// A chord bound with `pinel.keymap.set` was pressed; run binding `index`.
    RunKeymapBinding(usize),
    /// A status bar item added with `pinel.ui.status_item` was clicked:
    /// (script host index, item id).
    StatusItemClicked(usize, u64),
    /// Enable or disable the plugin with this id (Settings › Plugins).
    SettingsTogglePlugin(String),
    ModifierStateChanged(iced::keyboard::Modifiers),
    LspTick,
    AutosaveTick,
    DiscordRpcTick,
    SessionSyncTick,
    AutosaveFinished(PathBuf, String, Result<Option<SystemTime>, WriteError>),

    #[cfg(feature = "unstable-comet")]
    ToggleDeveloperPanel,
    #[cfg(feature = "unstable-comet")]
    ClearDeveloperLogs,
    #[cfg(feature = "unstable-comet")]
    SettingsToggleDeveloperMode,
    ToggleLsp,

    StartupPageDone,
    StartupThemeSelected(String),
    /// Chooses the editor mode on the startup page: `true` for Vim, `false` for Standard.
    StartupSetVimMode(bool),
    StartupToggleRunOnStartup,

    RefreshGitStatus,
    /// Status query scope, repository root, and paths relative to that root.
    GitStatusLoaded(
        Option<PathBuf>,
        Option<PathBuf>,
        Vec<crate::features::git::FileChange>,
    ),
    /// Re-reads the open folder's git branch for the status bar. Sent every
    /// few seconds while a folder is open.
    GitBranchTick,
    /// A background branch read finished: the generation it was started
    /// with, the folder it read, and the branch name (or short hash when
    /// `HEAD` is detached), `None` outside a repository.
    GitBranchLoaded(u64, PathBuf, Option<String>),
    /// Re-reads the commit history behind the git panel's graph.
    RefreshGitHistory,
    /// Loads the page of commits older than the ones the panel holds.
    LoadMoreGitHistory,
    /// Carries one page of commits from `git log`, newest first, with its
    /// graph rows already built.
    GitHistoryLoaded(crate::features::git::HistoryPage),
    /// Lifts the cap on how many changed files the git panel lists.
    GitShowAllChanges,
    /// The git panel scrolled; `offset` is the distance scrolled from the
    /// top, `viewport` the visible height and `content` the height of
    /// everything in the list, all in pixels.
    GitPanelScrolled {
        offset: f32,
        viewport: f32,
        content: f32,
    },
    /// The cursor entered a commit row in the git graph.
    GitCommitHovered(String),
    /// The cursor left a commit row in the git graph.
    GitCommitUnhovered,
    /// The card's open delay ran out. The number says which hover it was for.
    GitCardShow(u64),
    /// The card's close delay ran out. The number says which leave it was for.
    GitCardHide(u64),
    /// The cursor entered (`true`) or left (`false`) the commit card.
    GitCardHovered(bool),
    /// Carries the full details of one commit, or `None` if git could not read it.
    GitCommitDetailLoaded(String, Option<crate::features::git_commit::CommitDetail>),
    /// Opens a web link in the default browser.
    OpenUrl(String),
    /// Opens a commit from the git graph in the preview tab.
    OpenCommitTab(String),
    /// Keeps the commit's tab it stops being the preview tab, so the next
    /// click in the graph opens a new one
    PinCommit(String),
    /// A preview tab was pressed. Two quick presses to pin it
    PreviewTabPressed(usize),
    /// Carries the per-file diffs of a commit for its tab.
    GitCommitDiffLoaded(String, Vec<crate::features::git_diff::FileDiff>),
    /// Folds or unfolds one file's diff in the active commit tab.
    ToggleCommitFile(usize),
    /// Copies text to the clipboard.
    CopyText(String),

    /// Starts a new, empty chat session and makes it the active one.
    ChatNewSession,
    /// Makes the chat session with this id the active one.
    ChatSelectSession(String),
    /// Leaves the active chat session and returns to the history list.
    ChatBackToHistory,
    /// Opens or closes the provider/model picker.
    ChatToggleModelPicker,
    /// Switches which provider's models are shown in the open picker's
    /// right-hand list. Does not commit anything to the session yet.
    ChatPickerProviderSelected(String),
    ChatModelSearchChanged(String),
    /// Commits a (provider, model) pair to the active session and closes
    /// the picker.
    ChatModelPicked(String, String),
    ChatInputChanged(String),
    /// Appends the current input as a user message to the active session
    /// and sends the conversation so far to the session's provider/model.
    ChatSend,
    /// A provider replied (or failed to) to a `ChatSend` for the given
    /// session id.
    ChatResponseReceived(String, Result<crate::features::chat::ChatReply, String>),
    ChatCancel,
    ChatDeleteSession(String),
    ChatRenameStart(String),
    ChatRenameInputChanged(String),
    ChatRenameSubmit,
    ChatRenameCancel,

    /// A model list fetch for a provider (by stable id) finished, either
    /// from the chat picker or the Providers settings panel.
    ProviderModelsFetched(String, Result<Vec<String>, String>),
    /// Switches which provider's credential form is shown in the Providers
    /// settings panel.
    ProvidersSelect(String),
    ProvidersApiKeyChanged(String),
    ProvidersToggleKeyVisibility,
    /// Saves the current form's provider id/key as a credential.
    ProvidersSave,
    /// Clears a saved credential for the given provider id.
    ProvidersRemove(String),
    /// Re-fetches the model list for a provider to confirm its key works.
    ProvidersTestConnection(String),
    ProvidersSignIn(String),
    ProviderSignInFinished(String, Result<(), String>),
    /// Jumps straight to Settings → Providers, e.g. from the chat tab's
    /// "no providers set up" prompt.
    OpenProviderSettings,

    /// Begins post-restore startup work, including installed-release notes.
    StartupReady,
    /// Opens the installed release's notes on demand.
    ShowReleaseNotes,
    /// Receives installed-version notes from GitHub.
    ReleaseNotesLoaded(Result<crate::features::updater::ReleaseNotes, String>),
    CheckForUpdate,
    /// Completes a release check; manual checks always show their result.
    UpdateChecked {
        manual: bool,
        result: Result<Option<crate::features::updater::UpdateInfo>, String>,
    },
    /// Changes whether startup contacts GitHub for updates.
    ToggleAutomaticUpdates(bool),
    /// Suppresses automatic notifications for this release only.
    SkipUpdateVersion,
    DismissUpdateBanner,

    // all the ones below are related to media playback
    #[cfg(feature = "video")]
    VideoTogglePause,
    #[cfg(feature = "video")]
    VideoEndOfStream,
    #[cfg(feature = "video")]
    VideoNewFrame,
    AudioPlay,
    AudioPause,
    AudioStop,
    AudioSeek(f32),
    AudioTick,
}
