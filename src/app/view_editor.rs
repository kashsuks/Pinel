use frostmark::MarkWidget;
use iced::widget::column;

use super::*;
use crate::{
    features::{
        breadcrumbs::symbol_icon,
        icons::{get_file_icon, icon_handle},
        lsp::diagnostic_counts,
    },
    ui::{
        codicon::{self, Codicon},
        git_graph::truncate_subject,
    },
};

impl App {
    pub(super) fn view_search_panel(&self) -> Element<'_, Message> {
        let input = ui_text_input("Search across workspace...", &self.search_query)
            .id(self.search_input_id.clone())
            .on_input(Message::SearchQueryChanged)
            .style(search_input_style)
            .size(text_md())
            .padding(10)
            .width(Length::Fill);

        let mut content_col = column![input].spacing(6);

        if !self.search_results.is_empty() {
            let mut result_items: Vec<Element<'_, Message>> = Vec::new();

            for result in &self.search_results {
                result_items.push(
                    container(
                        ui_text(&result.file_name).size(text_xs()).color(theme().text_secondary),
                    )
                    .padding(iced::Padding {
                        top: 6.0,
                        right: 6.0,
                        bottom: 2.0,
                        left: 6.0,
                    })
                    .into(),
                );

                for m in result.matches.iter().take(3) {
                    let line_text = format!("  {}:  {}", m.line_number, m.line_content.trim());
                    let path = result.path.clone();
                    let line_num = m.line_number;

                    result_items.push(
                        button(ui_text(line_text).size(text_xs()).color(theme().text_muted))
                            .style(tree_button_style)
                            .on_press(Message::SearchResultClicked(path, line_num))
                            .padding(iced::Padding {
                                top: 3.0,
                                right: 6.0,
                                bottom: 3.0,
                                left: space_3(),
                            })
                            .width(Length::Fill)
                            .into(),
                    );
                }

                if result.matches.len() > 3 {
                    result_items.push(
                        container(
                            ui_text(format!("  ... and {} more", result.matches.len() - 3))
                                .size(text_xs())
                                .color(theme().text_muted),
                        )
                        .padding(iced::Padding {
                            top: 1.0,
                            right: 6.0,
                            bottom: 2.0,
                            left: space_3(),
                        })
                        .into(),
                    );
                }
            }

            let results_scroll = scrollable(column(result_items).spacing(1)).height(Length::Shrink);

            content_col = content_col.push(container(results_scroll).max_height(400.0));
        }

        container(content_col)
            .width(Length::Fixed(320.0))
            .padding(10)
            .style(search_panel_style)
            .into()
    }

    pub(super) fn view_editor(&self) -> Element<'_, Message> {
        if self.pending_sensitive_open.is_some() {
            return container(
                column![
                    ui_text("You are opening a sensitive file, continue?")
                        .size(18)
                        .color(theme().text_muted),
                    row![
                        button(ui_text("Yes").size(text_md()))
                            .on_press(Message::SensitiveFileOpenConfirm(true))
                            .padding(iced::Padding {
                                top: space_2(),
                                right: space_4(),
                                bottom: space_2(),
                                left: space_4(),
                            }),
                        button(ui_text("No").size(text_md()))
                            .on_press(Message::SensitiveFileOpenConfirm(false))
                            .padding(iced::Padding {
                                top: space_2(),
                                right: space_4(),
                                bottom: space_2(),
                                left: space_4(),
                            }),
                    ]
                    .spacing(space_3())
                    .align_y(iced::Alignment::Center),
                ]
                .spacing(space_4())
                .align_x(iced::Alignment::Center),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
        }

        if let Some(idx) = self.active_tab {
            if let Some(tab) = self.tabs.get(idx) {
                match &tab.kind {
                    TabKind::Editor { code_editor, .. } => {
                        let editor = container(code_editor.view().map(Message::CodeEditorEvent))
                            .width(Length::Fill)
                            .height(Length::Fill)
                            .style(|_theme| container::Style {
                                background: Some(iced::Background::Color(theme().bg_editor)),
                                ..Default::default()
                            });
                        let editor = mouse_area(editor).on_press(Message::FocusEditor);

                        let lsp_overlay = if self.lsp_enabled {
                            iced_code_editor::view_lsp_overlay(
                                &self.lsp_overlay,
                                code_editor,
                                &iced::Theme::CatppuccinMocha,
                                code_editor.font_size(),
                                code_editor.line_height(),
                                Message::LspOverlay,
                            )
                        } else {
                            container(iced::widget::Space::new()).into()
                        };

                        let show_panel = !self.lsp_enabled
                            && self.autocomplete.active
                            && !self.autocomplete.suggestions.is_empty();
                        let editor_stack: Element<'_, Message> = if show_panel {
                            // ── Purple autocomplete modal with navigation ───────────────────
                            let kind_color = |kind: &crate::autocomplete::types::SuggestionKind| {
                                use crate::autocomplete::types::SuggestionKind;
                                match kind {
                                    SuggestionKind::Keyword => Color::from_rgb(0.796, 0.651, 0.969),
                                    SuggestionKind::Function => {
                                        Color::from_rgb(0.000, 0.663, 1.000)
                                    },
                                    SuggestionKind::Method => Color::from_rgb(0.537, 0.863, 0.922),
                                    SuggestionKind::Type => Color::from_rgb(0.976, 0.886, 0.686),
                                    SuggestionKind::Constant => {
                                        Color::from_rgb(0.976, 0.886, 0.686)
                                    },
                                    SuggestionKind::Variable => {
                                        Color::from_rgb(0.706, 0.745, 0.996)
                                    },
                                    SuggestionKind::Property => {
                                        Color::from_rgb(0.000, 0.663, 1.000)
                                    },
                                    SuggestionKind::Module => Color::from_rgb(0.537, 0.863, 0.922),
                                    SuggestionKind::Macro => Color::from_rgb(0.000, 1.000, 0.824),
                                    SuggestionKind::Snippet => Color::from_rgb(0.976, 0.886, 0.686),
                                }
                            };

                            let accent_purple = Color::from_rgb(0.796, 0.651, 0.969);
                            let bg_modal = Color::from_rgb(0.149, 0.149, 0.212);
                            let bg_selected = Color::from_rgba(0.796, 0.651, 0.969, 0.18);
                            let divider = Color::from_rgba(1.0, 1.0, 1.0, 0.06);

                            let mut items: Vec<Element<'_, Message>> = Vec::new();
                            let visible_count = self.autocomplete.suggestions.len().min(8);

                            for (i, suggestion) in
                                self.autocomplete.suggestions.iter().take(visible_count).enumerate()
                            {
                                let is_selected = i == self.autocomplete.selected_index;
                                let ic = kind_color(&suggestion.kind);
                                let label_color = if is_selected {
                                    theme().text_primary
                                } else {
                                    theme().text_muted
                                };
                                let row_bg = if is_selected {
                                    Some(iced::Background::Color(bg_selected))
                                } else {
                                    None
                                };
                                items.push(
                                    container(
                                        row![
                                            container(
                                                ui_text(suggestion.kind.icon())
                                                    .size(text_xs())
                                                    .color(ic)
                                            )
                                            .width(Length::Fixed(20.0))
                                            .center_x(Length::Fixed(20.0)),
                                            ui_text(&suggestion.text)
                                                .size(text_md())
                                                .color(label_color),
                                            iced::widget::Space::new().width(Length::Fill),
                                            ui_text(
                                                format!("{:?}", suggestion.kind).to_lowercase()
                                            )
                                            .size(text_xs())
                                            .color(Color::from_rgba(ic.r, ic.g, ic.b, 0.65)),
                                        ]
                                        .spacing(6)
                                        .align_y(iced::Alignment::Center),
                                    )
                                    .padding(iced::Padding {
                                        top: space_1(),
                                        right: 10.0,
                                        bottom: space_1(),
                                        left: space_2(),
                                    })
                                    .width(Length::Fill)
                                    .style(move |_theme| container::Style {
                                        background: row_bg,
                                        border: iced::Border {
                                            color: Color::TRANSPARENT,
                                            width: 0.0,
                                            radius: 4.0.into(),
                                        },
                                        ..Default::default()
                                    })
                                    .into(),
                                );
                            }

                            // Navigation footer
                            items.push(
                                container(
                                    container(
                                        row![
                                            ui_text("↑↓").size(text_xs()).color(accent_purple),
                                            ui_text(" navigate · ")
                                                .size(text_xs())
                                                .color(theme().text_muted),
                                            ui_text("↵").size(text_xs()).color(accent_purple),
                                            ui_text(" accept · ")
                                                .size(text_xs())
                                                .color(theme().text_muted),
                                            ui_text("esc").size(text_xs()).color(accent_purple),
                                            ui_text(" dismiss")
                                                .size(text_xs())
                                                .color(theme().text_muted),
                                        ]
                                        .spacing(0)
                                        .align_y(iced::Alignment::Center),
                                    )
                                    .padding(iced::Padding {
                                        top: space_1(),
                                        right: space_2(),
                                        bottom: space_1(),
                                        left: space_2(),
                                    })
                                    .width(Length::Fill)
                                    .style(move |_theme| {
                                        container::Style {
                                            background: Some(iced::Background::Color(
                                                Color::from_rgba(0.796, 0.651, 0.969, 0.06),
                                            )),
                                            border: iced::Border {
                                                color: divider,
                                                width: 1.0,
                                                radius: 0.0.into(),
                                            },
                                            ..Default::default()
                                        }
                                    }),
                                )
                                .width(Length::Fill)
                                .into(),
                            );

                            let panel = container(column(items).spacing(1))
                                .padding(space_1())
                                .max_width(420.0)
                                .style(move |_theme| container::Style {
                                    background: Some(iced::Background::Color(bg_modal)),
                                    border: iced::Border {
                                        color: Color::from_rgba(
                                            accent_purple.r,
                                            accent_purple.g,
                                            accent_purple.b,
                                            0.35,
                                        ),
                                        width: 1.0,
                                        radius: 8.0.into(),
                                    },
                                    shadow: iced::Shadow {
                                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.6),
                                        offset: iced::Vector::new(0.0, 4.0),
                                        blur_radius: 20.0,
                                    },
                                    ..Default::default()
                                });

                            let cursor_pos = code_editor
                                .cursor_screen_position()
                                .unwrap_or(iced::Point::new(48.0, 20.0));
                            let x = cursor_pos.x.clamp(0.0, 500.0);
                            let y = (cursor_pos.y + code_editor.line_height()).clamp(0.0, 560.0);

                            let positioned_panel = container(panel)
                                .padding(iced::Padding {
                                    top: y,
                                    left: x,
                                    bottom: 0.0,
                                    right: 0.0,
                                })
                                .width(Length::Fill)
                                .height(Length::Fill);

                            stack![editor, positioned_panel, lsp_overlay]
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .into()
                        } else {
                            stack![editor, lsp_overlay]
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .into()
                        };

                        if let Some(preview) = self
                            .markdown_preview
                            .as_ref()
                            .filter(|preview| preview.source_path == tab.path)
                        {
                            let separator = container(ui_text(""))
                                .width(Length::Fixed(1.0))
                                .height(Length::Fill)
                                .style(|_theme| container::Style {
                                    background: Some(iced::Background::Color(Color::from_rgba(
                                        1.0, 1.0, 1.0, 0.08,
                                    ))),
                                    ..Default::default()
                                });

                            let preview_panel = container(
                                scrollable(
                                    container(
                                        MarkWidget::new(&preview.state)
                                            .style(frostmark::Style {
                                                text_color: Some(theme().text_primary),
                                                ..Default::default()
                                            })
                                            .on_clicking_link(Message::MarkdownPreviewLinkClicked),
                                    )
                                    .padding(space_4())
                                    .width(Length::Fill),
                                )
                                .height(Length::Fill),
                            )
                            .width(Length::FillPortion(1))
                            .height(Length::Fill)
                            .style(|_theme| container::Style {
                                background: Some(iced::Background::Color(theme().bg_secondary)),
                                ..Default::default()
                            });

                            return row![
                                container(editor_stack)
                                    .width(Length::FillPortion(1))
                                    .height(Length::Fill),
                                separator,
                                preview_panel,
                            ]
                            .height(Length::Fill)
                            .into();
                        }

                        return editor_stack;
                    },
                    TabKind::Preview { md_items } => {
                        return container(
                            scrollable(
                                markdown::view(
                                    md_items,
                                    markdown::Settings::with_style(markdown::Style::from_palette(
                                        iced::theme::Palette::CATPPUCCIN_MOCHA,
                                    )),
                                )
                                .map(Message::MarkdownLinkClicked),
                            )
                            .height(Length::Fill),
                        )
                        .padding(24)
                        .height(Length::Fill)
                        // Markdown body text inherits the renderer color, not its palette.
                        .style(|_| container::Style {
                            text_color: Some(theme().text_primary),
                            ..Default::default()
                        })
                        .into();
                    },
                    TabKind::Commit {
                        hash,
                        diff,
                        collapsed,
                        ..
                    } => {
                        return self.view_commit_tab(hash, diff.as_deref(), collapsed);
                    },
                    TabKind::Image { handle } => {
                        return container(
                            scrollable(
                                container(
                                    iced::widget::image::Image::new(handle.clone())
                                        .content_fit(iced::ContentFit::Contain),
                                )
                                .width(Length::Fill)
                                .height(Length::Fill)
                                .center_x(Length::Fill)
                                .center_y(Length::Fill),
                            )
                            .width(Length::Fill)
                            .height(Length::Fill),
                        )
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .style(|_theme| container::Style {
                            background: Some(iced::Background::Color(theme().bg_editor)),
                            ..Default::default()
                        })
                        .into();
                    },
                    #[cfg(feature = "video")]
                    TabKind::Video { player } => {
                        return container(
                            column![
                                // Video frame fills the space
                                container(
                                    iced_video_player::VideoPlayer::new(player)
                                        .width(Length::Fill)
                                        .height(Length::Fill)
                                        .content_fit(iced::ContentFit::Contain)
                                        .on_end_of_stream(Message::VideoEndOfStream)
                                        .on_new_frame(Message::VideoNewFrame)
                                )
                                .width(Length::Fill)
                                .height(Length::Fill),
                                // Playback controls bar
                                container(
                                    row![
                                        button(
                                            ui_text(if player.paused() {
                                                "▶"
                                            } else {
                                                "⏸"
                                            })
                                            .size(14)
                                            .color(theme().text_primary)
                                        )
                                        .on_press(Message::VideoTogglePause)
                                        .style(|_t, _s| button::Style {
                                            background: Some(iced::Background::Color(
                                                theme().bg_secondary,
                                            )),
                                            border: iced::Border {
                                                color: iced::Color::TRANSPARENT,
                                                width: 0.0,
                                                radius: radius_sm().into(),
                                            },
                                            text_color: theme().text_primary,
                                            ..Default::default()
                                        })
                                        .padding(
                                            iced::Padding {
                                                top: 6.0,
                                                right: space_3(),
                                                bottom: 6.0,
                                                left: space_3(),
                                            }
                                        ),
                                        ui_text(format!(
                                            "{:.0}s / {:.0}s",
                                            player.position().as_secs_f64(),
                                            player.duration().as_secs_f64()
                                        ))
                                        .size(text_sm())
                                        .color(theme().text_muted),
                                    ]
                                    .spacing(space_3())
                                    .align_y(iced::Alignment::Center),
                                )
                                .padding(iced::Padding {
                                    top: space_2(),
                                    right: space_3(),
                                    bottom: space_2(),
                                    left: space_3(),
                                })
                                .width(Length::Fill)
                                .style(|_theme| container::Style {
                                    background: Some(
                                        iced::Background::Color(theme().bg_secondary,)
                                    ),
                                    ..Default::default()
                                }),
                            ]
                            .spacing(0),
                        )
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .style(|_theme| container::Style {
                            background: Some(iced::Background::Color(Color::BLACK)),
                            ..Default::default()
                        })
                        .into();
                    },
                    TabKind::Audio {
                        playing,
                        duration_secs,
                        position_secs,
                        file_path,
                        ..
                    } => {
                        let pct = if *duration_secs > 0.0 {
                            position_secs / duration_secs
                        } else {
                            0.0
                        };

                        let fmt_time = |secs: f32| -> String {
                            let m = (secs as u32) / 60;
                            let s = (secs as u32) % 60;
                            format!("{m}:{s:02}")
                        };

                        let file_name =
                            file_path.file_name().unwrap_or_default().to_string_lossy().to_string();

                        let play_pause_btn = button(
                            ui_text(if *playing {
                                "⏸  Pause"
                            } else {
                                "▶  Play"
                            })
                            .size(14)
                            .color(theme().text_primary),
                        )
                        .on_press(if *playing {
                            Message::AudioPause
                        } else {
                            Message::AudioPlay
                        })
                        .style(|_t, _s| button::Style {
                            background: Some(iced::Background::Color(
                                theme().accent.scale_alpha(0.2),
                            )),
                            border: iced::Border {
                                color: theme().accent.scale_alpha(0.4),
                                width: 1.0,
                                radius: 8.0.into(),
                            },
                            text_color: theme().text_primary,
                            ..Default::default()
                        })
                        .padding(iced::Padding {
                            top: 10.0,
                            right: 24.0,
                            bottom: 10.0,
                            left: 24.0,
                        });

                        let stop_btn =
                            button(ui_text("⏹  Stop").size(14).color(theme().text_muted))
                                .on_press(Message::AudioStop)
                                .style(|_t, _s| button::Style {
                                    background: Some(iced::Background::Color(theme().bg_secondary)),
                                    border: iced::Border {
                                        color: iced::Color::from_rgba(1.0, 1.0, 1.0, 0.08),
                                        width: 1.0,
                                        radius: 8.0.into(),
                                    },
                                    text_color: theme().text_muted,
                                    ..Default::default()
                                })
                                .padding(iced::Padding {
                                    top: 10.0,
                                    right: 24.0,
                                    bottom: 10.0,
                                    left: 24.0,
                                });

                        // Progress bar drawn as two stacked containers
                        let bar_filled = container(iced::widget::Space::new())
                            .width(Length::FillPortion((pct * 1000.0) as u16))
                            .height(Length::Fixed(4.0))
                            .style(|_t| container::Style {
                                background: Some(iced::Background::Color(theme().accent)),
                                border: iced::Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                        let bar_empty = container(iced::widget::Space::new())
                            .width(Length::FillPortion(((1.0 - pct) * 1000.0) as u16))
                            .height(Length::Fixed(4.0))
                            .style(|_t| container::Style {
                                background: Some(iced::Background::Color(iced::Color::from_rgba(
                                    1.0, 1.0, 1.0, 0.10,
                                ))),
                                border: iced::Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            });

                        let progress_row =
                            row![bar_filled, bar_empty].width(Length::Fill).spacing(0);

                        return container(
                            column![
                                // Waveform icon placeholder
                                container(ui_text("🎵").size(64))
                                    .width(Length::Fill)
                                    .center_x(Length::Fill),
                                // File name
                                ui_text(file_name).size(18).color(theme().text_primary),
                                // Progress bar
                                progress_row,
                                // Time display
                                row![
                                    ui_text(fmt_time(*position_secs))
                                        .size(text_sm())
                                        .color(theme().text_muted),
                                    iced::widget::Space::new().width(Length::Fill),
                                    ui_text(fmt_time(*duration_secs))
                                        .size(text_sm())
                                        .color(theme().text_muted),
                                ]
                                .width(Length::Fill),
                                // Controls
                                row![play_pause_btn, stop_btn]
                                    .spacing(space_3())
                                    .align_y(iced::Alignment::Center),
                            ]
                            .spacing(20)
                            .align_x(iced::Alignment::Center)
                            .width(Length::Fill),
                        )
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .center_x(Length::Fill)
                        .center_y(Length::Fill)
                        .padding(40)
                        .style(|_theme| container::Style {
                            background: Some(iced::Background::Color(theme().bg_editor)),
                            ..Default::default()
                        })
                        .into();
                    },
                }
            }
        }
        empty_editor()
    }

    pub(super) fn view_terminal_panel(&self) -> Element<'_, Message> {
        let height = Length::Fixed(self.terminal_panel_height);

        if let Some(term) = &self.terminal_pane {
            let header = container(
                row![
                    ui_text("Terminal").size(text_sm()).color(theme().text_muted),
                    iced::widget::Space::new().width(Length::Fill),
                    button(codicon::icon(Codicon::Close, text_md()).color(theme().text_muted))
                        .style(tab_close_button_style)
                        .on_press(Message::ToggleTerminal),
                ]
                .align_y(iced::Alignment::Center),
            )
            .padding(iced::Padding {
                top: 6.0,
                right: space_2(),
                bottom: 6.0,
                left: 10.0,
            })
            .style(|_theme| container::Style {
                background: Some(Background::Color(theme().bg_secondary)),
                border: iced::Border {
                    color: theme().border_subtle,
                    width: 1.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

            let terminal_view =
                mouse_area(iced_term::TerminalView::show(term).map(Message::TerminalEvent))
                    .on_press(Message::FocusTerminal);

            let body =
                container(terminal_view)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(|_theme| container::Style {
                        background: Some(Background::Color(theme().bg_editor)),
                        ..Default::default()
                    });

            return container(column![header, body].spacing(0))
                .width(Length::Fill)
                .height(height)
                .into();
        }

        container(
            ui_text("Embedded terminal unavailable")
                .size(text_sm())
                .color(theme().text_muted),
        )
        .padding(10)
        .width(Length::Fill)
        .height(height)
        .into()
    }

    /// Builds the `project › file › symbol` row shown under the tab bar.
    ///
    /// Returns `None` when breadcrumbs are turned off or the active tab is not
    /// a text editor. The symbol part appears once the language server has
    /// sent the document outline.
    pub(super) fn view_breadcrumbs(&self) -> Option<Element<'_, Message>> {
        if !self.editor_preferences.show_breadcrumbs {
            return None;
        }
        let tab = self.active_tab.and_then(|idx| self.tabs.get(idx))?;
        let TabKind::Editor { code_editor, .. } = &tab.kind else {
            return None;
        };

        let root = self.file_tree.as_ref().map(|tree| tree.root.as_path());
        let path_crumbs = crate::features::breadcrumbs::path_segments(&tab.path, root);
        let cursor_line = u32::try_from(code_editor.cursor_position().0).unwrap_or(u32::MAX);
        let symbol_crumbs = self
            .document_symbols
            .get(&crate::features::lsp::document_uri(&tab.path))
            .map(|symbols| iced_code_editor::symbol_details_path_at(symbols, cursor_line))
            .unwrap_or_default();

        let path_count = path_crumbs.len();
        let total = path_count + symbol_crumbs.len();
        let mut items: Vec<Element<'_, Message>> = Vec::with_capacity(total * 2);
        for (index, crumb) in path_crumbs.into_iter().enumerate() {
            if index > 0 {
                items.push(ui_text("\u{203a}").size(text_sm()).color(theme().text_muted).into());
            }
            let color = if index + 1 == total {
                theme().text_secondary
            } else {
                theme().text_muted
            };
            if index + 1 == path_count {
                let icon = iced::widget::image::Image::new(icon_handle(get_file_icon(&crumb), 28))
                    .width(Length::Fixed(text_sm()))
                    .height(Length::Fixed(text_sm()));
                items.push(
                    row![icon, ui_text(crumb).size(text_sm()).color(color)]
                        .spacing(space_1())
                        .align_y(iced::Alignment::Center)
                        .into(),
                );
            } else {
                items.push(ui_text(crumb).size(text_sm()).color(color).into());
            }
        }

        for (symbol_index, symbol) in symbol_crumbs.into_iter().enumerate() {
            items.push(ui_text("\u{203a}").size(text_sm()).color(theme().text_muted).into());
            let index = path_count + symbol_index;
            let color = if index + 1 == total {
                theme().text_secondary
            } else {
                theme().text_muted
            };
            let icon = container(
                codicon::icon(symbol_icon(symbol.kind), text_sm()).color(theme().text_secondary),
            )
            .width(Length::Fixed(text_md()))
            .center_x(Length::Fixed(text_md()));
            items.push(
                row![icon, ui_text(&symbol.name).size(text_sm()).color(color)]
                    .spacing(space_1())
                    .align_y(iced::Alignment::Center)
                    .into(),
            );
        }

        Some(
            container(row(items).spacing(6).align_y(iced::Alignment::Center))
                .padding(iced::Padding {
                    top: 3.0,
                    right: space_3(),
                    bottom: 3.0,
                    left: space_3(),
                })
                .width(Length::Fill)
                .clip(true)
                .style(|_theme| container::Style {
                    background: Some(Background::Color(theme().bg_editor)),
                    ..container::Style::default()
                })
                .into(),
        )
    }

    /// Builds the bar along the bottom of the window.
    ///
    /// Left: the Vim mode pill, or the open Vim command line in its place;
    /// the git branch; and the active file's error and warning count. Right:
    /// the current line's diagnostic, pending Vim keys, the cursor position,
    /// indentation, language and language server. Only the branch shows
    /// unless a text editor tab is active.
    pub(super) fn view_status_bar(&self) -> Element<'_, Message> {
        // One step brighter than the muted grey used for hints elsewhere, so
        // the bar is easy to read on both dark and light themes.
        let item_color = theme().text_secondary;
        let mut left: Vec<Element<'_, Message>> = Vec::new();
        let mut right: Vec<Element<'_, Message>> = Vec::new();
        let mut current_line_message = String::new();

        let active_editor =
            self.active_tab
                .and_then(|idx| self.tabs.get(idx))
                .and_then(|tab| match &tab.kind {
                    TabKind::Editor { code_editor, .. } => Some((tab, code_editor)),
                    _ => None,
                });

        if let Some(remote) = &self.remote {
            left.push(self.view_remote_status_item(remote, item_color));
        }

        if let Some((_, code_editor)) = active_editor {
            if let Some(command_line) = code_editor.vim_command_line() {
                let command_line = truncate_subject(&command_line, STATUS_COMMAND_LINE_MAX_CHARS);
                left.push(status_text(command_line, theme().text_primary).font(MONO_FONT).into());
            } else if let Some(mode) = code_editor.vim_mode() {
                left.push(vim_mode_pill(mode));
            }
        }

        if let Some(branch) = &self.git_branch {
            let branch = truncate_subject(branch, STATUS_BRANCH_MAX_CHARS);
            left.push(
                row![
                    codicon::icon(Codicon::GitBranch, status_text_size()).color(item_color),
                    status_text(branch, item_color),
                ]
                .spacing(space_1())
                .align_y(iced::Alignment::Center)
                .into(),
            );
        }

        if let Some((tab, code_editor)) = active_editor {
            let diagnostics = self.lsp_diagnostics.get(&tab.path).map(Vec::as_slice).unwrap_or(&[]);
            let (errors, warnings) = diagnostic_counts(diagnostics);
            if let Some(summary) = diagnostic_summary(errors, warnings) {
                left.push(status_text(summary, item_color).into());
            }

            // Read from the editor itself: the app's own copy of the cursor
            // does not follow Vim motions.
            let (line, col) = code_editor.cursor_position();
            let (line, col) = (line + 1, col + 1);
            if let Some(diagnostic) = diagnostics.iter().find(|d| d.line == line) {
                current_line_message = diagnostic_preview(&diagnostic.message);
            }

            if let Some(keys) = code_editor.vim_pending_keys().filter(|keys| !keys.is_empty()) {
                let keys = truncate_subject(&keys, STATUS_PENDING_KEYS_MAX_CHARS);
                right.push(status_text(keys, item_color).font(MONO_FONT).into());
            }
            right.push(status_text(format!("Ln {line}, Col {col}"), item_color).into());
            right.push(
                status_text(indentation_label(code_editor.indent_style()), item_color).into(),
            );
            if let Some(language) = language_display_name(&tab.path) {
                right.push(status_text(language, item_color).into());
            }
            if self.lsp_enabled {
                if let Some(server) = self.lsp_server_keys.get(&tab.path) {
                    right.push(status_text(*server, item_color).into());
                }
            }
        }

        // Items init.lua and plugins added with pinel.ui.status_item.
        let script_items: Vec<(usize, crate::scripting::StatusItemView)> = self
            .script_hosts
            .iter()
            .enumerate()
            .flat_map(|(host, h)| {
                h.runtime.status_items().into_iter().map(move |item| (host, item))
            })
            .collect();
        for (host, item) in script_items {
            let text = truncate_subject(&item.text, STATUS_SCRIPT_ITEM_MAX_CHARS);
            let element: Element<'_, Message> = if item.clickable {
                button(status_text(text, item_color))
                    .on_press(Message::StatusItemClicked(host, item.id))
                    .padding(0)
                    .style(|_theme, status| button::Style {
                        background: None,
                        text_color: if matches!(status, button::Status::Hovered) {
                            theme().text_primary
                        } else {
                            theme().text_secondary
                        },
                        ..Default::default()
                    })
                    .into()
            } else {
                status_text(text, item_color).into()
            };
            match item.align {
                crate::scripting::StatusAlign::Left => left.push(element),
                crate::scripting::StatusAlign::Right => right.push(element),
            }
        }

        // The only `Fill` item, so when the bar runs out of room this is the
        // first thing squeezed away; the bar's clip hides anything past that.
        let message = container(status_text(current_line_message, theme().text_primary))
            .width(Length::Fill)
            .align_x(iced::alignment::Horizontal::Right)
            .clip(true);

        container(
            row![
                row(left).spacing(space_3()).align_y(iced::Alignment::Center),
                message,
                row(right).spacing(space_3()).align_y(iced::Alignment::Center),
            ]
            .spacing(space_3())
            .align_y(iced::Alignment::Center),
        )
        .padding([0.0, space_4()])
        .width(Length::Fill)
        .center_y(Length::Fixed(status_bar_height()))
        .clip(true)
        .style(status_bar_style)
        .into()
    }

    /// the status bar's remote host item
    fn view_remote_status_item<'a>(
        &self,
        remote: &'a crate::features::remote::RemoteWorkspace,
        item_color: Color,
    ) -> Element<'a, Message> {
        use crate::features::remote::ConnectionState;

        let (label, color) = match remote.state {
            ConnectionState::Connecting => (
                format!("SSH: connecting to {}...", remote.target),
                item_color,
            ),
            ConnectionState::Connected => (format!("SSH: {}", remote.target), item_color),
            ConnectionState::Disconnected(_) => (
                format!("SSH: {} (disconnected)", remote.target),
                theme().error,
            ),
        };
        let label = truncate_subject(&label, STATUS_REMOTE_MAX_CHARS);
        button(
            row![
                codicon::icon(Codicon::Remote, status_text_size()).color(color),
                status_text(label, color),
            ]
            .spacing(space_1())
            .align_y(iced::Alignment::Center),
        )
        .on_press(Message::RemoteMenuToggle)
        .padding(0)
        .style(move |_theme, status| button::Style {
            background: None,
            text_color: if matches!(status, button::Status::Hovered) {
                theme().text_primary
            } else {
                color
            },
            ..Default::default()
        })
        .into()
    }

    /// The editor area when no tab is open: a way in when no folder is open,
    /// the folders opened before, and the shortcuts worth knowing first.
    pub(super) fn view_welcome_screen(&self) -> iced::widget::Container<'_, Message> {
        let open_root = self.file_tree.as_ref().map(|tree| tree.root.as_path());

        let mut content =
            column![].spacing(WELCOME_SECTION_GAP).width(Length::Fixed(WELCOME_WIDTH));

        let remote_target = self.remote.as_ref().map(|remote| remote.target.as_str());
        let (title, subtitle) = match (open_root, remote_target) {
            (Some(root), _) => (
                root.file_name().unwrap_or_default().to_string_lossy().to_string(),
                "Select a file from the sidebar to begin editing",
            ),
            (None, Some(target)) => (
                format!("Attached to {target}"),
                "Open a folder on the remote host to browse its files",
            ),
            (None, None) => (
                String::from("No folder open"),
                "Open a folder to browse its files, or open a single file",
            ),
        };
        content = content.push(
            column![
                ui_text(title).size(24).color(theme().text_primary),
                ui_text(subtitle).size(text_md()).color(theme().text_muted),
            ]
            .spacing(space_2())
            .width(Length::Fill)
            .align_x(iced::Alignment::Center),
        );

        if open_root.is_none() && remote_target.is_some() {
            content = content.push(
                container(welcome_button(
                    "Open Folder on Remote Host...",
                    true,
                    Message::RemoteOpenFolderPicker,
                ))
                .center_x(Length::Fill),
            );
        } else if open_root.is_none() {
            content = content.push(
                column![
                    row![
                        welcome_button("Open Folder…", true, Message::OpenFolderDialog),
                        welcome_button("Open File…", false, Message::OpenFileOrFolder),
                    ]
                    .spacing(space_3()),
                    welcome_button(
                        "Connect to Remote Host...",
                        false,
                        Message::RemoteConnectStart
                    ),
                ]
                .spacing(space_3())
                .width(Length::Fill)
                .align_x(iced::Alignment::Center),
            );
        }

        let recent: Vec<&PathBuf> = self
            .recent_folders
            .iter()
            .filter(|path| Some(path.as_path()) != open_root)
            .take(if remote_target.is_some() {
                0
            } else {
                RECENT_FOLDERS_SHOWN
            })
            .collect();
        if !recent.is_empty() {
            let home = dirs::home_dir();
            let rows = recent.into_iter().map(|path| {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                let location = path
                    .parent()
                    .map(|parent| display_path(parent, home.as_deref()))
                    .unwrap_or_default();
                welcome_row(
                    ui_text(name.to_string()).size(text_md()).color(theme().text_primary),
                    location,
                    Message::FolderOpened(path.clone()),
                )
            });
            content = content.push(welcome_section("Recent", rows));
        }

        let recent_remote = recent_remote_folders(&self.recent_remotes, remote_target, open_root);
        if !recent_remote.is_empty() {
            let rows = recent_remote.into_iter().map(|(target, folder)| {
                let name = folder.file_name().unwrap_or(folder.as_os_str()).to_string_lossy();
                let location = match folder.parent() {
                    Some(parent) => format!("{target}:{}", parent.display()),
                    None => target.to_string(),
                };
                welcome_row(
                    ui_text(name.to_string()).size(text_md()).color(theme().text_primary),
                    location,
                    Message::RemoteConnect(target.to_string(), Some(folder.clone())),
                )
            });
            content = content.push(welcome_section("Recent Remote", rows));
        }

        let is_mac = cfg!(target_os = "macos");
        let shortcuts = [
            (
                "Command Palette",
                shortcut_label(is_mac, true, 'P'),
                Message::ToggleCommandPalette,
            ),
            (
                "Go to File",
                shortcut_label(is_mac, false, 'T'),
                Message::ToggleFileFinder,
            ),
            (
                "Settings",
                shortcut_label(is_mac, true, 'S'),
                Message::ToggleSettings,
            ),
        ]
        .into_iter()
        .map(|(label, keys, message)| {
            welcome_row(
                ui_text(label).size(text_md()).color(theme().text_secondary),
                keys,
                message,
            )
        });
        content = content.push(welcome_section("Shortcuts", shortcuts));

        container(content).center_x(Length::Fill).center_y(Length::Fill)
    }
}

/// Width of the welcome screen's column of content.
const WELCOME_WIDTH: f32 = 420.0;

/// Space between the welcome screen's sections.
const WELCOME_SECTION_GAP: f32 = 28.0;

/// How many recent folders the welcome screen lists.
const RECENT_FOLDERS_SHOWN: usize = 5;

fn recent_remote_folders<'a>(
    remotes: &'a [crate::config::recent_remotes::RecentRemote],
    attached_to: Option<&str>,
    open_root: Option<&std::path::Path>,
) -> Vec<(&'a str, &'a PathBuf)> {
    remotes
        .iter()
        .filter(|remote| attached_to.is_none_or(|target| target == remote.target))
        .flat_map(|remote| remote.folders.iter().map(move |f| (remote.target.as_str(), f)))
        .filter(|(target, folder)| {
            !(attached_to == Some(*target) && open_root == Some(folder.as_path()))
        })
        .take(RECENT_FOLDERS_SHOWN)
        .collect()
}

/// A titled block of clickable rows on the welcome screen.
fn welcome_section<'a>(
    title: &'a str,
    rows: impl Iterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    column![
        container(ui_text(title).size(text_xs()).color(theme().text_muted))
            .padding([0.0, space_2()]),
        column(rows).spacing(space_1()),
    ]
    .spacing(space_2())
    .width(Length::Fill)
    .into()
}

/// One clickable row on the welcome screen: a label on the left and muted
/// detail (a path or a shortcut) on the right, clipped if it runs long.
fn welcome_row<'a>(
    label: iced::widget::Text<'a>,
    detail: String,
    on_press: Message,
) -> Element<'a, Message> {
    let detail = container(
        ui_text(detail)
            .size(text_sm())
            .color(theme().text_muted)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fill)
    .align_x(iced::alignment::Horizontal::Right)
    .clip(true);

    button(row![label, detail].spacing(space_4()).align_y(iced::Alignment::Center))
        .on_press(on_press)
        .width(Length::Fill)
        .padding([space_1() + 2.0, space_2()])
        .style(welcome_row_style)
        .into()
}

/// A welcome screen action button; the primary one is filled with the accent,
/// matching the startup page's Get Started button.
fn welcome_button(label: &str, primary: bool, on_press: Message) -> Element<'_, Message> {
    button(ui_text(label).size(text_md()))
        .on_press(on_press)
        .padding([space_2() + 2.0, space_4() + 4.0])
        .style(move |_theme, status| {
            let pressed = matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            );
            let (background, text_color, border_color) = if primary {
                let fill = if pressed {
                    Color {
                        a: 0.85,
                        ..theme().accent
                    }
                } else {
                    theme().accent
                };
                (fill, theme().on_accent, fill)
            } else {
                let fill = if pressed {
                    theme().bg_pressed
                } else {
                    theme().bg_hover
                };
                (fill, theme().text_primary, theme().border_subtle)
            };
            iced::widget::button::Style {
                background: Some(Background::Color(background)),
                text_color,
                border: iced::Border {
                    color: border_color,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Rows on the welcome screen: no background until hovered.
fn welcome_row_style(
    _theme: &iced::Theme,
    status: iced::widget::button::Status,
) -> iced::widget::button::Style {
    let background = match status {
        iced::widget::button::Status::Hovered => Some(Background::Color(theme().bg_hover)),
        iced::widget::button::Status::Pressed => Some(Background::Color(theme().bg_pressed)),
        _ => None,
    };
    iced::widget::button::Style {
        background,
        text_color: theme().text_primary,
        border: iced::Border {
            radius: radius_sm().into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// How a primary-key shortcut reads on this platform: `⌘⇧P` on macOS,
/// `Ctrl+Shift+P` elsewhere.
fn shortcut_label(is_mac: bool, shift: bool, key: char) -> String {
    match (is_mac, shift) {
        (true, true) => format!("⌘⇧{key}"),
        (true, false) => format!("⌘{key}"),
        (false, true) => format!("Ctrl+Shift+{key}"),
        (false, false) => format!("Ctrl+{key}"),
    }
}

/// A path for display, with the home directory shortened to `~`.
fn display_path(path: &std::path::Path, home: Option<&std::path::Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => String::from("~"),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// Size of the status bar's text: the 15px body size, so the bar reads at a
/// glance rather than at the 12px used for other secondary text.
fn status_text_size() -> f32 {
    text_md()
}

/// Size of the Vim mode pill's label, one step below the bar's text so the
/// pill sits inside the bar with room around it.
fn vim_pill_text_size() -> f32 {
    text_sm()
}

/// Vertical padding inside the Vim mode pill, above and below its label.
const VIM_PILL_PADDING_Y: f32 = 2.0;

/// How far the pill's label is moved down from the middle of the pill.
///
/// iced's line box keeps room for descenders under the baseline, and the
/// labels are all capitals, which have none, so the letters sit high in the
/// box. Measured on screen at [`vim_pill_text_size()`] (14px), the capitals
/// were 2px above the pill's centre; re-measure if that size changes.
const VIM_PILL_LABEL_NUDGE: f32 = 2.0;

// The nudge comes out of the bottom padding, which must not go negative.
const _: () = assert!(VIM_PILL_LABEL_NUDGE <= VIM_PILL_PADDING_Y);

/// Fixed height of the status bar: `space_2()` above and below one line of
/// [`status_text_size()`] text, which iced lays out at its default line height
/// of 1.3 times the font size (15 × 1.3 = 19.5px). 35.5px in all, and the bar
/// cannot grow with its contents.
pub(super) fn status_bar_height() -> f32 {
    space_2() + status_text_size() * 1.3 + space_2()
}

// The Vim mode pill is one label line plus its padding, so it has to fit
// inside the bar without making it taller.

/// Fira Code's advance width as a fraction of the font size: every glyph is
/// 1200 units wide on a 1950-unit em, in both the regular and the bold cut.
const FIRA_CODE_ADVANCE_EM: f32 = 1200.0 / 1950.0;

/// Width of the Vim mode pill: the longest label, `VISUAL LINE` (11
/// characters), in Fira Code at [`vim_pill_text_size()`] (about 81.2px), plus
/// `space_2()` on each side, about 97.2px. Every mode uses this width, so
/// switching modes never moves the items after the pill.
fn vim_pill_width() -> f32 {
    11.0 * FIRA_CODE_ADVANCE_EM * vim_pill_text_size() + 2.0 * space_2()
}

/// Fira Code, for the status bar's Vim command line and pending keys.
const MONO_FONT: iced::Font = iced::Font {
    family: iced::font::Family::Name("Fira Code"),
    ..iced::Font::DEFAULT
};

/// Bold Fira Code, for the Vim mode pill.
const MONO_BOLD_FONT: iced::Font = iced::Font {
    weight: iced::font::Weight::Bold,
    ..MONO_FONT
};

/// Longest branch name the status bar shows before cutting it short.
const STATUS_BRANCH_MAX_CHARS: usize = 32;
const STATUS_REMOTE_MAX_CHARS: usize = 40;
/// Longest Vim command line the status bar shows before cutting it short.
const STATUS_COMMAND_LINE_MAX_CHARS: usize = 80;
/// Longest diagnostic message the status bar shows before cutting it short.
const STATUS_DIAGNOSTIC_MAX_CHARS: usize = 80;
/// Longest text of a script status bar item before it's cut short.
const STATUS_SCRIPT_ITEM_MAX_CHARS: usize = 40;

/// Longest run of pending Vim keys the status bar shows before cutting it
/// short. Counts can be typed with any number of digits.
const STATUS_PENDING_KEYS_MAX_CHARS: usize = 16;

/// One item of status bar text: [`status_text_size()`], kept to a single line.
fn status_text<'a>(
    content: impl iced::widget::text::IntoFragment<'a>,
    color: Color,
) -> iced::widget::Text<'a> {
    ui_text(content)
        .size(status_text_size())
        .color(color)
        .wrapping(iced::widget::text::Wrapping::None)
}

/// The Vim mode pill: the mode's label, centred in a fixed-width capsule of
/// the mode's colour.
fn vim_mode_pill<'a>(mode: iced_code_editor::VimMode) -> Element<'a, Message> {
    let background = vim_mode_color(mode);
    container(
        ui_text(vim_mode_label(mode))
            .size(vim_pill_text_size())
            .font(MONO_BOLD_FONT)
            .color(crate::theme::readable_on(background))
            .wrapping(iced::widget::text::Wrapping::None),
    )
    // Same total height as even padding, with the label moved down so the
    // capitals sit in the middle of the pill.
    .padding(iced::Padding {
        top: VIM_PILL_PADDING_Y + VIM_PILL_LABEL_NUDGE,
        right: 0.0,
        bottom: VIM_PILL_PADDING_Y - VIM_PILL_LABEL_NUDGE,
        left: 0.0,
    })
    .center_x(Length::Fixed(vim_pill_width()))
    .clip(true)
    .style(move |_theme| container::Style {
        background: Some(Background::Color(background)),
        border: iced::Border {
            radius: radius_sm().into(),
            ..iced::Border::default()
        },
        ..container::Style::default()
    })
    .into()
}

/// The label on the Vim mode pill, matching the editor's own status line.
fn vim_mode_label(mode: iced_code_editor::VimMode) -> &'static str {
    match mode {
        iced_code_editor::VimMode::Normal => "NORMAL",
        iced_code_editor::VimMode::Insert => "INSERT",
        iced_code_editor::VimMode::Visual => "VISUAL",
        iced_code_editor::VimMode::VisualLine => "VISUAL LINE",
    }
}

/// The colour of the Vim mode pill: blue for Normal, green for Insert and
/// purple for both Visual modes.
fn vim_mode_color(mode: iced_code_editor::VimMode) -> Color {
    match mode {
        iced_code_editor::VimMode::Normal => theme().info,
        iced_code_editor::VimMode::Insert => theme().success,
        iced_code_editor::VimMode::Visual | iced_code_editor::VimMode::VisualLine => theme().accent,
    }
}

/// The indentation the editor inserts, as the status bar shows it.
fn indentation_label(style: iced_code_editor::IndentStyle) -> String {
    match style {
        iced_code_editor::IndentStyle::Spaces(width) => format!("Spaces: {width}"),
        iced_code_editor::IndentStyle::Tab => "Tabs".to_string(),
    }
}

/// The name of a file's language, from its extension in any letter case.
///
/// `None` for extensions not listed here and for files without one; the
/// status bar then shows nothing rather than a bare extension.
fn language_display_name(path: &std::path::Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    let name = match extension.as_str() {
        "rs" => "Rust",
        "py" => "Python",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" | "cjs" => "JavaScript",
        "go" => "Go",
        "lua" => "Lua",
        "md" => "Markdown",
        "toml" => "TOML",
        "json" => "JSON",
        "yaml" | "yml" => "YAML",
        "sh" | "bash" | "zsh" => "Shell",
        "c" | "h" => "C",
        "cpp" | "cc" | "hpp" => "C++",
        "html" => "HTML",
        "css" => "CSS",
        _ => return None,
    };
    Some(name)
}

/// The part of a diagnostic message the status bar shows: its first line,
/// cut to [`STATUS_DIAGNOSTIC_MAX_CHARS`].
fn diagnostic_preview(message: &str) -> String {
    truncate_subject(
        message.lines().next().unwrap_or(""),
        STATUS_DIAGNOSTIC_MAX_CHARS,
    )
}

/// The error and warning count as the status bar shows it, such as
/// `2 errors, 1 warning`. `None` when there are neither.
fn diagnostic_summary(errors: usize, warnings: usize) -> Option<String> {
    let plural = |count: usize, noun: &str| {
        if count == 1 {
            format!("1 {noun}")
        } else {
            format!("{count} {noun}s")
        }
    };
    match (errors, warnings) {
        (0, 0) => None,
        (errors, 0) => Some(plural(errors, "error")),
        (0, warnings) => Some(plural(warnings, "warning")),
        (errors, warnings) => Some(format!(
            "{}, {}",
            plural(errors, "error"),
            plural(warnings, "warning")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remotes() -> Vec<crate::config::recent_remotes::RecentRemote> {
        vec![
            crate::config::recent_remotes::RecentRemote {
                target: "a".into(),
                folders: vec![PathBuf::from("/srv/one"), PathBuf::from("/srv/two")],
            },
            crate::config::recent_remotes::RecentRemote {
                target: "b".into(),
                folders: vec![PathBuf::from("/home/b/x")],
            },
        ]
    }

    #[test]
    fn test_recent_remote_folders_lists_every_host_when_local() {
        let remotes = remotes();
        let rows = recent_remote_folders(&remotes, None, None);
        let targets: Vec<&str> = rows.iter().map(|(t, _)| *t).collect();
        assert_eq!(targets, ["a", "a", "b"]);
    }

    #[test]
    fn test_recent_remote_folders_attached_shows_only_that_host_minus_the_open_folder() {
        let remotes = remotes();
        let rows =
            recent_remote_folders(&remotes, Some("a"), Some(std::path::Path::new("/srv/one")));
        assert_eq!(rows, [("a", &PathBuf::from("/srv/two"))]);
    }
    use crate::features::lsp::InlineDiagnostic;
    use iced_code_editor::{IndentStyle, VimMode};
    use std::path::Path;

    #[test]
    fn test_shortcut_label_on_each_platform() {
        assert_eq!(shortcut_label(true, true, 'P'), "⌘⇧P");
        assert_eq!(shortcut_label(true, false, 'T'), "⌘T");
        assert_eq!(shortcut_label(false, true, 'P'), "Ctrl+Shift+P");
        assert_eq!(shortcut_label(false, false, 'T'), "Ctrl+T");
    }

    #[test]
    fn test_display_path_shortens_the_home_directory() {
        let home = Path::new("/Users/me");
        assert_eq!(
            display_path(Path::new("/Users/me/code"), Some(home)),
            "~/code"
        );
        assert_eq!(display_path(Path::new("/Users/me"), Some(home)), "~");
    }

    #[test]
    fn test_display_path_keeps_paths_outside_home() {
        let home = Path::new("/Users/me");
        assert_eq!(
            display_path(Path::new("/Users/meow/code"), Some(home)),
            "/Users/meow/code"
        );
        assert_eq!(display_path(Path::new("/opt/work"), None), "/opt/work");
    }

    const ALL_MODES: [VimMode; 4] = [
        VimMode::Normal,
        VimMode::Insert,
        VimMode::Visual,
        VimMode::VisualLine,
    ];

    fn diagnostic(severity: lsp_types::DiagnosticSeverity) -> InlineDiagnostic {
        InlineDiagnostic {
            line: 1,
            severity,
            message: String::new(),
        }
    }

    #[test]
    fn test_vim_mode_label_matches_editor_labels() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(vim_mode_label(VimMode::Normal), "NORMAL");
        assert_eq!(vim_mode_label(VimMode::Insert), "INSERT");
        assert_eq!(vim_mode_label(VimMode::Visual), "VISUAL");
        assert_eq!(vim_mode_label(VimMode::VisualLine), "VISUAL LINE");
        Ok(())
    }

    #[test]
    fn test_vim_mode_label_fits_pill_width() -> Result<(), Box<dyn std::error::Error>> {
        for mode in ALL_MODES {
            let label = vim_mode_label(mode);
            let width = label.chars().count() as f32 * FIRA_CODE_ADVANCE_EM * vim_pill_text_size();
            assert!(
                width + 2.0 * space_2() <= vim_pill_width() + f32::EPSILON,
                "{label} needs {width}px"
            );
        }
        Ok(())
    }

    #[test]
    fn test_vim_mode_color_visual_modes_share_purple() -> Result<(), Box<dyn std::error::Error>> {
        let colors = theme().clone();
        assert_eq!(vim_mode_color(VimMode::Normal), colors.info);
        assert_eq!(vim_mode_color(VimMode::Insert), colors.success);
        assert_eq!(vim_mode_color(VimMode::Visual), colors.accent);
        assert_eq!(vim_mode_color(VimMode::VisualLine), colors.accent);
        Ok(())
    }

    #[test]
    fn test_indentation_label_spaces_and_tabs() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(indentation_label(IndentStyle::Spaces(4)), "Spaces: 4");
        assert_eq!(indentation_label(IndentStyle::Spaces(2)), "Spaces: 2");
        assert_eq!(indentation_label(IndentStyle::Tab), "Tabs");
        Ok(())
    }

    #[test]
    fn test_language_display_name_known_extensions() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            language_display_name(Path::new("src/main.rs")),
            Some("Rust")
        );
        assert_eq!(
            language_display_name(Path::new("app.tsx")),
            Some("TypeScript")
        );
        assert_eq!(
            language_display_name(Path::new("index.mjs")),
            Some("JavaScript")
        );
        assert_eq!(language_display_name(Path::new("ci.yml")), Some("YAML"));
        assert_eq!(language_display_name(Path::new("lib.h")), Some("C"));
        assert_eq!(language_display_name(Path::new("lib.hpp")), Some("C++"));
        Ok(())
    }

    #[test]
    fn test_language_display_name_ignores_case() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            language_display_name(Path::new("README.MD")),
            Some("Markdown")
        );
        assert_eq!(language_display_name(Path::new("Main.Rs")), Some("Rust"));
        Ok(())
    }

    #[test]
    fn test_language_display_name_unknown_extension() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(language_display_name(Path::new("photo.xyz")), None);
        Ok(())
    }

    #[test]
    fn test_language_display_name_no_extension() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(language_display_name(Path::new("Makefile")), None);
        // a leading dot names the file; it is not an extension
        assert_eq!(language_display_name(Path::new(".bashrc")), None);
        assert_eq!(language_display_name(Path::new("untitled")), None);
        Ok(())
    }

    #[test]
    fn test_diagnostic_preview_first_line_only() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(
            diagnostic_preview("mismatched types\nexpected `u8`, found `i32`"),
            "mismatched types"
        );
        assert_eq!(diagnostic_preview(""), "");
        Ok(())
    }

    #[test]
    fn test_diagnostic_preview_long_line_is_cut() -> Result<(), Box<dyn std::error::Error>> {
        let preview = diagnostic_preview(&"x".repeat(200));
        assert_eq!(preview.chars().count(), STATUS_DIAGNOSTIC_MAX_CHARS);
        assert!(preview.ends_with('\u{2026}'));
        Ok(())
    }

    #[test]
    fn test_diagnostic_counts_errors_and_warnings() -> Result<(), Box<dyn std::error::Error>> {
        let diagnostics = [
            diagnostic(lsp_types::DiagnosticSeverity::ERROR),
            diagnostic(lsp_types::DiagnosticSeverity::WARNING),
            diagnostic(lsp_types::DiagnosticSeverity::ERROR),
            diagnostic(lsp_types::DiagnosticSeverity::HINT),
            diagnostic(lsp_types::DiagnosticSeverity::INFORMATION),
        ];
        assert_eq!(diagnostic_counts(&diagnostics), (2, 1));
        Ok(())
    }

    #[test]
    fn test_diagnostic_counts_empty() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(diagnostic_counts(&[]), (0, 0));
        Ok(())
    }

    #[test]
    fn test_diagnostic_summary_hidden_when_zero() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(diagnostic_summary(0, 0), None);
        Ok(())
    }

    #[test]
    fn test_diagnostic_summary_singular_and_plural() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(diagnostic_summary(1, 0).as_deref(), Some("1 error"));
        assert_eq!(diagnostic_summary(0, 3).as_deref(), Some("3 warnings"));
        assert_eq!(
            diagnostic_summary(2, 1).as_deref(),
            Some("2 errors, 1 warning")
        );
        Ok(())
    }

    #[test]
    fn test_status_bar_height_is_one_line_plus_padding() -> Result<(), Box<dyn std::error::Error>> {
        // 8px + one 15px line at iced's 1.3 line height + 8px
        assert!((status_bar_height() - 35.5).abs() < 0.01);
        Ok(())
    }
}
