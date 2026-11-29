//! Loading `~/.config/pinel/theme.lua` and locating the config directory.

use std::{fs, path::PathBuf};

use crate::theme::{theme_from_entries, ThemeColors};

/// Name the custom theme from `theme.lua` is shown under.
pub const CUSTOM_THEME_NAME: &str = "Custom (theme.lua)";

/// Builds a theme from the source of a theme file named `file_name`.
///
/// The file runs in a restricted Lua engine (no files, no programs) and
/// must return a table of colours: palette slots (`bg2 = "#1e1e2e"`), token
/// overrides (`["syntax.keyword"] = "#cba6f7"`) or older Catppuccin-style
/// keys (`base`, `mauve`, …). See [`theme_from_entries`].
///
/// Returns the theme plus a warning, prefixed with `file_name`, for
/// everything that was ignored.
pub fn parse_theme(file_name: &str, content: &str) -> (ThemeColors, Vec<String>) {
    let mut warnings = Vec::new();
    let mut entries = match eval_theme_entries(file_name, content, &mut warnings) {
        Ok(entries) => entries,
        Err(err) => {
            warnings.push(err);
            Vec::new()
        },
    };
    // Lua tables have no order; sort so results and warnings are stable.
    entries.sort();

    let (theme, problems) = theme_from_entries(CUSTOM_THEME_NAME, &entries);
    warnings.extend(problems.into_iter().map(|p| format!("{file_name}: {p}")));
    (theme, warnings)
}

/// Runs `content` in a restricted engine and returns the `key = "value"`
/// string pairs of the table it returns. Entries that aren't string pairs
/// are skipped with a warning. The engine is dropped before returning, so
/// nothing Lua-owned escapes.
fn eval_theme_entries(
    file_name: &str,
    content: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, String)>, String> {
    let lua = crate::scripting::restricted_lua().map_err(|e| format!("{file_name}: {e}"))?;
    let value: mlua::Value = lua
        .load(content)
        .set_name(format!("={file_name}"))
        .eval()
        .map_err(|e| crate::scripting::lua_error_message(&e))?;
    let table = match value {
        mlua::Value::Table(table) => table,
        mlua::Value::Nil => {
            return Err(format!(
                "{file_name}: the file must `return {{ ... }}` a table"
            ))
        },
        other => {
            return Err(format!(
                "{file_name}: expected the file to return a table, got a {}",
                other.type_name()
            ))
        },
    };

    let mut entries = Vec::new();
    for pair in table.pairs::<mlua::Value, mlua::Value>() {
        let (key, value) = match pair {
            Ok(pair) => pair,
            Err(err) => {
                warnings.push(format!("{file_name}: {err}"));
                continue;
            },
        };
        let Some(key) = lua_text(&key) else {
            warnings.push(format!("{file_name}: ignored non-text key {key:?}"));
            continue;
        };
        let Some(value) = lua_text(&value) else {
            warnings.push(format!(
                "{file_name}: `{key}` should be a colour string like \"#1e1e2e\""
            ));
            continue;
        };
        entries.push((key, value));
    }
    Ok(entries)
}

/// `value` as a Rust string if it's a Lua string.
fn lua_text(value: &mlua::Value) -> Option<String> {
    value.as_string().and_then(|s| s.to_str().ok()).map(|s| s.to_string())
}

/// The Pinel config directory, `~/.config/pinel`.
pub fn get_config_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("pinel")
}

/// Path of the user's custom theme, `~/.config/pinel/theme.lua`.
pub fn get_theme_path() -> PathBuf {
    get_config_dir().join("theme.lua")
}

/// Loads `theme.lua`, returning the theme plus anything the user should be
/// told about. A missing file isn't a warning; it gives the default palette.
pub fn load_theme_with_warnings() -> (ThemeColors, Vec<String>) {
    let path = get_theme_path();
    match fs::read_to_string(&path) {
        Ok(content) => parse_theme("theme.lua", &content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            parse_theme("theme.lua", "return {}")
        },
        Err(err) => {
            let (theme, _) = parse_theme("theme.lua", "return {}");
            (
                theme,
                vec![format!("couldn't read {}: {err}", path.display())],
            )
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::parse_hex_color;

    fn parse(content: &str) -> (ThemeColors, Vec<String>) {
        parse_theme("theme.lua", content)
    }

    #[test]
    fn test_parse_theme_reports_unknown_keys() {
        let (_, warnings) = parse("return {\n    bsae = \"#000000\",\n    bg3 = \"#123456\",\n}\n");
        assert_eq!(
            warnings,
            vec!["theme.lua: unknown colour `bsae` (did you mean `base`?)".to_string()]
        );
    }

    #[test]
    fn test_parse_theme_invalid_colour_warns() {
        let (_, warnings) = parse("return {\n    base = \"#fff\",\n}\n");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].starts_with("theme.lua: `base`:"),
            "{warnings:?}"
        );
    }

    #[test]
    fn test_parse_theme_syntax_error_reports_line() {
        let (_, warnings) = parse("return {\n  base = \"#000000\"\n  text = }");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("theme.lua:3:"), "{warnings:?}");
    }

    #[test]
    fn test_parse_theme_one_line_table() -> Result<(), String> {
        let (theme, warnings) = parse(r##"return { base = "#000000", text = "#ffffff" }"##);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.bg_editor, parse_hex_color("#000000")?);
        assert_eq!(theme.text_primary, parse_hex_color("#ffffff")?);
        Ok(())
    }

    #[test]
    fn test_parse_theme_variables_and_expressions() -> Result<(), String> {
        let content = r##"
            local dark = "#101010"
            local function hex(r, g, b) return string.format("#%02x%02x%02x", r, g, b) end
            return { bg2 = dark, bg1 = dark, bg0 = hex(1, 2, 3) } -- trailing comment
        "##;
        let (theme, warnings) = parse(content);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.bg_editor, parse_hex_color("#101010")?);
        assert_eq!(theme.bg_tab_bar, parse_hex_color("#010203")?);
        Ok(())
    }

    #[test]
    fn test_parse_theme_token_keys() -> Result<(), String> {
        let (theme, warnings) = parse(
            r##"return { ["tab.active.background"] = "#ff0000", ["syntax.keyword"] = "#00ff00" }"##,
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.bg_tab_active, parse_hex_color("#ff0000")?);
        assert_eq!(theme.syntax.keyword, parse_hex_color("#00ff00")?);
        Ok(())
    }

    #[test]
    fn test_parse_theme_missing_return_warns() {
        let (_, warnings) = parse("local x = 1");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("must `return"), "{warnings:?}");
    }

    #[test]
    fn test_parse_theme_non_string_value_warns() {
        let (_, warnings) = parse("return { base = 42 }");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("`base` should be a colour string"),
            "{warnings:?}"
        );
    }

    #[test]
    fn test_parse_theme_cannot_use_os() {
        let (_, warnings) = parse("os.execute('true') return {}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn test_parse_theme_old_full_catppuccin_file_has_no_warnings() {
        let content = r##"return {
            rosewater = "#f5e0dc", flamingo = "#f2cdcd", pink = "#f5c2e7", mauve = "#cba6f7",
            red = "#f38ba8", maroon = "#eba0ac", peach = "#fab387", yellow = "#f9e2af",
            green = "#a6e3a1", teal = "#94e2d5", sky = "#89dceb", sapphire = "#74c7ec",
            blue = "#89b4fa", lavender = "#b4befe", text = "#cdd6f4", subtext1 = "#bac2de",
            subtext0 = "#a6adc8", overlay2 = "#9399b2", overlay1 = "#7f849c",
            overlay0 = "#6c7086", surface2 = "#585b70", surface1 = "#45475a",
            surface0 = "#313244", base = "#1e1e2e", mantle = "#181825", crust = "#11111b",
        }"##;
        let (theme, warnings) = parse(content);
        assert!(warnings.is_empty(), "{warnings:?}");
        let (default, _) = parse("return {}");
        assert_eq!(theme.bg_editor, default.bg_editor);
        assert_eq!(theme.syntax, default.syntax);
    }

    #[test]
    fn config_dir_is_dot_config_pine_under_the_home_directory() {
        let dir = get_config_dir();

        assert!(dir.ends_with(".config/pinel"));
        // must be anchored at the real home directory
        let home = dirs::home_dir().expect("test machine has a home directory");
        assert_eq!(dir, home.join(".config").join("pinel"));
        assert!(dir.is_absolute());
    }
}
