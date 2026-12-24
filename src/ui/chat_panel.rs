use crate::theme::ui_text;
use std::collections::HashMap;

use iced::{
    widget::{button, column, container, markdown, row, scrollable, Space},
    Color, Element, Length,
};

use crate::{
    features::{
        ai_client::ModelFetchState,
        chat::{ChatMessage, ChatRole, ChatSession},
        chat_providers::{self, PROVIDERS},
    },
    message::Message,
    theme::*,
    ui::styles::{
        chat_message_bubble_style, context_menu_panel_style, rename_input_style,
        sidebar_container_style, tab_button_style, tree_button_style,
    },
};

fn row_action_padding() -> iced::Padding {
    iced::Padding {
        top: space_1(),
        right: 6.0,
        bottom: space_1(),
        left: 6.0,
    }
}

fn row_padding() -> iced::Padding {
    iced::Padding {
        top: 6.0,
        right: 10.0,
        bottom: 6.0,
        left: 10.0,
    }
}

/// Parsed markdown for the open chat's assistant replies, kept between
/// frames so each reply is parsed once instead of on every redraw.
#[derive(Default)]
pub struct ChatMarkdown {
    session_id: Option<String>,
    items: Vec<Vec<markdown::Item>>,
}

impl ChatMarkdown {
    /// Brings the cache in line with `session`: parses only replies added
    /// since the last call, and starts over when the chat changes.
    pub fn sync(&mut self, session: Option<&ChatSession>) {
        let Some(session) = session else {
            self.session_id = None;
            self.items.clear();
            return;
        };
        if self.session_id.as_deref() != Some(session.id.as_str())
            || self.items.len() > session.messages.len()
        {
            self.session_id = Some(session.id.clone());
            self.items.clear();
        }
        for message in &session.messages[self.items.len()..] {
            self.items.push(match message.role {
                ChatRole::Assistant => markdown::parse(&message.content).collect(),
                ChatRole::User => Vec::new(),
            });
        }
    }

    fn items(&self, session: &ChatSession, index: usize) -> Option<&[markdown::Item]> {
        if self.session_id.as_deref() != Some(session.id.as_str()) {
            return None;
        }
        self.items.get(index).map(Vec::as_slice)
    }
}

/// Renders the AI chat sidebar panel.
///
/// Shows the chat history list (with a "New Chat" button) when no session
/// is active, or that session's conversation view once one is selected.
/// Actually sending messages to a provider lands in a follow-up commit.
// Each argument is a distinct, independently-changing piece of view state
// (session list, active id, model picker state, input text, and rename
// state) rather than something that naturally groups into a struct yet.
#[allow(clippy::too_many_arguments)]
pub fn view_chat_panel<'a>(
    sessions: &'a [ChatSession],
    markdown: &'a ChatMarkdown,
    active_session: Option<&'a str>,
    model_picker_open: bool,
    picker_provider: Option<&'a str>,
    model_search: &'a str,
    provider_model_state: &'a HashMap<String, ModelFetchState>,
    input_value: &'a str,
    sending: bool,
    has_any_provider: bool,
    rename_target: Option<&'a str>,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
    width: f32,
) -> Element<'a, Message> {
    match active_session.and_then(|id| sessions.iter().find(|s| s.id == id)) {
        Some(session) => view_chat_conversation(
            session,
            markdown,
            model_picker_open,
            picker_provider,
            model_search,
            provider_model_state,
            input_value,
            sending,
            width,
        ),
        None => view_chat_history(
            sessions,
            active_session,
            has_any_provider,
            rename_target,
            rename_input,
            rename_input_id,
            width,
        ),
    }
}

fn view_chat_history<'a>(
    sessions: &'a [ChatSession],
    active_session: Option<&'a str>,
    has_any_provider: bool,
    rename_target: Option<&'a str>,
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
    width: f32,
) -> Element<'a, Message> {
    let new_chat_button = button(ui_text("+ New Chat").size(text_md()))
        .style(tree_button_style)
        .on_press(Message::ChatNewSession)
        .padding(row_padding())
        .width(Length::Fill);

    let provider_setup_prompt: Option<Element<'a, Message>> = if has_any_provider {
        None
    } else {
        Some(
            container(
                column![
                    ui_text("Seems like you have no providers set up.")
                        .size(text_md())
                        .color(theme().text_primary),
                    ui_text("Would you like to set it up?")
                        .size(text_sm())
                        .color(theme().text_muted),
                    button(ui_text("Set Up a Provider").size(text_md()))
                        .style(tree_button_style)
                        .on_press(Message::OpenProviderSettings)
                        .padding(row_padding()),
                ]
                .spacing(6)
                .align_x(iced::Alignment::Center),
            )
            .width(Length::Fill)
            .padding(row_padding())
            .style(context_menu_panel_style)
            .into(),
        )
    };

    let history: Element<'a, Message> = if sessions.is_empty() {
        container(
            column![
                ui_text("No chats yet").size(text_md()).color(theme().text_muted),
                ui_text("Start a new chat to begin").size(text_xs()).color(theme().text_muted),
            ]
            .spacing(space_1())
            .align_x(iced::Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into()
    } else {
        let items: Vec<Element<'a, Message>> = sessions
            .iter()
            .map(|session| {
                if rename_target == Some(session.id.as_str()) {
                    render_rename_row(rename_input, rename_input_id.clone())
                } else {
                    render_history_row(session, active_session == Some(session.id.as_str()))
                }
            })
            .collect();

        scrollable(column(items).spacing(2)).height(Length::Fill).into()
    };

    let mut content_items: Vec<Element<'a, Message>> = Vec::new();
    if let Some(prompt) = provider_setup_prompt {
        content_items.push(prompt);
    }
    content_items.push(new_chat_button.into());
    content_items.push(history);

    let content = column(content_items).spacing(space_2()).height(Length::Fill);

    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .padding(iced::Padding {
            top: 14.0,
            right: 2.0,
            bottom: 2.0,
            left: space_1(),
        })
        .style(sidebar_container_style)
        .into()
}

fn render_history_row(session: &ChatSession, is_active: bool) -> Element<'_, Message> {
    row![
        button(ui_text(session.title.as_str()).size(text_md()))
            .style(tab_button_style(is_active))
            .on_press(Message::ChatSelectSession(session.id.clone()))
            .padding(row_padding())
            .width(Length::Fill),
        button(ui_text("Rename").size(text_xs()).color(theme().text_muted))
            .style(tree_button_style)
            .on_press(Message::ChatRenameStart(session.id.clone()))
            .padding(row_action_padding()),
        button(ui_text("Delete").size(text_xs()).color(Color::from_rgb(0.86, 0.35, 0.35)))
            .style(tree_button_style)
            .on_press(Message::ChatDeleteSession(session.id.clone()))
            .padding(row_action_padding()),
    ]
    .spacing(2)
    .align_y(iced::Alignment::Center)
    .into()
}

fn render_rename_row<'a>(
    rename_input: &'a str,
    rename_input_id: iced::widget::Id,
) -> Element<'a, Message> {
    row![
        ui_text_input("Chat name", rename_input)
            .id(rename_input_id)
            .on_input(Message::ChatRenameInputChanged)
            .on_submit(Message::ChatRenameSubmit)
            .size(text_md())
            .padding(iced::Padding {
                top: space_1(),
                right: 6.0,
                bottom: space_1(),
                left: 6.0,
            })
            .style(rename_input_style)
            .width(Length::Fill),
        button(ui_text("Cancel").size(text_xs()).color(theme().text_muted))
            .style(tree_button_style)
            .on_press(Message::ChatRenameCancel)
            .padding(row_action_padding()),
    ]
    .spacing(space_1())
    .align_y(iced::Alignment::Center)
    .into()
}

#[allow(clippy::too_many_arguments)]
fn view_chat_conversation<'a>(
    session: &'a ChatSession,
    markdown: &'a ChatMarkdown,
    model_picker_open: bool,
    picker_provider: Option<&'a str>,
    model_search: &'a str,
    provider_model_state: &'a HashMap<String, ModelFetchState>,
    input_value: &'a str,
    sending: bool,
    width: f32,
) -> Element<'a, Message> {
    let header = row![
        button(ui_text("< Chats").size(text_sm()).color(theme().text_muted))
            .style(tree_button_style)
            .on_press(Message::ChatBackToHistory)
            .padding(iced::Padding {
                top: space_1(),
                right: 6.0,
                bottom: space_1(),
                left: 6.0,
            }),
        ui_text(session.title.as_str()).size(text_md()).color(theme().text_primary),
    ]
    .spacing(space_2())
    .align_y(iced::Alignment::Center);

    let thread = message_thread(session, markdown, sending);

    let model_trigger = model_trigger_button(session, model_picker_open);

    let input_row = row![
        ui_text_input("Message", input_value)
            .on_input(Message::ChatInputChanged)
            .on_submit(Message::ChatSend)
            .size(text_md())
            .padding(iced::Padding {
                top: 6.0,
                right: space_2(),
                bottom: 6.0,
                left: space_2(),
            })
            .style(rename_input_style)
            .width(Length::Fill),
        button(
            ui_text(if sending {
                "Stop"
            } else {
                "Send"
            })
            .size(text_md())
        )
        .style(tree_button_style)
        .on_press(if sending {
            Message::ChatCancel
        } else {
            Message::ChatSend
        })
        .padding(iced::Padding {
            top: 6.0,
            right: 10.0,
            bottom: 6.0,
            left: 10.0,
        }),
    ]
    .spacing(6)
    .align_y(iced::Alignment::Center);

    // The trigger sits directly above the input box; the picker (when
    // open) pops up directly above the trigger, anchored to the bottom of
    // the panel rather than the top.
    let mut items: Vec<Element<'a, Message>> = vec![header.into(), thread];
    if model_picker_open {
        let browse_provider = picker_provider
            .filter(|p| !p.is_empty())
            .or(Some(session.provider.as_str()).filter(|p| !p.is_empty()))
            .unwrap_or(PROVIDERS[0].name);
        items.push(model_picker(
            browse_provider,
            model_search,
            provider_model_state,
        ));
    }
    items.push(model_trigger);
    items.push(input_row.into());

    let content = column(items).spacing(10).height(Length::Fill);

    container(content)
        .width(Length::Fixed(width))
        .height(Length::Fill)
        .padding(iced::Padding {
            top: 14.0,
            right: 2.0,
            bottom: 2.0,
            left: space_1(),
        })
        .style(sidebar_container_style)
        .into()
}

/// Renders the session's messages as a scrollable list of bubbles.
///
/// Only user messages exist for now - sending a message just appends it
/// locally, since no provider is wired up yet.
fn message_thread<'a>(
    session: &'a ChatSession,
    markdown: &'a ChatMarkdown,
    sending: bool,
) -> Element<'a, Message> {
    if session.messages.is_empty() && !sending {
        return container(
            ui_text("Send a message to start the conversation")
                .size(text_sm())
                .color(theme().text_muted),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .into();
    }

    let mut bubbles: Vec<Element<'a, Message>> = session
        .messages
        .iter()
        .enumerate()
        .map(|(index, message)| message_bubble(message, markdown.items(session, index)))
        .collect();
    if sending {
        bubbles.push(
            container(ui_text("Assistant is typing...").size(text_sm()).color(theme().text_muted))
                .padding(iced::Padding {
                    top: 6.0,
                    right: space_2(),
                    bottom: 6.0,
                    left: space_2(),
                })
                .into(),
        );
    }

    scrollable(column(bubbles).spacing(6)).height(Length::Fill).into()
}

fn message_bubble<'a>(
    message: &'a ChatMessage,
    markdown_items: Option<&'a [markdown::Item]>,
) -> Element<'a, Message> {
    let role_label = match message.role {
        ChatRole::User => "You",
        ChatRole::Assistant => "Assistant",
    };

    let body: Element<'a, Message> = match (message.role, markdown_items) {
        (ChatRole::Assistant, Some(items)) => {
            container(markdown::view(items, markdown_settings()).map(Message::MarkdownLinkClicked))
                // Markdown body text inherits the container color, not its style.
                .style(|_| container::Style {
                    text_color: Some(theme().text_primary),
                    ..Default::default()
                })
                .into()
        },
        _ => ui_text(message.content.as_str())
            .size(text_body())
            .line_height(1.5)
            .color(theme().text_primary)
            .into(),
    };

    container(
        column![
            ui_text(role_label).size(text_xs()).color(theme().text_muted),
            body,
        ]
        .spacing(2),
    )
    .width(Length::Fill)
    .padding(iced::Padding {
        top: 6.0,
        right: space_2(),
        bottom: 6.0,
        left: space_2(),
    })
    .style(chat_message_bubble_style)
    .into()
}

fn markdown_settings() -> markdown::Settings {
    let colors = theme();
    let size = text_body();
    let mut settings = markdown::Settings::with_text_size(
        size,
        markdown::Style {
            font: appearance().ui_font,
            inline_code_highlight: markdown::Highlight {
                background: colors.bg_pressed.into(),
                border: iced::border::rounded(radius_sm()),
            },
            inline_code_padding: iced::padding::left(2).right(2),
            inline_code_color: colors.text_primary,
            inline_code_font: CODE_FONT,
            code_block_font: CODE_FONT,
            link_color: colors.accent,
        },
    );
    // The defaults (2x for h1, 0.75x for code) are sized for a full page,
    // not a narrow side panel.
    settings.h1_size = (size * 1.4).into();
    settings.h2_size = (size * 1.25).into();
    settings.h3_size = (size * 1.1).into();
    settings.h4_size = size.into();
    settings.code_size = (size * 0.9).into();
    settings.spacing = (size * 0.6).into();
    settings
}

/// The single "provider/model" field shown right above the message input.
/// Clicking it opens [`model_picker`] above itself.
fn model_trigger_button(session: &ChatSession, is_open: bool) -> Element<'_, Message> {
    let label = if session.provider.is_empty() || session.model.is_empty() {
        "Select model".to_string()
    } else {
        format!("{}/{}", session.provider, session.model)
    };

    button(
        row![
            ui_text(label).size(text_md()).color(theme().text_primary),
            Space::new().width(Length::Fill),
            ui_text(if is_open {
                "^"
            } else {
                "v"
            })
            .size(text_xs())
            .color(theme().text_muted),
        ]
        .align_y(iced::Alignment::Center),
    )
    .style(tree_button_style)
    .on_press(Message::ChatToggleModelPicker)
    .padding(row_padding())
    .width(Length::Fill)
    .into()
}

/// The expanded picker: a narrow column of provider badges on the left,
/// and a searchable list of that provider's models on the right - picking
/// a model commits both the provider and model to the session at once.
fn model_picker<'a>(
    browse_provider: &'a str,
    search: &'a str,
    provider_model_state: &'a HashMap<String, ModelFetchState>,
) -> Element<'a, Message> {
    let provider_column: Vec<Element<'a, Message>> = PROVIDERS
        .iter()
        .map(|provider| {
            let is_active = provider.name == browse_provider;
            button(ui_text(provider.badge).size(text_xs()))
                .style(tab_button_style(is_active))
                .on_press(Message::ChatPickerProviderSelected(
                    provider.name.to_string(),
                ))
                .padding(iced::Padding {
                    top: space_2(),
                    right: space_1(),
                    bottom: space_2(),
                    left: space_1(),
                })
                .width(Length::Fixed(32.0))
                .into()
        })
        .collect();

    let query = search.to_lowercase();
    let state =
        chat_providers::by_name(browse_provider).and_then(|p| provider_model_state.get(p.id));

    let model_list: Element<'a, Message> = match state {
        None => container(
            ui_text("No API key attached. Add one in Settings → Providers.")
                .size(text_xs())
                .color(theme().text_muted),
        )
        .padding(row_padding())
        .into(),
        Some(ModelFetchState::Loading) => {
            container(ui_text("Loading models...").size(text_xs()).color(theme().text_muted))
                .padding(row_padding())
                .into()
        },
        Some(ModelFetchState::Error(message)) => container(
            ui_text(format!("Failed to load models: {message}"))
                .size(text_xs())
                .color(theme().text_muted),
        )
        .padding(row_padding())
        .into(),
        Some(ModelFetchState::Loaded(models)) => {
            let matching_models: Vec<&str> = models
                .iter()
                .map(String::as_str)
                .filter(|model| query.is_empty() || model.to_lowercase().contains(&query))
                .collect();

            if matching_models.is_empty() {
                container(ui_text("No models found").size(text_xs()).color(theme().text_muted))
                    .padding(row_padding())
                    .into()
            } else {
                let provider_owned = browse_provider.to_string();
                let rows: Vec<Element<'a, Message>> = matching_models
                    .into_iter()
                    .map(|model| {
                        button(ui_text(model).size(text_md()))
                            .style(tree_button_style)
                            .on_press(Message::ChatModelPicked(
                                provider_owned.clone(),
                                model.to_string(),
                            ))
                            .padding(row_padding())
                            .width(Length::Fill)
                            .into()
                    })
                    .collect();
                scrollable(column(rows).spacing(2)).height(Length::Fixed(140.0)).into()
            }
        },
    };

    let search_box = ui_text_input("Search models...", search)
        .on_input(Message::ChatModelSearchChanged)
        .size(text_md())
        .padding(iced::Padding {
            top: space_1(),
            right: 6.0,
            bottom: space_1(),
            left: 6.0,
        })
        .style(rename_input_style)
        .width(Length::Fill);

    let right_column = column![search_box, model_list].spacing(6).width(Length::Fill);

    let picker_body = row![column(provider_column).spacing(2), right_column].spacing(space_2());

    container(picker_body)
        .padding(iced::Padding {
            top: space_2(),
            right: space_2(),
            bottom: space_2(),
            left: space_2(),
        })
        .width(Length::Fill)
        .style(context_menu_panel_style)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session_with(replies: &[&str]) -> ChatSession {
        let mut session = ChatSession::new("Claude Code account", "sonnet");
        for reply in replies {
            session.push(ChatMessage::user("question"));
            session.push(ChatMessage::assistant(*reply));
        }
        session
    }

    #[test]
    fn test_sync_parses_only_assistant_messages() {
        let session = session_with(&["**bold** reply"]);
        let mut cache = ChatMarkdown::default();
        cache.sync(Some(&session));
        assert_eq!(cache.items(&session, 0).map(<[_]>::len), Some(0));
        assert!(cache.items(&session, 1).is_some_and(|items| !items.is_empty()));
    }

    #[test]
    fn test_sync_appends_new_messages() {
        let mut session = session_with(&["first"]);
        let mut cache = ChatMarkdown::default();
        cache.sync(Some(&session));
        session.push(ChatMessage::assistant("second"));
        cache.sync(Some(&session));
        assert_eq!(cache.items.len(), session.messages.len());
    }

    #[test]
    fn test_sync_rebuilds_for_another_session() {
        let first = session_with(&["one", "two"]);
        let second = session_with(&["only"]);
        let mut cache = ChatMarkdown::default();
        cache.sync(Some(&first));
        cache.sync(Some(&second));
        assert_eq!(cache.items.len(), second.messages.len());
        assert!(cache.items(&first, 0).is_none());
    }

    #[test]
    fn test_sync_clears_without_session() {
        let session = session_with(&["reply"]);
        let mut cache = ChatMarkdown::default();
        cache.sync(Some(&session));
        cache.sync(None);
        assert!(cache.items(&session, 0).is_none());
    }
}
