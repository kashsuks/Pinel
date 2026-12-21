use std::time::{Duration, Instant};

use super::*;

impl App {
    /// Registers global event listeners and maps them to [`Message`] values.
    pub fn subscription(&self) -> Subscription<Message> {
        let shortcuts = if self.startup_page_open {
            crate::subscriptions::keyboard::startup_page()
        } else if self.terminal_open && self.focused_pane == FocusPane::Terminal {
            crate::subscriptions::keyboard::terminal_shortcuts()
        } else {
            crate::subscriptions::keyboard::shortcuts()
        };

        let mut subs = vec![
            shortcuts,
            crate::subscriptions::keyboard::modifier_state(),
            crate::subscriptions::mouse::sidebar_resize(),
            crate::subscriptions::mouse::cursor_tracker(),
            crate::subscriptions::window::resizes(),
            crate::subscriptions::window::focus_refresh(),
            crate::subscriptions::window::close_requests(),
        ];

        // Nothing can arrive before a server starts, so don't wake up to poll
        if self.lsp.has_started_client() {
            subs.push(iced::time::every(Duration::from_millis(150)).map(|_| Message::LspTick));
        }

        subs.push(crate::subscriptions::mouse::tab_drag());

        if !self.tabs.is_empty() && self.git_status_directory().is_some() {
            subs.push(iced::time::every(Duration::from_secs(3)).map(|_| Message::RefreshGitStatus));
        } else if self.file_tree.is_some() {
            // Picks up a branch switched outside Pinel, such as in a terminal
            subs.push(iced::time::every(Duration::from_secs(5)).map(|_| Message::GitBranchTick));
        }

        if self.editor_preferences.autosave_enabled
            && has_pending_autosave(self.tabs.iter().map(|t| t.autosave_requested_at))
        {
            subs.push(
                iced::time::every(Duration::from_millis(
                    self.editor_preferences.autosave_interval_ms.clamp(30, 1000),
                ))
                .map(|_| Message::AutosaveTick),
            );
        }

        if self.remote.as_ref().is_some_and(|remote| remote.is_connected()) {
            subs.push(iced::time::every(Duration::from_secs(5)).map(|_| Message::RemoteHealthTick));
        }

        if self.editor_preferences.discord_rpc_enabled {
            // 15s matches discords own recommended rich presence update rate
            subs.push(iced::time::every(Duration::from_secs(15)).map(|_| Message::DiscordRpcTick));
        }

        if self.editor_preferences.restore_session_enabled {
            // No external rate limit driving this one
            subs.push(iced::time::every(Duration::from_secs(10)).map(|_| Message::SessionSyncTick));
        }

        if self.editor_preferences.follow_system_appearance {
            subs.push(iced::system::theme_changes().map(Message::SystemAppearanceChanged));
        }

        if self.active_theme_is_file_theme() {
            // Live-reloads theme.lua or a user theme when it's saved.
            subs.push(iced::time::every(Duration::from_secs(1)).map(|_| Message::ThemeFilesTick));
        }

        if let Some(term) = &self.terminal_pane {
            subs.push(term.subscription().map(Message::TerminalEvent));
        }

        // media subscriptions for the active tab
        if let Some(idx) = self.active_tab {
            if let Some(tab) = self.tabs.get(idx) {
                if let crate::app::TabKind::Audio { playing: true, .. } = tab.kind {
                    subs.push(
                        iced::time::every(Duration::from_millis(100)).map(|_| Message::AudioTick),
                    );
                }
            }
        }

        Subscription::batch(subs)
    }
}

/// Whether any tab is waiting to be autosaved. The autosave timer only runs
/// while this holds, so an idle editor doesn't wake up for nothing.
fn has_pending_autosave(requested: impl IntoIterator<Item = Option<Instant>>) -> bool {
    requested.into_iter().any(|requested_at| requested_at.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_has_pending_autosave_no_tabs_is_false() {
        assert!(!has_pending_autosave([]));
    }

    #[test]
    fn test_has_pending_autosave_all_idle_is_false() {
        assert!(!has_pending_autosave([None, None]));
    }

    #[test]
    fn test_has_pending_autosave_one_requested_is_true() {
        assert!(has_pending_autosave([None, Some(Instant::now())]));
    }
}
