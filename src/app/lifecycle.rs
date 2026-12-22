//! This file is used in order to conduct a periodic
//! states and update check on the system

use super::*;

impl App {
    /// Creates the application state and schedules an initial update check.
    #[allow(dead_code)]
    pub fn new() -> (Self, iced::Task<Message>) {
        Self::new_with_path(None, true, None)
    }

    /// Creates the application state, opening `startup_path` if given.
    /// connecting to `startup_remote` (from `pinel connect`)
    ///
    /// When `persist_session` is false the saved session is never written,
    /// so a throwaway window (like `pinel connect`) leaves it untouched.
    pub fn new_with_path(
        startup_path: Option<std::path::PathBuf>,
        persist_session: bool,
        startup_remote: Option<StartupRemote>,
    ) -> (Self, iced::Task<Message>) {
        let mut app = Self::default();
        app.persist_session = persist_session;

        app.update_banner = app.update_state.notification(
            crate::features::updater::CURRENT_VERSION,
            crate::features::updater::now(),
        );
        let update_task = if app.update_state.check_due(crate::features::updater::now()) {
            app.start_update_check(false)
        } else {
            iced::Task::none()
        };

        let startup_task = match (startup_remote, startup_path) {
            (Some(remote), _) => {
                iced::Task::done(Message::RemoteConnect(remote.target, remote.folder))
            },
            (None, Some(path)) if path.is_dir() => iced::Task::done(Message::FolderOpened(path)),
            (None, Some(path)) => Self::open_path_task(path),
            // An explicit CLI path always wins over the saved session.
            (None, None) => app.restore_last_session_task(),
        };

        // Commands init.lua ran with pinel.commands.run while starting up.
        let script_task = app.take_script_tasks();

        let appearance_task = if app.editor_preferences.follow_system_appearance {
            iced::system::theme().map(Message::SystemAppearanceChanged)
        } else {
            iced::Task::none()
        };

        (
            app,
            iced::Task::batch([
                update_task,
                script_task,
                appearance_task,
                startup_task.chain(iced::Task::done(Message::StartupReady)),
            ]),
        )
    }

    /// Restores the last saved session: reopens its folder and its tabs.
    ///
    /// The tabs open one after another in their saved order, then
    /// `Message::SessionRestoreFinished` selects the tab that was active.
    pub(super) fn restore_last_session_task(&mut self) -> iced::Task<Message> {
        if !self.editor_preferences.restore_session_enabled {
            return iced::Task::none();
        }

        let Some(session) = crate::config::session::load_session() else {
            return iced::Task::none();
        };

        let active = session.active_tab_index.clone();
        self.pending_active_tab_path = session.active_tab_index;
        self.pending_cursor_restores = session.cursor_position;

        let mut tasks = Vec::new();

        if let Some(folder) = session.folder {
            if folder.is_dir() {
                tasks.push(iced::Task::done(Message::FolderOpened(folder)));
            }
        }

        let open_tabs = session
            .open_tabs
            .into_iter()
            .filter(|path| path.is_file())
            .fold(iced::Task::none(), |acc, path| {
                acc.chain(Self::open_path_task(path))
            });
        tasks.push(open_tabs.chain(iced::Task::done(Message::SessionRestoreFinished(active))));

        iced::Task::batch(tasks)
    }
}
