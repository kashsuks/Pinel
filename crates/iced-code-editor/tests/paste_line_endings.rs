//! Regression tests for line endings in pasted text: CRLF and CR must be
//! normalised to LF so no literal `\r` ends up in the buffer.

use iced_code_editor::{CodeEditor, Message};

#[test]
fn test_handle_paste_msg_normalizes_crlf() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::Paste("a\r\nb".to_string()));
    assert_eq!(editor.content(), "a\nb");
}

#[test]
fn test_handle_ime_commit_msg_normalizes_crlf() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::ImeCommit("a\r\nb\rc".to_string()));
    assert_eq!(editor.content(), "a\nb\nc");
}
