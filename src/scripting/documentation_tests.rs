//! Execute the examples users copy from the customization guides.

use super::{BufferSnapshot, EditorCommand, EventPayload, ScriptRuntime};
use crate::config::{
    plugins::read_plugin,
    preferences::EditorPreferences,
    theme_manager::{read_theme_source, ThemeLibrary},
};

const GUIDE: &str = include_str!("../../DOCS/CUSTOMIZATION.md");
const COLORS: &str = include_str!("../../DOCS/CODE_EDITOR_COLOR_CUSTOMIZATION.md");

fn blocks<'a>(document: &'a str, language: &str) -> Vec<&'a str> {
    let marker = format!("```{language}\n");
    document
        .split(&marker)
        .skip(1)
        .filter_map(|part| part.split_once("\n```").map(|(code, _)| code))
        .collect()
}

fn buffer() -> BufferSnapshot {
    BufferSnapshot {
        path: Some(std::env::temp_dir().join("example.rs")),
        name: "example.rs".into(),
        language: "rs".into(),
        text: "one two\n三".into(),
        line: 1,
        column: 1,
        ..Default::default()
    }
}

#[test]
fn test_documented_theme_examples_build_without_warnings() -> Result<(), String> {
    let examples: Vec<_> = blocks(COLORS, "lua")
        .into_iter()
        .filter(|code| code.starts_with("-- example: theme"))
        .collect();
    assert_eq!(examples.len(), 2, "theme examples must stay covered");
    for example in examples {
        let (source, warnings) = read_theme_source("documented.lua", "Documented", example);
        assert!(source.ran);
        assert!(warnings.is_empty(), "{warnings:?}");
        let loaded = ThemeLibrary::builtin().build_loaded(&source);
        assert!(!loaded.broken);
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    }
    Ok(())
}

#[test]
fn test_documented_init_examples_execute_commands_and_events() -> Result<(), String> {
    let mut count = 0;
    for example in blocks(GUIDE, "lua").into_iter().chain(blocks(COLORS, "lua")) {
        if !example.starts_with("-- example: init") {
            continue;
        }
        count += 1;
        let runtime = ScriptRuntime::new()?;
        let mut prefs = EditorPreferences::default();
        runtime.set_options(prefs.option_snapshot());
        runtime.set_buffer(Some(buffer()));
        runtime.run(example, "documented-init.lua")?;
        for (command, _) in runtime.user_commands() {
            assert!(runtime.run_user_command(&command)?);
        }
        let errors = runtime.emit(
            "buffer_open",
            &EventPayload::buffer(&std::env::temp_dir().join("example.rs")),
        );
        assert!(errors.is_empty(), "{errors:?}");
        let mut theme = crate::theme::builtin_theme("Nord");
        for command in runtime.take_commands() {
            match command {
                EditorCommand::SetOption { name, value } => prefs.set_option(&name, value)?,
                EditorCommand::SetThemeColor { name, value } => {
                    theme.set_named_color(&name, crate::theme::parse_hex_color(&value)?)?
                },
                _ => {},
            }
        }
    }
    assert_eq!(count, 4, "all init examples must stay covered");
    Ok(())
}

#[test]
fn test_documented_plugin_manifest_and_word_count_work() -> Result<(), Box<dyn std::error::Error>> {
    let manifests = blocks(GUIDE, "toml");
    assert_eq!(manifests.len(), 1);
    let examples: Vec<_> = blocks(GUIDE, "lua")
        .into_iter()
        .filter(|code| code.starts_with("-- example: plugin"))
        .collect();
    assert_eq!(examples.len(), 1);
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("plugin.toml"), manifests[0])?;
    std::fs::write(dir.path().join("init.lua"), examples[0])?;
    let info = read_plugin(dir.path());
    assert!(info.error.is_none(), "{:?}", info.error);
    assert!(info.permissions.is_empty());
    let loaded = super::load_plugin(dir.path(), "word-count", &[], &EditorPreferences::default());
    assert!(loaded.error.is_none(), "{:?}", loaded.error);
    let runtime = loaded.runtime.ok_or("runtime not loaded")?;
    assert_eq!(
        runtime.status_items().first().map(|i| i.text.as_str()),
        Some("words: 0")
    );
    runtime.set_buffer(Some(buffer()));
    assert!(runtime.emit("startup_done", &EventPayload::None).is_empty());
    assert_eq!(
        runtime.status_items().first().map(|i| i.text.as_str()),
        Some("words: 3")
    );
    runtime.set_buffer(None);
    assert!(runtime.emit("tab_changed", &EventPayload::None).is_empty());
    assert_eq!(
        runtime.status_items().first().map(|i| i.text.as_str()),
        Some("words: 0")
    );
    Ok(())
}
