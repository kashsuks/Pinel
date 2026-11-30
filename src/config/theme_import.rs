//! Import TextMate colours into Pinel's palette and syntax tokens.
//!
//! The mapping samples common TextMate scopes. Pinel keeps its own scope
//! groups and font styles, so this is a colour import, not exact reproduction
//! of every language-specific rule in the original theme.

use std::io::Cursor;

use syntect::{
    highlighting::{Color, Highlighter, Theme, ThemeSet},
    parsing::Scope,
};

use super::theme_manager::ThemeSource;

/// Reads a `.tmTheme` XML plist. Invalid files remain listed as broken themes
/// so live reload can retain the last working colours and show the error.
pub fn read_textmate_source(
    file_name: &str,
    default_name: &str,
    content: &str,
) -> (ThemeSource, Vec<String>) {
    let mut source = ThemeSource {
        name: default_name.to_string(),
        file_name: file_name.to_string(),
        extends: None,
        entries: Vec::new(),
        ran: false,
    };
    match ThemeSet::load_from_reader(&mut Cursor::new(content.as_bytes())) {
        Ok(theme) => {
            if let Some(name) = theme.name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                source.name = name.to_string();
            }
            source.entries = color_entries(&theme);
            source.ran = true;
            (source, Vec::new())
        },
        Err(err) => (
            source,
            vec![format!(
                "{file_name}: couldn't import TextMate theme: {err}"
            )],
        ),
    }
}

fn hex(c: Color) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

fn blend(bg: Color, fg: Color, amount: f32) -> Color {
    let channel = |b: u8, f: u8| (b as f32 + (f as f32 - b as f32) * amount).round() as u8;
    Color {
        r: channel(bg.r, fg.r),
        g: channel(bg.g, fg.g),
        b: channel(bg.b, fg.b),
        a: 255,
    }
}

fn color_entries(theme: &Theme) -> Vec<(String, String)> {
    let bg = theme.settings.background.unwrap_or(Color {
        r: 30,
        g: 30,
        b: 46,
        a: 255,
    });
    let light = u32::from(bg.r) + u32::from(bg.g) + u32::from(bg.b) > 3 * 128;
    let fg = theme.settings.foreground.unwrap_or(if light {
        Color::BLACK
    } else {
        Color::WHITE
    });
    let mut entries = Vec::new();
    let mut put = |key: &str, color: Color| entries.push((key.to_string(), hex(color)));
    // Neutral panel colours keep imported light themes light and dark themes dark.
    for (key, amount) in [
        ("bg0", 0.0),
        ("bg1", 0.025),
        ("bg2", 0.0),
        ("bg3", 0.07),
        ("bg4", 0.12),
        ("bg5", 0.18),
    ] {
        put(key, blend(bg, fg, amount));
    }
    for (key, amount) in [
        ("fg0", 1.0),
        ("fg1", 0.9),
        ("fg2", 0.75),
        ("fg3", 0.6),
        ("fg4", 0.5),
        ("fg5", 0.4),
    ] {
        put(key, blend(bg, fg, amount));
    }
    let highlighter = Highlighter::new(theme);
    for (token, scope, palette) in [
        ("syntax.comment", "comment.line", None),
        ("syntax.keyword", "keyword.control", Some("purple")),
        ("syntax.function", "entity.name.function", Some("blue")),
        ("syntax.type", "entity.name.type", Some("yellow")),
        ("syntax.string", "string.quoted.double", Some("green")),
        ("syntax.number", "constant.numeric", Some("orange")),
        ("syntax.constant", "constant.language", None),
        ("syntax.variable", "variable.other", None),
        (
            "syntax.property",
            "variable.other.property",
            Some("lavender"),
        ),
        ("syntax.operator", "keyword.operator", Some("red")),
        ("syntax.punctuation", "punctuation.separator", None),
    ] {
        if let Ok(scope) = Scope::new(scope) {
            let color = highlighter.style_mod_for_stack(&[scope]).foreground.unwrap_or(fg);
            put(token, color);
            if let Some(palette) = palette {
                put(palette, color);
            }
        }
    }
    put("syntax.foreground", fg);
    put("syntax.background", bg);
    for (tokens, color) in [
        (&["syntax.caret"][..], theme.settings.caret),
        (
            &["syntax.line_highlight", "editor.current_line"][..],
            theme.settings.line_highlight,
        ),
        (
            &["editor.selection", "selection"][..],
            theme.settings.selection,
        ),
        (&["editor.gutter.background"][..], theme.settings.gutter),
        (
            &["editor.line_number"][..],
            theme.settings.gutter_foreground,
        ),
        (&["accent.primary"][..], theme.settings.accent),
        (&["editor.search_match"][..], theme.settings.find_highlight),
    ] {
        if let Some(color) = color {
            for token in tokens {
                put(token, color);
            }
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::theme_manager::ThemeLibrary, theme::parse_hex_color};

    const SAMPLE: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>name</key><string>Imported Light</string>
<key>settings</key><array>
<dict><key>settings</key><dict>
<key>foreground</key><string>#112233</string><key>background</key><string>#fafafa</string>
<key>selection</key><string>#12345680</string></dict></dict>
<dict><key>scope</key><string>keyword</string><key>settings</key><dict>
<key>foreground</key><string>#ff0000</string></dict></dict>
<dict><key>scope</key><string>keyword.control</string><key>settings</key><dict>
<key>foreground</key><string>#008800</string></dict></dict>
<dict><key>scope</key><string>string, comment</string><key>settings</key><dict>
<key>foreground</key><string>#345678</string></dict></dict>
</array></dict></plist>"##;

    #[test]
    fn test_read_textmate_source_maps_colors_and_specific_scopes() -> Result<(), String> {
        let (source, warnings) = read_textmate_source("light.tmTheme", "light", SAMPLE);
        assert!(source.ran);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(source.name, "Imported Light");
        let (theme, warnings) = ThemeLibrary::builtin().build(&source);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.syntax.keyword, parse_hex_color("#008800")?);
        assert_eq!(theme.syntax.string, parse_hex_color("#345678")?);
        assert_eq!(theme.syntax.comment, theme.syntax.string);
        assert_eq!(theme.bg_editor, parse_hex_color("#fafafa")?);
        assert_eq!(
            theme.editor_style.selection_color,
            parse_hex_color("#12345680")?
        );
        assert_eq!(theme.syntax.variable, parse_hex_color("#112233")?);
        assert!(theme.text_primary.r < theme.bg_secondary.r);
        Ok(())
    }

    #[test]
    fn test_read_textmate_source_rejects_malformed_file() {
        let (source, warnings) = read_textmate_source("broken.tmTheme", "broken", "not XML");
        assert!(!source.ran);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("broken.tmTheme:"));
        assert!(ThemeLibrary::builtin().build_loaded(&source).broken);
    }

    #[test]
    fn test_import_discovery_inheritance_and_reload() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        std::fs::write(dir.path().join("light.tmTheme"), SAMPLE)?;
        std::fs::write(
            dir.path().join("override.lua"),
            r##"return {name = "My Light", extends = "Imported Light", ["syntax.keyword"] = "#abcdef"}"##,
        )?;
        let library = ThemeLibrary::with_user_themes(dir.path());
        let (theme, warnings) = library.build_named("My Light").ok_or("theme not discovered")?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.syntax.keyword, parse_hex_color("#abcdef")?);
        assert_eq!(theme.bg_editor, parse_hex_color("#fafafa")?);
        // An invalid edit is rejected by the same path used for live reload.
        std::fs::write(dir.path().join("light.tmTheme"), "broken")?;
        let library = ThemeLibrary::with_user_themes(dir.path());
        let source = library.get("light").ok_or("broken file not listed")?;
        assert!(library.build_loaded(source).broken);
        Ok(())
    }
}
