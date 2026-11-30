use iced::Element;

use crate::message::Message;

pub fn empty_editor<'a>() -> Element<'a, Message> {
    crate::theme::ui_text("").into()
}
