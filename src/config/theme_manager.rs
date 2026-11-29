use std::{fs, io::Write, path::PathBuf};

#[derive(Debug, Clone)]
pub struct ThemeColors {
    pub rosewater: String,
    pub flamingo: String,
    pub pink: String,
    pub mauve: String,
    pub red: String,
    pub maroon: String,
    pub peach: String,
    pub yellow: String,
    pub green: String,
    pub teal: String,
    pub sky: String,
    pub sapphire: String,
    pub blue: String,
    pub lavender: String,
    pub text: String,
    pub subtext1: String,
    pub subtext0: String,
    pub overlay2: String,
    pub overlay1: String,
    pub overlay0: String,
    pub surface2: String,
    pub surface1: String,
    pub surface0: String,
    pub base: String,
    pub mantle: String,
    pub crust: String,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            rosewater: "#f5e0dc".to_string(),
            flamingo: "#f2cdcd".to_string(),
            pink: "#f5c2e7".to_string(),
            mauve: "#cba6f7".to_string(),
            red: "#f38ba8".to_string(),
            maroon: "#eba0ac".to_string(),
            peach: "#fab387".to_string(),
            yellow: "#f9e2af".to_string(),
            green: "#a6e3a1".to_string(),
            teal: "#94e2d5".to_string(),
            sky: "#89dceb".to_string(),
            sapphire: "#74c7ec".to_string(),
            blue: "#89b4fa".to_string(),
            lavender: "#b4befe".to_string(),
            text: "#cdd6f4".to_string(),
            subtext1: "#bac2de".to_string(),
            subtext0: "#a6adc8".to_string(),
            overlay2: "#9399b2".to_string(),
            overlay1: "#7f849c".to_string(),
            overlay0: "#6c7086".to_string(),
            surface2: "#585b70".to_string(),
            surface1: "#45475a".to_string(),
            surface0: "#313244".to_string(),
            base: "#1e1e2e".to_string(),
            mantle: "#181825".to_string(),
            crust: "#11111b".to_string(),
        }
    }
}

#[allow(dead_code)]
impl ThemeColors {
    pub fn to_lua(&self) -> String {
        format!(
            r#"-- Pinel Theme Configuration
-- Edit these hex color values to customize your theme

return {{
    rosewater = "{}",
    flamingo = "{}",
    pink = "{}",
    mauve = "{}",
    red = "{}",
    maroon = "{}",
    peach = "{}",
    yellow = "{}",
    green = "{}",
    teal = "{}",
    sky = "{}",
    sapphire = "{}",
    blue = "{}",
    lavender = "{}",
    text = "{}",
    subtext1 = "{}",
    subtext0 = "{}",
    overlay2 = "{}",
    overlay1 = "{}",
    overlay0 = "{}",
    surface2 = "{}",
    surface1 = "{}",
    surface0 = "{}",
    base = "{}",
    mantle = "{}",
    crust = "{}",
}}
"#,
            self.rosewater,
            self.flamingo,
            self.pink,
            self.mauve,
            self.red,
            self.maroon,
            self.peach,
            self.yellow,
            self.green,
            self.teal,
            self.sky,
            self.sapphire,
            self.blue,
            self.lavender,
            self.text,
            self.subtext1,
            self.subtext0,
            self.overlay2,
            self.overlay1,
            self.overlay0,
            self.surface2,
            self.surface1,
            self.surface0,
            self.base,
            self.mantle,
            self.crust,
        )
    }

    pub fn from_lua(content: &str) -> Result<Self, String> {
        Ok(Self::parse_lua(content).0)
    }

    /// Runs `theme.lua` in a restricted Lua engine (no files, no programs)
    /// and reads the table it returns. Any valid Lua works: one-line tables,
    /// local variables, computed values.
    ///
    /// Returns the palette plus a warning for everything that was ignored:
    /// script errors, unknown keys and invalid colours. Ignored values keep
    /// their default.
    pub fn parse_lua(content: &str) -> (Self, Vec<String>) {
        let mut theme = Self::default();
        let mut warnings = Vec::new();

        let mut entries = match eval_theme_entries(content, &mut warnings) {
            Ok(entries) => entries,
            Err(err) => {
                warnings.push(err);
                return (theme, warnings);
            },
        };
        // Lua tables have no order; sort so warnings are stable.
        entries.sort();

        for (key, value) in entries {
            let Some(slot) = theme.slot_mut(&key) else {
                warnings.push(format!("theme.lua: unknown colour `{key}`"));
                continue;
            };
            if let Err(err) = crate::theme::parse_hex_color(&value) {
                warnings.push(format!("theme.lua: `{key}`: {err}"));
                continue;
            }
            *slot = value;
        }

        (theme, warnings)
    }

    /// The field for palette key `key`, or `None` if there is no such key.
    fn slot_mut(&mut self, key: &str) -> Option<&mut String> {
        Some(match key {
            "rosewater" => &mut self.rosewater,
            "flamingo" => &mut self.flamingo,
            "pink" => &mut self.pink,
            "mauve" => &mut self.mauve,
            "red" => &mut self.red,
            "maroon" => &mut self.maroon,
            "peach" => &mut self.peach,
            "yellow" => &mut self.yellow,
            "green" => &mut self.green,
            "teal" => &mut self.teal,
            "sky" => &mut self.sky,
            "sapphire" => &mut self.sapphire,
            "blue" => &mut self.blue,
            "lavender" => &mut self.lavender,
            "text" => &mut self.text,
            "subtext1" => &mut self.subtext1,
            "subtext0" => &mut self.subtext0,
            "overlay2" => &mut self.overlay2,
            "overlay1" => &mut self.overlay1,
            "overlay0" => &mut self.overlay0,
            "surface2" => &mut self.surface2,
            "surface1" => &mut self.surface1,
            "surface0" => &mut self.surface0,
            "base" => &mut self.base,
            "mantle" => &mut self.mantle,
            "crust" => &mut self.crust,
            _ => return None,
        })
    }
}

/// Runs `content` in a restricted engine and returns the `key = "value"`
/// string pairs of the table it returns. Entries that aren't string pairs
/// are skipped with a warning. The engine is dropped before returning, so
/// nothing Lua-owned escapes.
fn eval_theme_entries(
    content: &str,
    warnings: &mut Vec<String>,
) -> Result<Vec<(String, String)>, String> {
    let lua = crate::scripting::restricted_lua().map_err(|e| format!("theme.lua: {e}"))?;
    let value: mlua::Value = lua
        .load(content)
        .set_name("=theme.lua")
        .eval()
        .map_err(|e| crate::scripting::lua_error_message(&e))?;
    let table = match value {
        mlua::Value::Table(table) => table,
        mlua::Value::Nil => {
            return Err("theme.lua: the file must `return { ... }` a table".to_string())
        },
        other => {
            return Err(format!(
                "theme.lua: expected the file to return a table, got a {}",
                other.type_name()
            ))
        },
    };

    let mut entries = Vec::new();
    for pair in table.pairs::<mlua::Value, mlua::Value>() {
        let (key, value) = match pair {
            Ok(pair) => pair,
            Err(err) => {
                warnings.push(format!("theme.lua: {err}"));
                continue;
            },
        };
        let Some(key) = lua_text(&key) else {
            warnings.push(format!("theme.lua: ignored non-text key {key:?}"));
            continue;
        };
        let Some(value) = lua_text(&value) else {
            warnings.push(format!(
                "theme.lua: `{key}` should be a colour string like \"#1e1e2e\""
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

pub fn get_config_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("pinel")
}

pub fn get_theme_path() -> PathBuf {
    get_config_dir().join("theme.lua")
}

pub fn load_theme() -> ThemeColors {
    load_theme_with_warnings().0
}

/// Loads `theme.lua` like [`load_theme`], also returning anything the user
/// should be told about: lines that were ignored, or a file that couldn't be
/// read. A missing file is not a warning; it just means the default palette.
pub fn load_theme_with_warnings() -> (ThemeColors, Vec<String>) {
    let path = get_theme_path();
    match fs::read_to_string(&path) {
        Ok(content) => ThemeColors::parse_lua(&content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            (ThemeColors::default(), Vec::new())
        },
        Err(err) => (
            ThemeColors::default(),
            vec![format!("couldn't read {}: {err}", path.display())],
        ),
    }
}

#[allow(dead_code)]
pub fn save_theme(theme: &ThemeColors) -> Result<(), std::io::Error> {
    let path = get_theme_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::File::create(path)?;
    file.write_all(theme.to_lua().as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_theme_colors_are_valid_hex() {
        let theme = ThemeColors::default();
        assert!(theme.rosewater.starts_with('#'));
        assert_eq!(theme.rosewater.len(), 7);
        assert!(theme.base.starts_with('#'));
    }

    #[test]
    fn to_lua_then_from_lua_roundtrips_all_fields() {
        let theme = ThemeColors::default();
        let lua = theme.to_lua();
        let parsed = ThemeColors::from_lua(&lua).unwrap();

        assert_eq!(parsed.rosewater, theme.rosewater);
        assert_eq!(parsed.blue, theme.blue);
        assert_eq!(parsed.crust, theme.crust);
    }

    #[test]
    fn from_lua_overrides_only_specified_keys() {
        let content = r##"
            return {
                base = "#000000",
            }
        "##;
        let theme = ThemeColors::from_lua(content).unwrap();
        assert_eq!(theme.base, "#000000");
        // untouched fields fall back to defaults
        assert_eq!(theme.rosewater, ThemeColors::default().rosewater);
    }

    #[test]
    fn from_lua_ignores_comments_and_unknown_keys() {
        let content = r##"
        -- a comment
        return {
        totally_unknown_key = "x",
        teal = "#123456",
        }
        "##;
        let theme = ThemeColors::from_lua(content).unwrap();
        assert_eq!(theme.teal, "#123456");
    }

    #[test]
    fn test_parse_lua_reports_unknown_keys() {
        let content = "return {\n    bsae = \"#000000\",\n    teal = \"#123456\",\n}\n";
        let (theme, warnings) = ThemeColors::parse_lua(content);
        assert_eq!(theme.teal, "#123456");
        assert_eq!(
            warnings,
            vec!["theme.lua: unknown colour `bsae`".to_string()]
        );
    }

    #[test]
    fn test_parse_lua_invalid_colour_keeps_default_and_warns() {
        let content = "return {\n    base = \"#fff\",\n}\n";
        let (theme, warnings) = ThemeColors::parse_lua(content);
        assert_eq!(theme.base, ThemeColors::default().base);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].starts_with("theme.lua: `base`:"),
            "{warnings:?}"
        );
    }

    #[test]
    fn test_parse_lua_syntax_error_reports_line() {
        let (theme, warnings) =
            ThemeColors::parse_lua("return {\n  base = \"#000000\"\n  text = }");
        assert_eq!(theme.base, ThemeColors::default().base);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("theme.lua:3:"), "{warnings:?}");
    }

    #[test]
    fn test_parse_lua_one_line_table() {
        let (theme, warnings) =
            ThemeColors::parse_lua(r##"return { base = "#000000", text = "#ffffff" }"##);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.base, "#000000");
        assert_eq!(theme.text, "#ffffff");
    }

    #[test]
    fn test_parse_lua_variables_and_expressions() {
        let content = r##"
            local dark = "#101010"
            local function hex(r, g, b) return string.format("#%02x%02x%02x", r, g, b) end
            return { base = dark, mantle = dark, crust = hex(1, 2, 3) } -- trailing comment
        "##;
        let (theme, warnings) = ThemeColors::parse_lua(content);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.base, "#101010");
        assert_eq!(theme.mantle, "#101010");
        assert_eq!(theme.crust, "#010203");
    }

    #[test]
    fn test_parse_lua_missing_return_warns() {
        let (_, warnings) = ThemeColors::parse_lua("local x = 1");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("must `return"), "{warnings:?}");
    }

    #[test]
    fn test_parse_lua_non_string_value_warns() {
        let (_, warnings) = ThemeColors::parse_lua("return { base = 42 }");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].contains("`base` should be a colour string"),
            "{warnings:?}"
        );
    }

    #[test]
    fn test_parse_lua_cannot_use_os() {
        let (_, warnings) = ThemeColors::parse_lua("os.execute('true') return {}");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn test_parse_lua_valid_file_has_no_warnings() {
        let (_, warnings) = ThemeColors::parse_lua(&ThemeColors::default().to_lua());
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn from_lua_empty_string_returns_default() {
        let theme = ThemeColors::from_lua("").unwrap();
        let defaults = ThemeColors::default();
        assert_eq!(theme.rosewater, defaults.rosewater);
        assert_eq!(theme.base, defaults.base);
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
