//! Regression tests for line endings in pasted text: CRLF must be
//! normalised to LF, while a lone `\r` stays a literal character.

use iced_code_editor::{CodeEditor, Message};

#[test]
fn test_handle_paste_msg_normalizes_crlf() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::Paste("a\r\nb".to_string()));
    assert_eq!(editor.content(), "a\nb");
}

#[test]
fn test_handle_paste_msg_keeps_lone_cr() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::Paste("a\rb".to_string()));
    assert_eq!(editor.content(), "a\rb");
}

#[test]
fn test_handle_paste_msg_splits_crlf_per_cursor() {
    let mut editor = CodeEditor::new("a\nb", "py");
    let _ = editor.update(&Message::AddCursorBelow);
    let _ = editor.update(&Message::Paste("x\r\ny".to_string()));
    assert_eq!(editor.content(), "xa\nyb");
}

#[test]
fn test_handle_ime_commit_msg_normalizes_crlf() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::ImeCommit("a\r\nb".to_string()));
    assert_eq!(editor.content(), "a\nb");
}

#[test]
fn test_handle_ime_commit_msg_bare_cr_inserts_newline() {
    let mut editor = CodeEditor::new("", "py");
    let _ = editor.update(&Message::ImeCommit("\r".to_string()));
    assert_eq!(editor.content(), "\n");
}
