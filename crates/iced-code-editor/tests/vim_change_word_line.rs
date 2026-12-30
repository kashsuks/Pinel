//! Integration tests for Vim `cw`, `dw` and `cc` matching Vim's behaviour.

use iced_code_editor::{CodeEditor, Message, VimMode};

fn vim_keys(editor: &mut CodeEditor, keys: &str) {
    for key in keys.chars() {
        let _ = editor.update(&Message::VimKey(key));
    }
}

#[test]
fn test_vim_editing_cw_dw_cc_match_vim() -> Result<(), Box<dyn std::error::Error>> {
    // `cw` on a word behaves like `ce`: only "foo" is removed, so the
    // space before "bar" survives and typed text would land before it.
    let mut changed_word = CodeEditor::new("foo bar", "txt").with_vim_enabled(true);
    vim_keys(&mut changed_word, "cw");
    assert_eq!(changed_word.content(), " bar", "keys: cw");
    assert_eq!(changed_word.vim_mode(), Some(VimMode::Insert));

    // `cw` on the last character of a word changes only that character.
    let mut single = CodeEditor::new("x bar", "txt").with_vim_enabled(true);
    vim_keys(&mut single, "cw");
    assert_eq!(single.content(), " bar", "cw on a one-character word");

    // `dw` on the last word of a line stops at the end of that line.
    let mut deleted_word = CodeEditor::new("foo\n    bar", "txt").with_vim_enabled(true);
    vim_keys(&mut deleted_word, "dw");
    assert_eq!(deleted_word.content(), "\n    bar", "keys: dw");

    // Counted `dw` may cross lines for earlier steps; only the last step stops at line end.
    for keys in ["2dw", "d2w"] {
        let mut counted = CodeEditor::new("one\n    two three", "txt").with_vim_enabled(true);
        vim_keys(&mut counted, keys);
        assert_eq!(counted.content(), "three", "keys: {keys}");

        // An empty line counts as a word in Vim, so the count stops on it first.
        let mut blank = CodeEditor::new("one\n\ntwo three", "txt").with_vim_enabled(true);
        vim_keys(&mut blank, keys);
        assert_eq!(blank.content(), "two three", "empty line, keys: {keys}");
    }

    // `dw` on the last word of a line keeps the line break and indentation of the next line.
    let mut last_word = CodeEditor::new("one two\n    three", "txt").with_vim_enabled(true);
    vim_keys(&mut last_word, "wdw");
    assert_eq!(last_word.content(), "one \n    three", "keys: wdw");

    // `cc` keeps an empty line so Insert mode starts on the changed line.
    let mut changed_line = CodeEditor::new("one\ntwo\nthree", "txt").with_vim_enabled(true);
    vim_keys(&mut changed_line, "j");
    vim_keys(&mut changed_line, "cc");
    assert_eq!(changed_line.content(), "one\n\nthree", "keys: cc");
    assert_eq!(changed_line.vim_mode(), Some(VimMode::Insert));
    assert_eq!(changed_line.cursor_position(), (1, 0));
    Ok(())
}

#[test]
fn test_vim_editing_dw_cw_on_empty_line() -> Result<(), Box<dyn std::error::Error>> {
    let mut deleted = CodeEditor::new("one\n\nthree", "txt").with_vim_enabled(true);
    vim_keys(&mut deleted, "jdw");
    assert_eq!(deleted.content(), "one\nthree", "keys: jdw");

    let mut changed = CodeEditor::new("one\n\nthree", "txt").with_vim_enabled(true);
    vim_keys(&mut changed, "jcw");
    assert_eq!(changed.content(), "one\n\nthree", "keys: jcw");
    assert_eq!(changed.vim_mode(), Some(VimMode::Insert));
    assert_eq!(changed.cursor_position(), (1, 0));
    Ok(())
}

#[test]
fn test_vim_editing_dw_at_end_of_buffer() -> Result<(), Box<dyn std::error::Error>> {
    let mut last_word = CodeEditor::new("one two", "txt").with_vim_enabled(true);
    vim_keys(&mut last_word, "wdw");
    assert_eq!(last_word.content(), "one ", "keys: wdw");

    let mut trailing = CodeEditor::new("foo   ", "txt").with_vim_enabled(true);
    vim_keys(&mut trailing, "3ldw");
    assert_eq!(trailing.content(), "foo", "keys: 3ldw");
    Ok(())
}

#[test]
fn test_vim_editing_cc_on_blank_line_adds_no_undo_step() -> Result<(), Box<dyn std::error::Error>> {
    // The only undo step should be the `x`, so one undo restores the text.
    let mut editor = CodeEditor::new("one\n\nthree", "txt").with_vim_enabled(true);
    vim_keys(&mut editor, "xjcc");
    assert_eq!(editor.content(), "ne\n\nthree");
    assert_eq!(editor.vim_mode(), Some(VimMode::Insert));
    let _ = editor.update(&Message::Undo);
    assert_eq!(editor.content(), "one\n\nthree");
    Ok(())
}
