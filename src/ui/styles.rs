use iced::{
    border::Radius,
    widget::{
        button::{Status as ButtonStatus, Style as ButtonStyle},
        container, text_editor,
    },
    Background, Border, Color, Theme, Vector,
};

use crate::theme::*;

fn lighten(color: Color, amount: f32) -> Color {
    Color::from_rgba(
        (color.r + amount).min(1.0),
        (color.g + amount).min(1.0),
        (color.b + amount).min(1.0),
        color.a,
    )
}

pub fn rename_input_style(
    _theme: &Theme,
    _status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    iced::widget::text_input::Style {
        background: Background::Color(theme().bg_hover),
        border: Border {
            color: theme().selection,
            width: 1.0,
            radius: 3.0.into(),
        },
        icon: theme().text_dim,
        placeholder: theme().text_placeholder,
        value: theme().text_primary,
        selection: theme().selection,
    }
}

pub fn context_menu_panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            (theme().bg_primary.r + 0.04).min(1.0),
            (theme().bg_primary.g + 0.04).min(1.0),
            (theme().bg_primary.b + 0.07).min(1.0),
            0.98,
        ))),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.6),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        ..Default::default()
    }
}

pub fn context_menu_item_style(_theme: &Theme, status: ButtonStatus) -> ButtonStyle {
    let background = match status {
        ButtonStatus::Hovered | ButtonStatus::Pressed => Some(Background::Color(theme().bg_hover)),
        _ => None,
    };

    ButtonStyle {
        background,
        text_color: theme().text_primary,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 4.0.into(),
        },
        shadow: Default::default(),
        snap: false,
    }
}

pub fn context_menu_item_style_destructive(_theme: &Theme, status: ButtonStatus) -> ButtonStyle {
    let background = match status {
        ButtonStatus::Hovered | ButtonStatus::Pressed => {
            Some(Background::Color(Color::from_rgba(0.92, 0.37, 0.37, 0.14)))
        },
        _ => None,
    };

    ButtonStyle {
        background,
        text_color: Color::from_rgb(0.92, 0.45, 0.45),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 4.0.into(),
        },
        shadow: Default::default(),
        snap: false,
    }
}

pub fn context_menu_seperator_style(_theme: &Theme) -> container::Style {
    let line_color = Color::from_rgba(1.0, 1.0, 1.0, 0.14);
    let transparent = Color::from_rgba(1.0, 1.0, 1.0, 0.0);

    let gradient = iced::gradient::Linear::new(iced::Radians(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, transparent)
        .add_stop(0.5, line_color)
        .add_stop(1.0, transparent);

    container::Style {
        background: Some(Background::Gradient(iced::Gradient::Linear(gradient))),
        ..Default::default()
    }
}

pub fn tree_button_style(_theme: &Theme, status: ButtonStatus) -> ButtonStyle {
    let background = match status {
        ButtonStatus::Hovered => Some(Background::Color(theme().bg_hover)),
        ButtonStatus::Pressed => Some(Background::Color(theme().bg_pressed)),
        _ => None,
    };

    ButtonStyle {
        background,
        text_color: theme().text_secondary,
        border: Border::default(),
        shadow: Default::default(),
        snap: false,
    }
}

/// A file tree row: a rounded hover background, and an accent tint when it
/// is the file in the active tab.
pub fn tree_row_style(selected: bool) -> impl Fn(&Theme, ButtonStatus) -> ButtonStyle {
    move |_theme, status| {
        let colors = theme();
        let hovered = matches!(status, ButtonStatus::Hovered | ButtonStatus::Pressed);
        let background = if selected {
            Some(Color {
                a: if hovered {
                    0.22
                } else {
                    0.14
                },
                ..colors.accent
            })
        } else {
            match status {
                ButtonStatus::Hovered => Some(colors.bg_hover),
                ButtonStatus::Pressed => Some(colors.bg_pressed),
                _ => None,
            }
        };

        ButtonStyle {
            background: background.map(Background::Color),
            text_color: if selected {
                colors.text_primary
            } else {
                colors.text_secondary
            },
            border: Border {
                radius: radius_sm().into(),
                ..Border::default()
            },
            shadow: Default::default(),
            snap: false,
        }
    }
}

pub fn tab_button_style(is_active: bool) -> impl Fn(&Theme, ButtonStatus) -> ButtonStyle {
    move |_theme, status| {
        let (background, text_color) = if is_active {
            (
                Some(Background::Color(lighten(theme().bg_tab_bar, 0.08))),
                theme().text_primary,
            )
        } else {
            let bg = match status {
                ButtonStatus::Hovered => Some(Background::Color(lighten(theme().bg_tab_bar, 0.04))),
                _ => None,
            };
            (bg, theme().text_dim)
        };
        ButtonStyle {
            background,
            text_color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: border_radius_tab().into(),
            },
            shadow: Default::default(),
            snap: false,
        }
    }
}

pub fn tab_close_button_style(_theme: &Theme, _status: ButtonStatus) -> ButtonStyle {
    ButtonStyle {
        background: None,
        text_color: theme().text_dim,
        border: Border::default(),
        shadow: Default::default(),
        snap: false,
    }
}

pub fn editor_container_style(_theme: &Theme) -> container::Style {
    let t = theme();
    container::Style {
        background: Some(Background::Color(t.bg_primary)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_editor_separator_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.18))),
        border: Border::default(),
        ..Default::default()
    }
}

pub fn activity_panel_separator_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.18))),
        border: Border::default(),
        ..Default::default()
    }
}

pub fn sidebar_container_style(_theme: &Theme) -> container::Style {
    let t = theme();
    container::Style {
        background: Some(Background::Color(t.bg_secondary)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn chat_message_bubble_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(theme().bg_hover)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: radius_sm().into(),
        },
        ..Default::default()
    }
}

pub fn status_bar_style(_theme: &Theme) -> container::Style {
    let bg = theme().bg_status_bar;
    let bg_subtle = Color::from_rgba(bg.r, bg.g, bg.b, bg.a * 0.5);
    container::Style {
        background: Some(Background::Color(bg_subtle)),
        border: Border {
            color: theme().border_very_subtle,
            width: 0.0,
            radius: Radius {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
        },
        ..Default::default()
    }
}

#[allow(dead_code)]
pub fn text_editor_style(_theme: &Theme, _status: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Background::Color(theme().bg_editor),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        placeholder: theme().text_placeholder,
        value: theme().text_primary,
        selection: theme().selection,
    }
}

#[allow(dead_code)]
pub fn drag_handle_style(_theme: &Theme, status: ButtonStatus) -> ButtonStyle {
    let background = match status {
        ButtonStatus::Hovered => Some(Background::Color(theme().bg_hover)),
        ButtonStatus::Pressed => Some(Background::Color(theme().bg_pressed)),
        _ => Some(Background::Color(theme().bg_drag_handle)),
    };

    ButtonStyle {
        background,
        text_color: Color::TRANSPARENT,
        border: Border::default(),
        shadow: Default::default(),
        snap: false,
    }
}

pub fn search_panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            theme().bg_primary.r,
            theme().bg_primary.g,
            theme().bg_primary.b,
            0.97,
        ))),
        border: Border {
            color: theme().border_subtle,
            width: 1.0,
            radius: border_radius().into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
            offset: Vector::new(4.0, 4.0),
            blur_radius: 24.0,
        },
        ..Default::default()
    }
}

pub fn search_input_style(
    _theme: &Theme,
    _status: iced::widget::text_input::Status,
) -> iced::widget::text_input::Style {
    iced::widget::text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        icon: theme().text_dim,
        placeholder: theme().text_placeholder,
        value: theme().text_primary,
        selection: theme().selection,
    }
}

pub fn file_finder_panel_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(
            (theme().bg_primary.r + 0.04).min(1.0),
            (theme().bg_primary.g + 0.04).min(1.0),
            (theme().bg_primary.b + 0.07).min(1.0),
            0.97,
        ))),
        border: Border {
            color: Color::from_rgba(1.0, 1.0, 1.0, 0.10),
            width: 1.0,
            radius: 18.0.into(),
        },
        shadow: iced::Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.7),
            offset: Vector::new(0.0, 24.0),
            blur_radius: 80.0,
        },
        ..Default::default()
    }
}

pub fn file_finder_item_style(is_selected: bool) -> impl Fn(&Theme, ButtonStatus) -> ButtonStyle {
    move |_theme, status| {
        let background = if is_selected {
            Some(Background::Color(theme().bg_pressed))
        } else {
            match status {
                ButtonStatus::Hovered => Some(Background::Color(theme().bg_hover)),
                _ => None,
            }
        };

        ButtonStyle {
            background,
            text_color: if is_selected {
                theme().text_primary
            } else {
                theme().text_muted
            },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            shadow: Default::default(),
            snap: false,
        }
    }
}
