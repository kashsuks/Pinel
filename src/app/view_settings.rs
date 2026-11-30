use iced::widget::column;

use super::*;

impl App {
    pub(super) fn view_command_input_bar(&self) -> Element<'_, Message> {
        let input = ui_text_input(":", &self.command_input.input)
            .id(self.command_input_id.clone())
            .on_input(Message::CommandInputChanged)
            .on_submit(Message::CommandInputSubmit)
            .size(14)
            .padding(iced::Padding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            })
            .style(search_input_style)
            .width(Length::Fill);

        container(input)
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

    pub(super) fn view_settings_panel(&self) -> Element<'_, Message> {
        iced::widget::responsive(|size| self.view_settings_layout(size.width < 700.0)).into()
    }

    fn view_settings_layout(&self, compact: bool) -> Element<'_, Message> {
        use iced::widget::Space;

        #[cfg(feature = "unstable-comet")]
        let mut sections = vec![
            ("general", "General"),
            ("preferences", "Preferences"),
            ("providers", "Providers"),
            ("wakatime", "WakaTime"),
            ("plugins", "Plugins"),
        ];
        #[cfg(feature = "unstable-comet")]
        sections.push(("developer", "Developer"));
        #[cfg(not(feature = "unstable-comet"))]
        let sections = vec![
            ("general", "General"),
            ("preferences", "Preferences"),
            ("providers", "Providers"),
            ("wakatime", "WakaTime"),
            ("plugins", "Plugins"),
        ];

        let nav_items: Vec<Element<'_, Message>> = sections
            .into_iter()
            .map(|(key, label)| {
                let is_active = self.settings_section == key;
                let label_color = if is_active {
                    theme().text_primary
                } else {
                    theme().text_muted
                };
                let bg = if is_active {
                    Some(Background::Color(theme().bg_secondary))
                } else {
                    None
                };

                button(ui_text(label).size(text_md()).color(label_color))
                    .on_press(Message::SettingsNavigate(key.to_string()))
                    .style(move |_theme, _status| button::Style {
                        background: bg,
                        border: iced::Border::default(),
                        text_color: label_color,
                        ..Default::default()
                    })
                    .padding(iced::Padding {
                        top: space_2(),
                        right: space_4(),
                        bottom: space_2(),
                        left: space_4(),
                    })
                    .width(Length::Fill)
                    .into()
            })
            .collect();

        let nav_header = ui_text("Settings").size(14).color(theme().text_primary);

        let close_btn = button(ui_text("×").size(16).color(theme().text_muted))
            .on_press(Message::ToggleSettings)
            .style(|_theme, _status| button::Style {
                background: None,
                border: iced::Border::default(),
                text_color: theme().text_muted,
                ..Default::default()
            })
            .padding(iced::Padding {
                top: 2.0,
                right: space_2(),
                bottom: 2.0,
                left: space_2(),
            });

        let nav_top = row![nav_header, Space::new().width(Length::Fill), close_btn]
            .align_y(iced::Alignment::Center)
            .padding(iced::Padding {
                top: space_3(),
                right: space_3(),
                bottom: space_2(),
                left: space_4(),
            });

        let separator = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        let mut nav_col_items: Vec<Element<'_, Message>> = vec![nav_top.into(), separator.into()];
        nav_col_items.extend(nav_items);

        let nav_sidebar = container(scrollable(column(nav_col_items).spacing(2).padding(
            iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: space_2(),
                left: 0.0,
            },
        )))
        .width(if compact {
            Length::Fill
        } else {
            Length::Fixed(220.0)
        })
        .height(if compact {
            Length::Fixed(160.0)
        } else {
            Length::Fill
        })
        .style(|_theme| container::Style {
            background: Some(Background::Color(theme().bg_secondary)),
            ..Default::default()
        });

        let content_view: Element<'_, Message> = match self.settings_section.as_str() {
            "general" => self.view_settings_general(),
            "preferences" => self.view_settings_preferences(),
            "providers" => self.view_settings_providers(),
            "wakatime" => self.view_settings_wakatime(),
            "plugins" => self.view_settings_plugins(),
            #[cfg(feature = "unstable-comet")]
            "developer" => self.view_settings_developer(),
            _ => self.view_settings_general(),
        };

        let content_area = container(scrollable(
            container(content_view)
                .padding(iced::Padding {
                    top: 24.0,
                    right: if compact {
                        12.0
                    } else {
                        32.0
                    },
                    bottom: 24.0,
                    left: if compact {
                        12.0
                    } else {
                        32.0
                    },
                })
                .width(Length::Fill),
        ))
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|_theme| container::Style {
            background: Some(Background::Color(theme().bg_editor)),
            text_color: Some(theme().text_primary),
            ..Default::default()
        });

        let vert_sep = container(Space::new().width(Length::Fixed(1.0)).height(Length::Fill))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        if compact {
            column![nav_sidebar, content_area]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        } else {
            row![nav_sidebar, vert_sep, content_area]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        }
    }

    pub(super) fn view_settings_general(&self) -> Element<'_, Message> {
        use iced::widget::Space;

        let heading = ui_text("General").size(18).color(theme().text_primary);
        let desc = ui_text("General application settings and information.")
            .size(text_sm())
            .color(theme().text_muted);

        let separator = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        let version_row = row![
            ui_text("Version")
                .size(text_md())
                .color(theme().text_muted)
                .width(Length::Fixed(140.0)),
            ui_text(crate::features::updater::CURRENT_VERSION)
                .size(text_md())
                .color(theme().text_primary),
        ]
        .spacing(space_3())
        .align_y(iced::Alignment::Center);

        let app_name_row = row![
            ui_text("Application")
                .size(text_md())
                .color(theme().text_muted)
                .width(Length::Fixed(140.0)),
            ui_text("Pinel Editor").size(text_md()).color(theme().text_primary),
        ]
        .spacing(space_3())
        .align_y(iced::Alignment::Center);

        let framework_row = row![
            ui_text("Framework")
                .size(text_md())
                .color(theme().text_muted)
                .width(Length::Fixed(140.0)),
            ui_text("iced 0.14").size(text_md()).color(theme().text_primary),
        ]
        .spacing(space_3())
        .align_y(iced::Alignment::Center);

        column![
            heading,
            desc,
            separator,
            app_name_row,
            version_row,
            framework_row,
            Space::new().height(space_2()),
            ui_text("Updates").size(text_lg()).color(theme().text_primary),
            iced::widget::checkbox(!self.update_state.disabled)
                .label("Automatically check for updates")
                .text_size(text_md())
                .size(18)
                .spacing(space_2())
                .style(settings_update_checkbox_style)
                .on_toggle(Message::ToggleAutomaticUpdates),
            row![
                button(
                    ui_text(if self.update_check_in_flight {
                        "Checking…"
                    } else {
                        "Check for updates"
                    })
                    .size(text_md())
                )
                .style(settings_action_style)
                .padding([6, 10])
                .on_press_maybe((!self.update_check_in_flight).then_some(Message::CheckForUpdate)),
                button(ui_text("What's New →").size(text_md()))
                    .style(settings_action_style)
                    .padding([6, 10])
                    .on_press(Message::ShowReleaseNotes),
            ]
            .spacing(space_2()),
            ui_text(&self.update_status).size(text_sm()).color(theme().text_muted)
        ]
        .spacing(space_3())
        .width(Length::Fill)
        .into()
    }

    fn view_typography_preferences(&self) -> Element<'_, Message> {
        let prefs = &self.editor_preferences;
        let control = |label: &'static str, value: String, decrease, increase| {
            column![
                ui_text(label).size(text_md()).color(theme().text_primary),
                row![
                    button(ui_text("−").size(text_lg()))
                        .style(settings_action_style)
                        .on_press(decrease)
                        .padding([4, 12]),
                    ui_text(value).size(text_md()).color(theme().text_primary).width(80).center(),
                    button(ui_text("+").size(text_lg()))
                        .style(settings_action_style)
                        .on_press(increase)
                        .padding([4, 12]),
                ]
                .spacing(space_2())
                .align_y(iced::Alignment::Center),
            ]
            .spacing(space_1())
        };
        column![
            ui_text("Text and display").size(text_lg()).color(theme().text_primary),
            ui_text("Changes preview immediately. Use Save Preferences to keep them.")
                .size(text_sm())
                .color(theme().text_muted),
            control(
                "UI zoom",
                format!("{:.0}%", prefs.ui_scale * 100.0),
                Message::SettingsUiScaleChanged(prefs.ui_scale - 0.1),
                Message::SettingsUiScaleChanged(prefs.ui_scale + 0.1)
            ),
            control(
                "Editor text size",
                format!("{:.0} px", prefs.editor_font_size),
                Message::SettingsEditorFontSizeChanged(prefs.editor_font_size - 1.0),
                Message::SettingsEditorFontSizeChanged(prefs.editor_font_size + 1.0)
            ),
            control(
                "Terminal text size",
                format!("{:.0} px", prefs.terminal_font_size),
                Message::SettingsTerminalFontSizeChanged(prefs.terminal_font_size - 1.0),
                Message::SettingsTerminalFontSizeChanged(prefs.terminal_font_size + 1.0)
            ),
            column![
                ui_text("UI font family").size(text_md()),
                ui_text_input("SF Pro or an installed font family", &prefs.ui_font_family)
                    .on_input(|value| Message::SettingsAppearanceChanged("ui_font_family", prefs::OptionValue::Text(value)))
                    .font(appearance().ui_font),
                ui_text("Code and terminal font family").size(text_md()),
                ui_text_input("Fira Code or monospace", &prefs.code_font_family)
                    .on_input(|value| Message::SettingsAppearanceChanged("code_font_family", prefs::OptionValue::Text(value)))
                    .font(appearance().ui_font),
                ui_text("Installed fonts are resolved by family name; unavailable fonts use system fallback.")
                    .size(text_sm()).color(theme().text_muted),
            ].spacing(space_2()),
            control(
                "UI text size",
                format!("{:.0}%", prefs.ui_text_scale * 100.0),
                appearance_number("ui_text_scale", prefs.ui_text_scale - 0.1, 0.8, 1.5),
                appearance_number("ui_text_scale", prefs.ui_text_scale + 0.1, 0.8, 1.5)
            ),
            control(
                "Code line height",
                format!("{:.1}×", prefs.code_line_height),
                appearance_number("code_line_height", prefs.code_line_height - 0.1, 1.0, 2.5),
                appearance_number("code_line_height", prefs.code_line_height + 0.1, 1.0, 2.5)
            ),
            control(
                "Spacing",
                format!("{:.0}%", prefs.spacing_scale * 100.0),
                appearance_number("spacing_scale", prefs.spacing_scale - 0.1, 0.5, 2.0),
                appearance_number("spacing_scale", prefs.spacing_scale + 0.1, 0.5, 2.0)
            ),
            control(
                "Corner radius",
                format!("{:.0}%", prefs.radius_scale * 100.0),
                appearance_number("radius_scale", prefs.radius_scale - 0.1, 0.0, 2.0),
                appearance_number("radius_scale", prefs.radius_scale + 0.1, 0.0, 2.0)
            ),
            control(
                "Sidebar width",
                format!("{:.0} px", prefs.sidebar_width),
                appearance_number("sidebar_width", prefs.sidebar_width - 20.0, 220.0, 500.0),
                appearance_number("sidebar_width", prefs.sidebar_width + 20.0, 220.0, 500.0)
            ),
            row![
                ui_text("File icons").size(text_md()),
                iced::widget::pick_list(
                    ["default", "minimal"], Some(prefs.icon_theme.as_str()),
                    |value| Message::SettingsAppearanceChanged("icon_theme", prefs::OptionValue::Text(value.into())),
                ).font(appearance().ui_font),
            ].spacing(space_2()),
            column![
                ui_text("Code text weight").size(text_md()).color(theme().text_primary),
                button(
                    ui_text(if prefs.medium_code_font {
                        "Medium"
                    } else {
                        "Regular"
                    })
                    .size(text_md())
                )
                .style(settings_action_style)
                .on_press(Message::SettingsToggleCodeWeight)
                .padding([8, 12]),
            ]
            .spacing(space_1()),
        ]
        .spacing(space_3())
        .into()
    }

    pub(super) fn view_settings_preferences(&self) -> Element<'_, Message> {
        use iced::widget::Space;

        let heading = ui_text("Preferences").size(18).color(theme().text_primary);
        let desc = ui_text("Configure editor behavior, formatting, and appearance.")
            .size(text_sm())
            .color(theme().text_muted);

        let separator = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        let tab_size_row = row![
            column![
                ui_text("Tab Size").size(text_md()).color(theme().text_muted),
                ui_text("Number of spaces per indentation level")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            ui_text_input("4", &self.editor_preferences.tab_size.to_string())
                .on_input(Message::SettingsTabSizeChanged)
                .size(text_md())
                .align_x(iced::Alignment::Center)
                .padding(settings_control_padding())
                .style(settings_input_style)
                .width(Length::Fixed(80.0)),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let spaces_label = if self.editor_preferences.use_spaces {
            "Spaces"
        } else {
            "Tabs"
        };
        let spaces_row = row![
            column![
                ui_text("Indent Using").size(text_md()).color(theme().text_muted),
                ui_text("Choose between spaces or tabs for indentation")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(spaces_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleUseSpaces)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let auto_indent_label = if self.editor_preferences.auto_indent_enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let auto_indent_row = row![
            column![
                ui_text("Auto-Indent").size(text_md()).color(theme().text_muted),
                ui_text("Copy the previous line's indentation on Enter")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(auto_indent_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleAutoIndent)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let show_whitespace_label = if self.editor_preferences.show_whitespace {
            "Enabled"
        } else {
            "Disabled"
        };
        let show_whitespace_row = row![
            column![
                ui_text("Show Whitespace").size(text_md()).color(theme().text_muted),
                ui_text("Draw spaces as \u{b7} and tabs as \u{2192}")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(show_whitespace_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleShowWhitespace)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let show_breadcrumbs_label = if self.editor_preferences.show_breadcrumbs {
            "Enabled"
        } else {
            "Disabled"
        };
        let show_breadcrumbs_row = row![
            column![
                ui_text("Show Breadcrumbs").size(text_md()).color(theme().text_muted),
                ui_text("Project, file and symbol path under the tab bar")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(show_breadcrumbs_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleShowBreadcrumbs)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let vim_mode_label = if self.editor_preferences.vim_mode_enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let vim_mode_row = row![
            column![
                ui_text("Vim Mode").size(text_md()).color(theme().text_muted),
                ui_text("Start new tabs in Vim mode (toggle per-tab with Ctrl+Alt+V)")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(vim_mode_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleVimMode)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let discord_rpc_label = if self.editor_preferences.discord_rpc_enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let discord_rpc_row = row![
            column![
                ui_text("Discord Rich Presence").size(text_md()).color(theme().text_muted),
                ui_text("Show the file you're editing as your Discord status")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(discord_rpc_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleDiscordRpc)
                .style(|_theme, _stats| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let restore_session_label = if self.editor_preferences.restore_session_enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let restore_session_row = row![
            column![
                ui_text("Restore Last Session").size(text_md()).color(theme().text_muted),
                ui_text("Reopen the last folder, tabs, and cursor positions on launch")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(restore_session_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleRestoreSession)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let autosave_label = if self.editor_preferences.autosave_enabled {
            "Enabled"
        } else {
            "Disabled"
        };

        let autosave_toggle_row = row![
            column![
                ui_text("Autosave").size(text_md()).color(theme().text_muted),
                ui_text("Automatically save modified files")
                    .size(text_xs())
                    .color(theme().text_muted)
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(autosave_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleAutosave)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let autosave_interval_row = row![
            column![
                ui_text("Autosave Interval").size(text_md()).color(theme().text_muted),
                ui_text("Delay in milliseconds before autosaving (30-1000)")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            ui_text_input(
                "300",
                &self.editor_preferences.autosave_interval_ms.to_string()
            )
            .on_input(Message::SettingsAutosaveIntervalChanged)
            .size(text_md())
            .align_x(iced::Alignment::Center)
            .padding(settings_control_padding())
            .style(settings_input_style)
            .width(Length::Fixed(100.0)),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let tab_drag_label = if self.editor_preferences.tab_drag_floating {
            "Floating"
        } else {
            "Static"
        };
        let tab_drag_row = row![
            column![
                ui_text("Tab Drag Style").size(text_md()).color(theme().text_muted),
                ui_text("Floating: ghost follows cursor  ·  Static: tabs shift live")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(ui_text(tab_drag_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleTabDragFloating)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let line_number_width_row = row![
            column![
                ui_text("Line Number Width").size(text_md()).color(theme().text_muted),
                ui_text("Gutter width in pixels (20\u{2013}120)")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            ui_text_input("40", &self.editor_preferences.line_number_width.to_string())
                .on_input(Message::SettingsLineNumberWidthChanged)
                .size(text_md())
                .align_x(iced::Alignment::Center)
                .padding(settings_control_padding())
                .style(settings_input_style)
                .width(Length::Fixed(80.0)),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let all_themes: Vec<&str> = self.theme_names.iter().map(String::as_str).collect();

        let dropdown_trigger = button(
            row![
                ui_text(&self.active_theme_name).size(text_md()).color(theme().text_primary),
                Space::new().width(Length::Fill),
                ui_text(if self.theme_dropdown_open {
                    "▲"
                } else {
                    "▼"
                })
                .size(text_xs())
                .color(theme().text_muted),
            ]
            .align_y(iced::Alignment::Center),
        )
        .on_press(Message::SettingsNavigate(
            "__toggle_theme_dropdown__".to_string(),
        ))
        .style(|_theme, _status| button::Style {
            background: Some(Background::Color(theme().bg_secondary)),
            border: iced::Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
                width: 1.0,
                radius: radius_sm().into(),
            },
            text_color: theme().text_primary,
            ..Default::default()
        })
        .padding(iced::Padding {
            top: space_2(),
            right: space_3(),
            bottom: space_2(),
            left: 14.0,
        })
        .width(Length::Fixed(220.0));

        let mut dropdown_items: Vec<Element<'_, Message>> = vec![dropdown_trigger.into()];
        if self.theme_dropdown_open {
            for name in &all_themes {
                let is_active = self.active_theme_name == *name;
                let item_color = if is_active {
                    theme().accent
                } else {
                    theme().text_muted
                };
                let item_bg = if is_active {
                    Some(Background::Color(theme().accent.scale_alpha(0.15)))
                } else {
                    Some(Background::Color(theme().bg_secondary))
                };
                let name_str = name.to_string();
                let item = button(
                    row![
                        ui_text(if is_active {
                            "●"
                        } else {
                            "○"
                        })
                        .size(text_xs())
                        .color(item_color),
                        ui_text(*name).size(text_md()).color(item_color),
                    ]
                    .spacing(space_2())
                    .align_y(iced::Alignment::Center),
                )
                .on_press(if *name == "Custom (theme.lua)" {
                    Message::SettingsReloadTheme
                } else {
                    Message::SettingsSelectTheme(name_str)
                })
                .style(move |_theme, _status| button::Style {
                    background: item_bg,
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.06),
                        width: 1.0,
                        radius: 0.0.into(),
                    },
                    text_color: item_color,
                    ..Default::default()
                })
                .padding(iced::Padding {
                    top: 7.0,
                    right: 14.0,
                    bottom: 7.0,
                    left: 14.0,
                })
                .width(Length::Fixed(220.0));
                dropdown_items.push(item.into());
            }
        }

        let theme_row = row![
            column![
                ui_text("Color Theme").size(text_md()).color(theme().text_muted),
                ui_text("Select a color theme for the editor")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            column(dropdown_items).spacing(0).width(Length::Fixed(220.0)),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Start);

        let follow_system = self.editor_preferences.follow_system_appearance;
        let follow_system_row = row![
            column![
                ui_text("Match System Appearance").size(text_md()).color(theme().text_muted),
                ui_text("Switch between a light and a dark theme with your system")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            button(
                ui_text(if follow_system {
                    "Enabled"
                } else {
                    "Disabled"
                })
                .size(text_md())
                .color(theme().text_primary)
            )
            .on_press(Message::SettingsToggleFollowSystemAppearance)
            .style(|_theme, _status| button::Style {
                background: Some(Background::Color(theme().bg_secondary)),
                border: iced::Border {
                    color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                    width: 1.0,
                    radius: 4.0.into(),
                },
                text_color: theme().text_primary,
                ..Default::default()
            })
            .padding(settings_control_padding()),
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let appearance_picker = |label: &'static str,
                                 hint: &'static str,
                                 selected: &str,
                                 on_select: fn(String) -> Message|
         -> Element<'_, Message> {
            row![
                column![
                    ui_text(label).size(text_md()).color(theme().text_muted),
                    ui_text(hint).size(text_xs()).color(theme().text_muted),
                ]
                .spacing(2)
                .width(Length::FillPortion(2)),
                iced::widget::pick_list(
                    self.theme_names.clone(),
                    Some(selected.to_string()),
                    on_select,
                )
                .text_size(text_md())
                .width(Length::Fixed(220.0)),
            ]
            .spacing(space_4())
            .align_y(iced::Alignment::Center)
            .into()
        };

        // While following the system, the light/dark pair replaces the single
        // theme choice so it's clear which setting is in control.
        let theme_choice: Element<'_, Message> = if follow_system {
            column![
                appearance_picker(
                    "Light Theme",
                    "Used when the system is in light mode",
                    &self.editor_preferences.light_theme_name,
                    Message::SettingsSelectLightTheme,
                ),
                appearance_picker(
                    "Dark Theme",
                    "Used when the system is in dark mode",
                    &self.editor_preferences.dark_theme_name,
                    Message::SettingsSelectDarkTheme,
                ),
            ]
            .spacing(space_3())
            .into()
        } else {
            theme_row.into()
        };

        let save_btn =
            button(ui_text("Save Preferences").size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsSavePreferences)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().accent.scale_alpha(0.2))),
                    border: iced::Border {
                        color: theme().accent.scale_alpha(0.4),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(iced::Padding {
                    top: space_2(),
                    right: 20.0,
                    bottom: space_2(),
                    left: 20.0,
                });

        column![
            heading,
            desc,
            separator,
            self.view_typography_preferences(),
            tab_size_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            spaces_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            auto_indent_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            show_whitespace_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            show_breadcrumbs_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            vim_mode_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            discord_rpc_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            restore_session_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            autosave_toggle_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            autosave_interval_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            line_number_width_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            tab_drag_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            follow_system_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            theme_choice,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            Space::new().height(Length::Fixed(8.0)),
            save_btn,
        ]
        .spacing(space_3())
        .width(Length::Fill)
        .into()
    }

    #[cfg(feature = "unstable-comet")]
    pub(super) fn view_settings_developer(&self) -> Element<'_, Message> {
        use iced::widget::Space;

        let heading = ui_text("Developer").size(18).color(theme().text_primary);
        let desc = ui_text("Debug logging and development tools. Logs may contain sensitive data.")
            .size(text_sm())
            .color(theme().text_muted);

        let separator = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        let developer_mode_label = if self.editor_preferences.developer_mode {
            "Enabled"
        } else {
            "Disabled"
        };
        let developer_mode_btn =
            button(ui_text(developer_mode_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::SettingsToggleDeveloperMode)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(
                        if self.editor_preferences.developer_mode {
                            Color::from_rgba(0.2, 0.8, 0.2, 0.3)
                        } else {
                            theme().bg_secondary
                        },
                    )),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding());

        let developer_mode_row = row![
            column![
                ui_text("Developer Mode").size(text_md()).color(theme().text_muted),
                ui_text("Enable debug logging for LSP events and actions")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            developer_mode_btn,
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        let lsp_enabled_label = if self.lsp_enabled {
            "Enabled"
        } else {
            "Disabled"
        };
        let lsp_status_btn =
            button(ui_text(lsp_enabled_label).size(text_md()).color(theme().text_primary))
                .on_press(Message::ToggleLsp)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(if self.lsp_enabled {
                        Color::from_rgba(0.2, 0.8, 0.2, 0.3)
                    } else {
                        theme().bg_secondary
                    })),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding());

        let lsp_row = row![
            column![
                ui_text("LSP Support").size(text_md()).color(theme().text_muted),
                ui_text("Enable Language Server Protocol for autocompletion and hover")
                    .size(text_xs())
                    .color(theme().text_muted),
            ]
            .spacing(2)
            .width(Length::FillPortion(2)),
            lsp_status_btn,
        ]
        .spacing(space_4())
        .align_y(iced::Alignment::Center);

        // ── LSP server availability ──────────────────────────────────────────
        let server_status = crate::lsp_setup::lsp_server_status();

        let server_status_heading =
            ui_text("LSP Servers").size(text_md()).color(theme().text_muted);

        let server_status_desc = ui_text(
            "Language servers found on PATH. Install missing servers to enable LSP for those languages."
        )
        .size(text_xs())
        .color(theme().text_muted);

        let server_rows: Vec<Element<'_, Message>> = server_status
            .iter()
            .map(|(key, path_opt)| {
                let (icon, icon_color, status_text) = match path_opt {
                    Some(p) => (
                        "●",
                        Color::from_rgb(0.30, 0.85, 0.50),
                        p.to_string_lossy().into_owned(),
                    ),
                    None => (
                        "○",
                        Color::from_rgba(0.9, 0.4, 0.3, 0.85),
                        "not found on PATH".to_string(),
                    ),
                };
                row![
                    ui_text(icon).size(text_xs()).color(icon_color).width(Length::Fixed(14.0)),
                    ui_text(*key)
                        .size(text_sm())
                        .color(theme().text_muted)
                        .width(Length::Fixed(240.0)),
                    ui_text(status_text)
                        .size(text_xs())
                        .color(if path_opt.is_some() {
                            theme().text_muted
                        } else {
                            Color::from_rgba(0.9, 0.5, 0.35, 0.9)
                        })
                        .width(Length::Fill),
                ]
                .spacing(space_2())
                .align_y(iced::Alignment::Center)
                .into()
            })
            .collect();

        let server_status_panel = container(
            column(
                std::iter::once::<Element<'_, Message>>(server_status_heading.into())
                    .chain(std::iter::once::<Element<'_, Message>>(
                        server_status_desc.into(),
                    ))
                    .chain(server_rows)
                    .collect::<Vec<_>>(),
            )
            .spacing(6),
        )
        .padding(iced::Padding {
            top: 10.0,
            right: space_3(),
            bottom: 10.0,
            left: space_3(),
        })
        .width(Length::Fill)
        .style(|_theme| container::Style {
            background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.025))),
            border: iced::Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.06),
                width: 1.0,
                radius: radius_sm().into(),
            },
            ..Default::default()
        });

        let clear_logs_btn =
            button(ui_text("Clear Logs").size(text_md()).color(theme().text_primary))
                .on_press(Message::ClearDeveloperLogs)
                .style(|_theme, _status| button::Style {
                    background: Some(Background::Color(theme().bg_secondary)),
                    border: iced::Border {
                        color: Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    text_color: theme().text_primary,
                    ..Default::default()
                })
                .padding(settings_control_padding());

        let log_count = self.developer_logs.len();
        let logs_header = row![
            ui_text("Debug Logs").size(text_md()).color(theme().text_muted),
            Space::new().width(Length::Fill),
            ui_text(format!("{} entries", log_count))
                .size(text_xs())
                .color(theme().text_muted),
            clear_logs_btn,
        ]
        .align_y(iced::Alignment::Center);

        let log_entries: Vec<Element<'_, Message>> = self
            .developer_logs
            .iter()
            .rev()
            .take(50)
            .map(|(time, msg)| {
                let secs = time.elapsed().as_secs();
                let time_str = if secs < 60 {
                    format!("{}s", secs)
                } else if secs < 3600 {
                    format!("{}m", secs / 60)
                } else {
                    format!("{}h", secs / 3600)
                };
                let msg = msg.clone();
                let time_str = time_str.clone();
                container(row![
                    ui_text(time_str).size(text_xs()).color(theme().text_muted),
                    Space::new().width(Length::Fixed(8.0)),
                    ui_text(msg).size(text_xs()).color(theme().text_primary).width(Length::Fill),
                ])
                .padding(iced::Padding {
                    top: 2.0,
                    right: space_2(),
                    bottom: 2.0,
                    left: space_2(),
                })
                .style(|_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.02))),
                    ..Default::default()
                })
                .into()
            })
            .collect();

        let logs_panel: Element<'_, Message> = if log_entries.is_empty() {
            container(
                ui_text("No logs yet. Enable developer mode and trigger actions to see logs.")
                    .size(text_xs())
                    .color(theme().text_muted),
            )
            .padding(space_4())
            .into()
        } else {
            scrollable(column(log_entries).spacing(2)).height(Length::Fixed(300.0)).into()
        };

        column![
            heading,
            desc,
            separator,
            developer_mode_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            lsp_row,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            server_status_panel,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0))).style(
                |_theme| container::Style {
                    background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.03))),
                    ..Default::default()
                }
            ),
            Space::new().height(Length::Fixed(8.0)),
            logs_header,
            Space::new().height(Length::Fixed(8.0)),
            logs_panel,
        ]
        .spacing(space_3())
        .width(Length::Fill)
        .into()
    }

    pub(super) fn view_startup_page(&self) -> iced::Element<'_, Message> {
        use iced::{
            widget::{column, container, row, Space},
            Background, Color, Length,
        };

        use crate::theme::BUILTIN_THEMES;

        let themes_to_show = BUILTIN_THEMES;

        // allow the switch helper to toggle
        let toggle = |label: &'static str,
                      sublabel: &'static str,
                      on: bool,
                      msg: Message|
         -> iced::Element<'_, Message> {
            // draw the switch as a pill track with a round knob so the
            // on/off state reads from colour and knob position
            const TRACK_W: f32 = 36.0;
            const TRACK_H: f32 = 20.0;
            const KNOB: f32 = 14.0;
            const TRACK_PAD: f32 = (TRACK_H - KNOB) / 2.0;

            let knob = container(Space::new())
                .width(Length::Fixed(KNOB))
                .height(Length::Fixed(KNOB))
                .style(move |_t| container::Style {
                    background: Some(Background::Color(if on {
                        theme().bg_primary
                    } else {
                        theme().text_muted
                    })),
                    border: iced::Border {
                        radius: (KNOB / 2.0).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });

            let icon_container = container(knob)
                .width(Length::Fixed(TRACK_W))
                .height(Length::Fixed(TRACK_H))
                .padding(TRACK_PAD)
                .align_x(if on {
                    iced::alignment::Horizontal::Right
                } else {
                    iced::alignment::Horizontal::Left
                })
                .align_y(iced::alignment::Vertical::Center)
                .style(move |_t| {
                    let colors = theme();
                    container::Style {
                        background: Some(Background::Color(if on {
                            theme().accent
                        } else {
                            colors.bg_hover
                        })),
                        border: iced::Border {
                            radius: (TRACK_H / 2.0).into(),
                            width: if on {
                                0.0
                            } else {
                                1.0
                            },
                            color: colors.border_subtle,
                        },
                        ..Default::default()
                    }
                });
            iced::widget::button(
                row![
                    column![
                        ui_text(label).size(text_md()).color(theme().text_primary),
                        ui_text(sublabel).size(text_xs()).color(theme().text_muted),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    icon_container,
                ]
                .spacing(space_4())
                .align_y(iced::Alignment::Center),
            )
            .on_press(msg)
            .style(|_t, _s| iced::widget::button::Style {
                background: None,
                border: iced::Border::default(),
                text_color: Color::TRANSPARENT,
                ..Default::default()
            })
            .padding(iced::Padding {
                top: 10.0,
                right: space_4(),
                bottom: 10.0,
                left: space_4(),
            })
            .width(Length::Fill)
            .into()
        };

        let theme_items: Vec<iced::Element<'_, Message>> = themes_to_show
            .iter()
            .map(|&name| {
                let is_selected = self.startup_selected_theme == name;
                let border = if is_selected {
                    theme().accent
                } else {
                    Color::TRANSPARENT
                };
                let bg = if is_selected {
                    Color::from_rgba(theme().accent.r, theme().accent.g, theme().accent.b, 0.15)
                } else {
                    theme().bg_secondary
                };
                iced::widget::button(
                    row![
                        ui_text(if is_selected {
                            "●"
                        } else {
                            "○"
                        })
                        .size(text_xs())
                        .color(if is_selected {
                            theme().accent
                        } else {
                            theme().text_muted
                        }),
                        // dots sit under the name so long names don't wrap
                        // in the narrow two-column grid
                        column![
                            ui_text(name).size(text_md()).color(if is_selected {
                                theme().text_primary
                            } else {
                                theme().text_muted
                            }),
                            theme_swatch_dots(name),
                        ]
                        .spacing(space_1())
                        .width(Length::Fill),
                    ]
                    .spacing(space_2())
                    .align_y(iced::Alignment::Center),
                )
                .on_press(Message::StartupThemeSelected(name.to_string()))
                .style(move |_t, _s| iced::widget::button::Style {
                    background: Some(Background::Color(bg)),
                    border: iced::Border {
                        color: border,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    text_color: Color::TRANSPARENT,
                    ..Default::default()
                })
                .padding(iced::Padding {
                    top: space_2(),
                    right: 14.0,
                    bottom: space_2(),
                    left: 14.0,
                })
                .width(Length::Fill)
                .into()
            })
            .collect();

        let mut theme_rows: Vec<iced::Element<'_, Message>> = Vec::new();
        let mut iter = theme_items.into_iter().peekable();
        while iter.peek().is_some() {
            let a = iter.next().unwrap();
            if let Some(b) = iter.next() {
                theme_rows.push(row![a, b].spacing(space_2()).into());
            } else {
                theme_rows.push(row![a].spacing(space_2()).into());
            }
        }

        // one segmented control so exactly one editor mode is always chosen
        let mode_segment =
            |label: &'static str, selected: bool, msg: Message| -> iced::Element<'_, Message> {
                iced::widget::button(
                    container(ui_text(label).size(text_md()).color(if selected {
                        theme().on_accent
                    } else {
                        theme().text_muted
                    }))
                    .center_x(Length::Fill),
                )
                .on_press(msg)
                .style(move |_t, status| {
                    let background = if selected {
                        Some(Background::Color(theme().accent))
                    } else if matches!(status, iced::widget::button::Status::Hovered) {
                        Some(Background::Color(theme().bg_hover))
                    } else {
                        None
                    };
                    iced::widget::button::Style {
                        background,
                        border: iced::Border {
                            radius: 6.0.into(),
                            ..Default::default()
                        },
                        text_color: Color::TRANSPARENT,
                        ..Default::default()
                    }
                })
                .padding(iced::Padding {
                    top: space_2(),
                    right: space_3(),
                    bottom: space_2(),
                    left: space_3(),
                })
                .width(Length::Fill)
                .into()
            };

        let vim = self.startup_vim_mode;
        let editor_mode = column![
            container(
                row![
                    mode_segment("Standard", !vim, Message::StartupSetVimMode(false)),
                    mode_segment("Vim", vim, Message::StartupSetVimMode(true)),
                ]
                .spacing(space_1()),
            )
            .padding(space_1())
            .width(Length::Fill)
            .style(|_t| container::Style {
                background: Some(Background::Color(theme().bg_editor)),
                border: iced::Border {
                    color: theme().border_subtle,
                    width: 1.0,
                    radius: radius_lg().into(),
                },
                ..Default::default()
            }),
            ui_text(if vim {
                "hjkl navigation, normal/insert modes"
            } else {
                "Regular keyboard editing"
            })
            .size(text_xs())
            .color(theme().text_muted),
        ]
        .spacing(space_2());

        // text colour picked for contrast with the theme accent
        let continue_btn =
            iced::widget::button(ui_text("Get Started →").size(14).color(theme().on_accent))
                .on_press(Message::StartupPageDone)
                .style(|_t, status| iced::widget::button::Style {
                    background: Some(Background::Color(
                        if matches!(status, iced::widget::button::Status::Hovered) {
                            Color {
                                a: 0.85,
                                ..theme().accent
                            }
                        } else {
                            theme().accent
                        },
                    )),
                    border: iced::Border {
                        radius: 8.0.into(),
                        ..Default::default()
                    },
                    text_color: theme().on_accent,
                    ..Default::default()
                })
                .padding(iced::Padding {
                    top: space_3(),
                    right: 32.0,
                    bottom: space_3(),
                    left: 32.0,
                });

        let left_content = column![
            ui_text("Welcome to Pinel").size(28).color(theme().text_primary),
            ui_text("A lightweight editor built with Rust.")
                .size(text_md())
                .color(theme().text_muted),
            Space::new().height(Length::Fixed(24.0)),
            startup_code_sample(self.editor_preferences.code_font()),
            Space::new().height(Length::Fixed(16.0)),
            ui_text("Choose a theme").size(14).color(theme().text_muted),
            Space::new().height(Length::Fixed(8.0)),
            column(theme_rows).spacing(space_2()),
        ]
        .spacing(space_2())
        .width(Length::Fill);

        let left_panel = container(startup_centred(
            left_content.into(),
            STARTUP_LEFT_MAX_WIDTH,
            iced::Padding {
                top: 48.0,
                right: 32.0,
                bottom: 48.0,
                left: 48.0,
            },
        ))
        .width(Length::FillPortion(3))
        .height(Length::Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(theme().bg_editor)),
            ..Default::default()
        });

        let divider =
            container(Space::new())
                .width(Length::Fixed(1.0))
                .height(Length::Fill)
                .style(|_t| container::Style {
                    background: Some(Background::Color(theme().border_very_subtle)),
                    ..Default::default()
                });

        let right_content = column![
            ui_text("Editor Mode").size(14).color(theme().text_muted),
            editor_mode,
            Space::new().height(Length::Fixed(20.0)),
            ui_text("System").size(14).color(theme().text_muted),
            container(toggle(
                "Run on Startup",
                "Launch Pinel automatically at login",
                self.startup_run_on_startup,
                Message::StartupToggleRunOnStartup,
            ))
            .style(|_t| container::Style {
                background: Some(Background::Color(theme().bg_editor)),
                border: iced::Border {
                    color: theme().border_subtle,
                    width: 1.0,
                    radius: radius_lg().into(),
                },
                ..Default::default()
            })
            .width(Length::Fill),
        ]
        .spacing(space_2())
        .width(Length::Fill);

        // kept outside the scrollable so it stays pinned to the bottom right
        let footer = container(
            row![
                ui_text("or press Enter").size(text_xs()).color(theme().text_muted),
                continue_btn,
            ]
            .spacing(space_3())
            .align_y(iced::Alignment::Center),
        )
        .align_right(Length::Fill)
        .padding(iced::Padding {
            top: space_4(),
            right: 40.0,
            bottom: 32.0,
            left: 32.0,
        });

        let right_panel = container(column![
            startup_centred(
                right_content.into(),
                STARTUP_RIGHT_MAX_WIDTH,
                iced::Padding {
                    top: 48.0,
                    right: 40.0,
                    bottom: 0.0,
                    left: 32.0,
                },
            ),
            footer,
        ])
        .width(Length::FillPortion(2))
        .height(Length::Fill)
        .style(|_t| container::Style {
            background: Some(Background::Color(theme().bg_secondary)),
            ..Default::default()
        });

        container(row![left_panel, divider, right_panel].width(Length::Fill).height(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

/// Widest the startup page's theme list grows, so wide windows don't stretch it.
const STARTUP_LEFT_MAX_WIDTH: f32 = 560.0;

/// Widest the startup page's settings column grows.
const STARTUP_RIGHT_MAX_WIDTH: f32 = 420.0;

/// Centres startup page content in its panel, capped at `max_width`.
///
/// The scrollable is sized to its content, so the panel can centre it
/// vertically and it only scrolls once the window is too short.
fn startup_centred(
    content: iced::Element<'_, Message>,
    max_width: f32,
    padding: iced::Padding,
) -> iced::Element<'_, Message> {
    use iced::widget::{container, scrollable};

    let capped = container(content).max_width(max_width).padding(padding);
    container(scrollable(container(capped).center_x(Length::Fill)).width(Length::Fill))
        .center_y(Length::Fill)
        .width(Length::Fill)
        .into()
}

/// The snippet drawn on the startup page, one entry per line, each split
/// into `(text, scope)` tokens. `None` draws the token in the plain text
/// colour; a scope draws it in whatever colour the theme gives that scope.
const STARTUP_SAMPLE: &[&[(&str, Option<&str>)]] = &[
    &[("// a small taste of this theme", Some("comment"))],
    &[
        ("fn", Some("keyword")),
        (" ", None),
        ("greet", Some("entity.name.function")),
        ("(name: &", None),
        ("str", Some("entity.name.type")),
        (") -> ", None),
        ("String", Some("entity.name.type")),
        (" {", None),
    ],
    &[
        ("    ", None),
        ("let", Some("keyword")),
        (" count = ", None),
        ("3", Some("constant.numeric")),
        (";", None),
    ],
    &[
        ("    ", None),
        ("format!", Some("entity.name.function")),
        ("(", None),
        ("\"Hello, {name} x{count}\"", Some("string")),
        (")", None),
    ],
    &[("}", None)],
];

/// A read-only code sample highlighted with the active theme, so picking a
/// theme on the startup page shows what the editor will look like.
fn startup_code_sample<'a>(font: iced::Font) -> Element<'a, Message> {
    // read every colour up front instead of holding the theme lock while
    // building widgets
    let (plain, line_number, background, border) = {
        let colors = theme();
        (
            colors.editor_style.text_color,
            colors.editor_style.line_number_color,
            colors.editor_style.background,
            colors.border_subtle,
        )
    };

    let lines = STARTUP_SAMPLE.iter().enumerate().map(|(index, tokens)| {
        let spans: Vec<iced::widget::text::Span<'a, ()>> = tokens
            .iter()
            .map(|(token, scope)| {
                let color = scope.map_or(plain, |scope| theme().syntax_color(scope));
                iced::widget::text::Span::new(*token).color(color).font(font).size(text_sm())
            })
            .collect();
        row![
            container(
                ui_text((index + 1).to_string()).size(text_sm()).font(font).color(line_number)
            )
            .width(Length::Fixed(20.0))
            .align_right(Length::Fixed(20.0)),
            iced::widget::rich_text(spans),
        ]
        .spacing(space_3())
        .into()
    });

    container(iced::widget::Column::with_children(lines).spacing(2))
        .padding(space_4())
        .width(Length::Fill)
        .style(move |_t| container::Style {
            background: Some(Background::Color(background)),
            border: iced::Border {
                color: border,
                width: 1.0,
                radius: radius_lg().into(),
            },
            ..Default::default()
        })
        .into()
}

/// Diameter of one colour dot on a startup theme button.
const SWATCH_DOT_SIZE: f32 = 10.0;

/// A row of colour dots showing the background, accent and a few syntax
/// colours of the built-in theme `name`, so a theme can be judged before it
/// is picked. Empty for a name that is not a built-in theme.
fn theme_swatch_dots<'a>(name: &str) -> Element<'a, Message> {
    let Some(swatches) = crate::theme::builtin_theme_swatches(name) else {
        return iced::widget::Space::new().into();
    };
    let dots = swatches.into_iter().map(|color| {
        container(iced::widget::Space::new())
            .width(Length::Fixed(SWATCH_DOT_SIZE))
            .height(Length::Fixed(SWATCH_DOT_SIZE))
            .style(move |_t| container::Style {
                background: Some(Background::Color(color)),
                border: iced::Border {
                    // outline so a background dot close to the button's own
                    // colour still shows up
                    color: theme().border_subtle,
                    width: 1.0,
                    radius: (SWATCH_DOT_SIZE / 2.0).into(),
                },
                ..Default::default()
            })
            .into()
    });
    iced::widget::Row::with_children(dots).spacing(space_1()).into()
}

/// Padding shared by the settings toggle buttons and number inputs, so every
/// control on the right of a row is the same height.
fn settings_control_padding() -> iced::Padding {
    iced::Padding {
        top: 6.0,
        right: space_4(),
        bottom: 6.0,
        left: space_4(),
    }
}

/// A number field drawn as the same box as the settings toggle buttons, with
/// a brighter border while it is being edited.
fn settings_input_style(
    iced_theme: &iced::Theme,
    status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    let border_alpha = if matches!(status, iced::widget::text_input::Status::Focused { .. }) {
        0.24
    } else {
        0.08
    };
    iced::widget::text_input::Style {
        background: Background::Color(theme().bg_secondary),
        border: iced::Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, border_alpha),
            width: 1.0,
            radius: 4.0.into(),
        },
        ..search_input_style(iced_theme, status)
    }
}

// Keep these controls on Pinel's palette rather than Iced's default light theme.
fn settings_update_checkbox_style(
    _theme: &iced::Theme,
    status: iced::widget::checkbox::Status,
) -> iced::widget::checkbox::Style {
    use iced::widget::checkbox::Status;
    let colors = theme();
    let (checked, hovered, disabled) = match status {
        Status::Active { is_checked } => (is_checked, false, false),
        Status::Hovered { is_checked } => (is_checked, true, false),
        Status::Disabled { is_checked } => (is_checked, false, true),
    };
    iced::widget::checkbox::Style {
        background: Background::Color(if checked {
            colors.text_primary
        } else if hovered {
            colors.bg_hover
        } else {
            colors.bg_secondary
        }),
        icon_color: colors.bg_editor,
        border: iced::Border {
            color: if checked || hovered {
                colors.text_primary
            } else {
                colors.text_muted
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        text_color: Some(if disabled {
            colors.text_dim
        } else {
            colors.text_primary
        }),
    }
}

fn settings_action_style(_theme: &iced::Theme, status: button::Status) -> button::Style {
    let colors = theme();
    button::Style {
        background: match status {
            button::Status::Hovered => Some(colors.bg_hover.into()),
            button::Status::Pressed => Some(colors.bg_pressed.into()),
            _ => None,
        },
        text_color: if status == button::Status::Disabled {
            colors.text_dim
        } else {
            colors.text_primary
        },
        border: iced::Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// A bounded appearance adjustment from a Settings stepper.
fn appearance_number(name: &'static str, value: f32, min: f32, max: f32) -> Message {
    Message::SettingsAppearanceChanged(
        name,
        prefs::OptionValue::Number(f64::from(value.clamp(min, max))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_startup_sample_every_scope_is_coloured() {
        for name in crate::theme::BUILTIN_THEMES {
            let colors = crate::theme::builtin_theme(name);
            let plain = colors.editor_style.text_color;
            for (token, scope) in STARTUP_SAMPLE.iter().flat_map(|line| line.iter()) {
                if let Some(scope) = scope {
                    assert_ne!(
                        colors.syntax_color(scope),
                        plain,
                        "{token:?} ({scope}) is drawn as plain text in {name:?}"
                    );
                }
            }
        }
    }
}
