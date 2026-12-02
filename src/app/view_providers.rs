use iced::widget::{column, Space};

use crate::features::ai_client::ModelFetchState;
use crate::features::chat_providers::{ProviderApi, ProviderInfo, PROVIDERS};

use super::*;

impl App {
    pub(super) fn view_settings_providers(&self) -> Element<'_, Message> {
        let heading = ui_text("Providers").size(18).color(theme().text_primary);
        let desc =
            ui_text("Attach an API key, or sign in with a Claude or ChatGPT account, for each provider you want to use from the chat tab.")
                .size(text_sm())
                .color(theme().text_dim);

        let separator = container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
            .style(|_theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.06))),
                ..Default::default()
            });

        let provider_tabs: Vec<Element<'_, Message>> = PROVIDERS
            .iter()
            .map(|provider| {
                let is_active = provider.id == self.providers_selected;
                let has_key = if provider.uses_account() {
                    matches!(
                        self.provider_model_state.get(provider.id),
                        Some(ModelFetchState::Loaded(_))
                    )
                } else {
                    self.provider_api_key(provider.id).is_some()
                };
                let label = if has_key {
                    format!("{} ●", provider.name)
                } else {
                    provider.name.to_string()
                };
                button(ui_text(label).size(text_md()))
                    .style(tab_button_style(is_active))
                    .on_press(Message::ProvidersSelect(provider.id.to_string()))
                    .padding(iced::Padding {
                        top: space_2(),
                        right: space_3(),
                        bottom: space_2(),
                        left: space_3(),
                    })
                    .into()
            })
            .collect();

        let selected = crate::features::chat_providers::by_id(&self.providers_selected);

        let key_field = ui_text_input("sk-...", &self.providers_key_input)
            .on_input(Message::ProvidersApiKeyChanged)
            .secure(!self.providers_key_visible)
            .size(text_md())
            .padding(iced::Padding {
                top: space_2(),
                right: space_3(),
                bottom: space_2(),
                left: space_3(),
            })
            .style(search_input_style)
            .width(Length::Fill);

        let visibility_btn = button(
            ui_text(if self.providers_key_visible {
                "Hide"
            } else {
                "Show"
            })
            .size(text_md()),
        )
        .style(tree_button_style)
        .on_press(Message::ProvidersToggleKeyVisibility)
        .padding(iced::Padding {
            top: space_2(),
            right: space_3(),
            bottom: space_2(),
            left: space_3(),
        });

        let key_row = row![key_field, visibility_btn]
            .spacing(space_2())
            .align_y(iced::Alignment::Center);

        let base_url_hint = ui_text(selected.map(|p| p.base_url).unwrap_or_default())
            .size(text_xs())
            .color(theme().text_dim);

        let save_btn = button(ui_text("Save").size(text_md()).color(theme().text_primary))
            .on_press(Message::ProvidersSave)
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

        let test_btn = button(ui_text("Test Connection").size(text_md()))
            .style(tree_button_style)
            .on_press(Message::ProvidersTestConnection(
                self.providers_selected.clone(),
            ))
            .padding(iced::Padding {
                top: space_2(),
                right: space_4(),
                bottom: space_2(),
                left: space_4(),
            });

        let remove_btn =
            button(ui_text("Remove").size(text_md()).color(Color::from_rgb(0.86, 0.35, 0.35)))
                .style(tree_button_style)
                .on_press(Message::ProvidersRemove(self.providers_selected.clone()))
                .padding(iced::Padding {
                    top: space_2(),
                    right: space_4(),
                    bottom: space_2(),
                    left: space_4(),
                });

        let actions_row = row![save_btn, test_btn, remove_btn].spacing(space_2());

        let sign_in_pending =
            self.providers_sign_in_pending.as_deref() == Some(self.providers_selected.as_str());
        let status: Element<'_, Message> = match self
            .provider_model_state
            .get(&self.providers_selected)
        {
            _ if sign_in_pending => ui_text("Finish signing in in your browser...")
                .size(text_sm())
                .color(theme().text_dim)
                .into(),
            None => Space::new().height(Length::Fixed(0.0)).into(),
            Some(ModelFetchState::Loading) => {
                ui_text("Testing connection...").size(text_sm()).color(theme().text_dim).into()
            },
            Some(ModelFetchState::Loaded(models)) => ui_text(format!(
                "Connected — {} model{} available",
                models.len(),
                if models.len() == 1 {
                    ""
                } else {
                    "s"
                }
            ))
            .size(text_sm())
            .color(Color::from_rgb(0.4, 0.75, 0.45))
            .into(),
            Some(ModelFetchState::Error(error)) => ui_text(format!("Connection failed: {error}"))
                .size(text_sm())
                .color(Color::from_rgb(0.86, 0.35, 0.35))
                .into(),
        };

        let form: Element<'_, Message> = match selected.filter(|p| p.uses_account()) {
            Some(provider) => account_form(provider, sign_in_pending),
            None => column![base_url_hint, key_row, actions_row].spacing(space_3()).into(),
        };

        column![
            heading,
            desc,
            separator,
            row(provider_tabs).spacing(space_1()),
            form,
            status,
        ]
        .spacing(space_3())
        .width(Length::Fill)
        .into()
    }
}

fn account_form(provider: &ProviderInfo, sign_in_pending: bool) -> Element<'_, Message> {
    let padding = iced::Padding {
        top: space_2(),
        right: space_4(),
        bottom: space_2(),
        left: space_4(),
    };

    let (about, sign_in): (&str, Element<'_, Message>) = match provider.api {
        ProviderApi::CodexAccount => (
            "Uses the Codex CLI (`codex app-server`) signed in with your ChatGPT account. Codex keeps the login; Pinel never stores its tokens. Usage counts against your ChatGPT plan's limits.",
            button(ui_text("Sign in with ChatGPT").size(text_md()))
                .style(tree_button_style)
                .on_press_maybe(
                    (!sign_in_pending).then(|| Message::ProvidersSignIn(provider.id.to_string())),
                )
                .padding(padding)
                .into(),
        ),
        _ => (
            "Uses the Claude Code CLI (`claude`) signed in with your Claude subscription. Claude Code keeps the login; Pinel never stores its tokens. Usage counts against your plan's limits. To sign in, run `claude auth login` in a terminal.",
            button(ui_text("Copy Sign-in Command").size(text_md()))
                .style(tree_button_style)
                .on_press(Message::CopyText("claude auth login".to_string()))
                .padding(padding)
                .into(),
        )
    };

    let check_btn = button(ui_text("Check Again").size(text_md()))
        .style(tree_button_style)
        .on_press(Message::ProvidersTestConnection(provider.id.to_string()))
        .padding(padding);

    column![
        ui_text(about).size(text_sm()).color(theme().text_dim),
        row![sign_in, check_btn].spacing(space_2()),
    ]
    .spacing(space_3())
    .into()
}
