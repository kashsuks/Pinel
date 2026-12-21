use iced::widget::column;

use super::*;

impl App {
    /// The commit card for the row the cursor rests on, if one is open.
    pub(super) fn view_git_card_overlay(&self) -> Option<Element<'_, Message>> {
        use crate::ui::commit_card::{view_commit_card, CARD_HEIGHT_ESTIMATE};

        if !self.sidebar_visible || self.active_panel != ActivePanel::Git {
            return None;
        }
        let card = self.git_card.as_ref()?;
        let commit = self.git_history.iter().find(|c| c.hash == card.hash)?;
        let body = view_commit_card(
            commit,
            self.git_commit_details.get(&card.hash),
            crate::features::git_commit::unix_now(),
        );

        // just right of the sidebar and level with the row, kept inside the window
        let left = self.sidebar_width + 60.0;
        let max_top = (self.editor_preferences.window_height - CARD_HEIGHT_ESTIMATE).max(0.0);
        let top = (card.anchor.y - 16.0).clamp(0.0, max_top);

        Some(
            container(body)
                .padding(iced::Padding {
                    top,
                    right: 0.0,
                    bottom: 0.0,
                    left,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
        )
    }

    pub(super) fn view_context_menu_overlay(&self) -> Element<'_, Message> {
        use iced::widget::{opaque, stack, Space};

        let position = self
            .context_menu
            .as_ref()
            .map(|target| target.position)
            .unwrap_or(iced::Point::ORIGIN);

        let backdrop = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill))
            .on_press(Message::FileTreeContextMenuClose)
            .on_right_press(Message::FileTreeContextMenuClose);

        let positioned_menu = container(opaque(crate::ui::view_context_menu(self.is_remote())))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: position.y,
                right: 0.0,
                bottom: 0.0,
                left: position.x,
            });

        stack![backdrop, positioned_menu].into()
    }

    pub(super) fn view_remote_menu_overlay(&self) -> Element<'_, Message> {
        use iced::widget::{opaque, stack, Space};

        let backdrop = mouse_area(container(Space::new()).width(Length::Fill).height(Length::Fill))
            .on_press(Message::RemoteMenuToggle)
            .on_right_press(Message::RemoteMenuToggle);
        let connected = self.remote.as_ref().is_some_and(|remote| remote.is_connected());
        let menu = container(opaque(crate::ui::view_remote_menu(connected)))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: super::view_editor::status_bar_height() + space_1(),
                left: space_2(),
            });
        stack![backdrop, menu].into()
    }

    /// Returns a window-level ghost element for floating tab drag, or None when not dragging.
    pub(super) fn view_floating_drag_ghost(&self) -> Option<Element<'_, Message>> {
        if !self.editor_preferences.tab_drag_floating {
            return None;
        }
        let drag_idx = self.tab_drag_index?;
        let iced::Point {
            x: cursor_x,
            y: cursor_y,
        } = self.last_cursor_position;
        self.tabs.get(drag_idx)?;
        let ghost = self.view_editor_tab(drag_idx, true);
        let ghost_top = (cursor_y - super::view_tabs::TAB_HEIGHT / 2.0).max(0.0);
        let ghost_left = (cursor_x - self.editor_tab_width(drag_idx) / 2.0).max(0.0);

        let positioned = container(ghost)
            .padding(iced::Padding {
                top: ghost_top,
                left: ghost_left,
                bottom: 0.0,
                right: 0.0,
            })
            .width(Length::Fill)
            .height(Length::Fill);

        Some(positioned.into())
    }

    pub(super) fn view_notification_toast(&self) -> Element<'_, Message> {
        let Some(notification) = &self.notification else {
            return iced::widget::Space::new().into();
        };
        let palette = ToastPalette::for_kind(notification.kind);

        let icon = container(ui_text(palette.icon).size(14).color(palette.icon_color))
            .width(Length::Fixed(26.0))
            .height(Length::Fixed(26.0))
            .center_x(Length::Fixed(26.0))
            .center_y(Length::Fixed(26.0))
            .style(move |_theme| container::Style {
                background: Some(Background::Color(palette.icon_background)),
                border: iced::Border {
                    color: palette.icon_border,
                    width: 1.0,
                    radius: 13.0.into(),
                },
                ..Default::default()
            });

        let label = ui_text(notification.message.as_str())
            .size(text_md())
            .color(palette.text)
            .width(Length::Shrink);

        let dismiss_btn = button(ui_text("×").size(14).color(palette.dismiss))
            .on_press(Message::DismissNotification)
            .style(move |_theme, _status| button::Style {
                background: None,
                border: iced::Border::default(),
                text_color: palette.dismiss,
                ..Default::default()
            })
            .padding(iced::Padding {
                top: 0.0,
                right: space_1(),
                bottom: 0.0,
                left: space_2(),
            });

        let toast_inner =
            row![icon, label, dismiss_btn].spacing(10).align_y(iced::Alignment::Center);

        let toast = container(toast_inner)
            .max_width(560.0)
            .padding(iced::Padding {
                top: 10.0,
                right: space_4(),
                bottom: 10.0,
                left: space_3(),
            })
            .style(move |_theme| container::Style {
                background: Some(Background::Color(palette.background)),
                border: iced::Border {
                    color: palette.border,
                    width: 1.0,
                    radius: 12.0.into(),
                },
                shadow: iced::Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
                    offset: iced::Vector::new(0.0, 8.0),
                    blur_radius: 32.0,
                },
                ..Default::default()
            });

        container(column![
            container(toast).center_x(Length::Fill),
            iced::widget::Space::new().height(Length::Fill),
        ])
        .padding(iced::Padding {
            top: 20.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    }

    pub(super) fn view_update_banner(&self) -> Element<'_, Message> {
        let Some(info) = &self.update_banner else {
            return iced::widget::Space::new().into();
        };

        let label = ui_text(format!(
            "Pinel {} is available (installed: {})",
            info.version,
            crate::features::updater::CURRENT_VERSION
        ))
        .size(text_md())
        .color(Color::from_rgb(0.85, 0.93, 1.0));

        let open_btn = button(
            ui_text("View release →")
                .size(text_md())
                .color(Color::from_rgb(0.55, 0.75, 1.0)),
        )
        .on_press(Message::OpenUrl(info.url.clone()))
        .style(|_theme, _status| button::Style {
            background: Some(Background::Color(Color::from_rgba(0.30, 0.55, 1.0, 0.15))),
            border: iced::Border {
                color: Color::from_rgba(0.40, 0.65, 1.0, 0.35),
                width: 1.0,
                radius: radius_sm().into(),
            },
            text_color: Color::from_rgb(0.55, 0.75, 1.0),
            ..Default::default()
        })
        .padding(iced::Padding {
            top: 5.0,
            right: space_3(),
            bottom: 5.0,
            left: space_3(),
        });

        let dismiss_btn = button(
            ui_text("Remind me tomorrow")
                .size(text_sm())
                .color(Color::from_rgba(0.65, 0.80, 1.0, 0.7)),
        )
        .on_press(Message::DismissUpdateBanner)
        .style(|_theme, _status| button::Style {
            background: None,
            border: iced::Border::default(),
            text_color: Color::from_rgba(0.65, 0.80, 1.0, 0.7),
            ..Default::default()
        })
        .padding(iced::Padding {
            top: 0.0,
            right: space_1(),
            bottom: 0.0,
            left: space_2(),
        });

        let skip_btn = button(ui_text("Skip this version").size(text_sm()))
            .on_press(Message::SkipUpdateVersion);
        let banner_inner = column![
            label,
            row![open_btn, dismiss_btn, skip_btn].spacing(space_2())
        ]
        .spacing(space_3());

        let banner = container(banner_inner)
            .padding(iced::Padding {
                top: 10.0,
                right: space_4(),
                bottom: 10.0,
                left: space_4(),
            })
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.05, 0.10, 0.25, 0.96))),
                border: iced::Border {
                    color: Color::from_rgba(0.35, 0.55, 1.0, 0.40),
                    width: 1.0,
                    radius: 12.0.into(),
                },
                shadow: iced::Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
                    offset: iced::Vector::new(0.0, 8.0),
                    blur_radius: 32.0,
                },
                ..Default::default()
            });

        container(column![
            iced::widget::Space::new().height(Length::Fill),
            container(banner).padding(iced::Padding {
                top: 0.0,
                right: 20.0,
                bottom: 40.0,
                left: 0.0,
            }),
        ])
        .width(Length::Fill)
        .height(Length::Fill)
        .align_right(Length::Fill)
        .into()
    }

    pub(super) fn view_remote_picker_overlay(&self) -> Element<'_, Message> {
        use iced::widget::{center, opaque, stack, Space};

        let picker = &self.remote_picker;
        let placeholder = match picker.step {
            crate::features::remote::PickerStep::Host => {
                "user@host, host:port, or an ~/.ssh/config alias"
            },
            crate::features::remote::PickerStep::Folder => "Folder on the remote host, e.g. ~/src",
        };
        let input = ui_text_input(placeholder, &picker.input)
            .id(picker.input_id.clone())
            .on_input(Message::RemotePickerInputChanged)
            .size(text_lg())
            .padding(iced::Padding {
                top: space_4(),
                right: 18.0,
                bottom: space_4(),
                left: 18.0,
            })
            .style(search_input_style)
            .width(Length::Fill);

        let items: Vec<Element<'_, Message>> = picker
            .suggestions
            .iter()
            .enumerate()
            .map(|(idx, suggestion)| {
                let is_selected = idx == picker.selected;
                button(
                    row![
                        ui_text(&suggestion.label).size(text_md()).color(if is_selected {
                            theme().text_primary
                        } else {
                            theme().text_muted
                        }),
                        Space::new().width(Length::Fill),
                        ui_text(&suggestion.detail).size(text_xs()).color(theme().text_dim),
                    ]
                    .align_y(iced::Alignment::Center),
                )
                .style(file_finder_item_style(is_selected))
                .on_press(Message::RemotePickerChoose(idx))
                .padding(iced::Padding {
                    top: 7.0,
                    right: 10.0,
                    bottom: 7.0,
                    left: 10.0,
                })
                .width(Length::Fill)
                .into()
            })
            .collect();

        let inner: Element<'_, Message> = if items.is_empty() {
            input.into()
        } else {
            let separator = container(Space::new())
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(|_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.07))),
                    ..Default::default()
                });
            let results = scrollable(column(items).spacing(2).padding(6)).height(Length::Shrink);
            column![input, separator, results].into()
        };

        let overlay_box = container(inner)
            .width(Length::Fixed(520.0))
            .max_height(440.0)
            .style(file_finder_panel_style);

        let backdrop = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                    ..Default::default()
                }),
        )
        .on_press(Message::EscapePressed);

        stack![backdrop, center(opaque(overlay_box))].into()
    }

    pub(super) fn view_command_palette_overlay(&self) -> Element<'_, Message> {
        use iced::widget::{center, opaque, stack, Space};

        let input = ui_text_input("> Type a command...", &self.command_palette.input)
            .id(self.command_palette_input_id.clone())
            .on_input(Message::CommandPaletteQueryChanged)
            .size(text_lg())
            .padding(iced::Padding {
                top: space_4(),
                right: 18.0,
                bottom: space_4(),
                left: 18.0,
            })
            .style(search_input_style)
            .width(Length::Fill);

        let mut items: Vec<Element<'_, Message>> = Vec::new();
        for (idx, cmd) in self.command_palette.filtered_commands.iter().enumerate() {
            let is_selected = idx == self.command_palette_selected;
            let cmd_name = cmd.name.clone();
            let shortcut_text = cmd.description.clone();

            items.push(
                button(
                    row![
                        ui_text(&cmd.name).size(text_md()).color(if is_selected {
                            theme().text_primary
                        } else {
                            theme().text_muted
                        }),
                        iced::widget::Space::new().width(Length::Fill),
                        ui_text(shortcut_text).size(text_xs()).color(theme().text_dim),
                    ]
                    .align_y(iced::Alignment::Center),
                )
                .style(file_finder_item_style(is_selected))
                .on_press(Message::CommandPaletteSelect(cmd_name))
                .padding(iced::Padding {
                    top: 7.0,
                    right: 10.0,
                    bottom: 7.0,
                    left: 10.0,
                })
                .width(Length::Fill)
                .into(),
            );
        }

        let has_results = !items.is_empty();
        let separator = container(Space::new())
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.07))),
                ..Default::default()
            });

        let inner: Element<'_, Message> = if has_results {
            let results_col = scrollable(column(items).spacing(2).padding(iced::Padding {
                top: 6.0,
                right: 6.0,
                bottom: 6.0,
                left: 6.0,
            }))
            .height(Length::Shrink);
            column![input, separator, results_col].spacing(0).into()
        } else {
            input.into()
        };

        let overlay_box = container(inner)
            .width(Length::Fixed(520.0))
            .max_height(440.0)
            .style(file_finder_panel_style);

        let backdrop = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(|_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, 0.45))),
                    ..Default::default()
                }),
        )
        .on_press(Message::ToggleCommandPalette);

        stack![backdrop, center(opaque(overlay_box))].into()
    }

    pub(super) fn view_find_replace_panel(&self) -> Element<'_, Message> {
        let find_input = ui_text_input("Find...", &self.find_replace.find_text)
            .id(self.find_input_id.clone())
            .on_input(Message::FindQueryChanged)
            .size(text_md())
            .padding(iced::Padding {
                top: space_2(),
                right: space_3(),
                bottom: space_2(),
                left: space_3(),
            })
            .style(search_input_style)
            .width(Length::Fill);

        let replace_input = ui_text_input("Replace...", &self.find_replace.replace_text)
            .id(self.replace_input_id.clone())
            .on_input(Message::ReplaceQueryChanged)
            .size(text_md())
            .padding(iced::Padding {
                top: space_2(),
                right: space_3(),
                bottom: space_2(),
                left: space_3(),
            })
            .style(search_input_style)
            .width(Length::Fill);

        let match_info = ui_text(self.find_replace.match_status())
            .size(text_xs())
            .color(theme().text_dim);

        let case_btn = button(
            ui_text(if self.find_replace.case_sensitive {
                "Aa"
            } else {
                "aa"
            })
            .size(text_xs()),
        )
        .on_press(Message::ToggleCaseSensitive)
        .style(tab_close_button_style)
        .padding(iced::Padding {
            top: 3.0,
            right: 6.0,
            bottom: 3.0,
            left: 6.0,
        });

        let prev_btn = button(ui_text("↑").size(text_sm()))
            .on_press(Message::FindPrev)
            .style(tab_close_button_style)
            .padding(iced::Padding {
                top: 3.0,
                right: 6.0,
                bottom: 3.0,
                left: 6.0,
            });

        let next_btn = button(ui_text("↓").size(text_sm()))
            .on_press(Message::FindNext)
            .style(tab_close_button_style)
            .padding(iced::Padding {
                top: 3.0,
                right: 6.0,
                bottom: 3.0,
                left: 6.0,
            });

        let replace_btn = button(ui_text("Replace").size(text_xs()).color(theme().text_muted))
            .on_press(Message::ReplaceOne)
            .style(tab_close_button_style)
            .padding(iced::Padding {
                top: 3.0,
                right: space_2(),
                bottom: 3.0,
                left: space_2(),
            });

        let replace_all_btn = button(ui_text("All").size(text_xs()).color(theme().text_muted))
            .on_press(Message::ReplaceAll)
            .style(tab_close_button_style)
            .padding(iced::Padding {
                top: 3.0,
                right: space_2(),
                bottom: 3.0,
                left: space_2(),
            });

        let close_btn = button(ui_text("✕").size(text_sm()).color(theme().text_muted))
            .on_press(Message::ToggleFindReplace)
            .style(tab_close_button_style)
            .padding(iced::Padding {
                top: 3.0,
                right: 6.0,
                bottom: 3.0,
                left: 6.0,
            });

        let find_row = row![find_input, match_info, case_btn, prev_btn, next_btn, close_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        let replace_row = row![replace_input, replace_btn, replace_all_btn]
            .spacing(6)
            .align_y(iced::Alignment::Center);

        container(column![find_row, replace_row].spacing(6))
            .padding(iced::Padding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            })
            .width(Length::Fill)
            .style(|_theme| container::Style {
                background: Some(Background::Color(theme().bg_secondary)),
                border: iced::Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.06),
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            })
            .into()
    }
}

/// Colours for one kind of toast.
#[derive(Debug, Clone, Copy)]
struct ToastPalette {
    icon: &'static str,
    icon_color: Color,
    icon_background: Color,
    icon_border: Color,
    text: Color,
    dismiss: Color,
    background: Color,
    border: Color,
}

impl ToastPalette {
    fn for_kind(kind: crate::app::NotificationKind) -> Self {
        match kind {
            crate::app::NotificationKind::Success => Self {
                icon: "✓",
                icon_color: Color::from_rgb(0.40, 0.90, 0.55),
                icon_background: Color::from_rgba(0.30, 0.85, 0.50, 0.15),
                icon_border: Color::from_rgba(0.35, 0.88, 0.52, 0.35),
                text: Color::from_rgb(0.85, 0.97, 0.88),
                dismiss: Color::from_rgba(0.65, 0.90, 0.70, 0.7),
                background: Color::from_rgba(0.07, 0.20, 0.10, 0.96),
                border: Color::from_rgba(0.30, 0.78, 0.45, 0.40),
            },
            crate::app::NotificationKind::Info => {
                let colors = theme();
                Self {
                    icon: "i",
                    icon_color: colors.info,
                    icon_background: colors.info.scale_alpha(0.15),
                    icon_border: colors.info.scale_alpha(0.35),
                    text: colors.text_primary,
                    dismiss: colors.text_muted,
                    background: Color {
                        a: 0.97,
                        ..colors.bg_secondary
                    },
                    border: colors.border_subtle,
                }
            },
            crate::app::NotificationKind::Error => Self {
                icon: "!",
                icon_color: Color::from_rgb(0.98, 0.50, 0.55),
                icon_background: Color::from_rgba(0.95, 0.35, 0.42, 0.15),
                icon_border: Color::from_rgba(0.95, 0.40, 0.45, 0.35),
                text: Color::from_rgb(0.98, 0.88, 0.89),
                dismiss: Color::from_rgba(0.95, 0.70, 0.72, 0.7),
                background: Color::from_rgba(0.22, 0.07, 0.09, 0.96),
                border: Color::from_rgba(0.85, 0.35, 0.40, 0.45),
            },
        }
    }
}
