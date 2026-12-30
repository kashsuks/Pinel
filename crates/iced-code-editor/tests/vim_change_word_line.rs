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
