use std::{
    fs,
    path::{Path, PathBuf},
};

use super::theme_manager::get_config_dir;

#[derive(Debug, Clone)]
pub struct EditorPreferences {
    pub first_launch: bool,
    /// Additional application zoom, on top of the display scale (0.8–1.5).
    pub ui_scale: f32,
    /// Source text size in logical pixels (12–24).
    pub editor_font_size: f32,
    /// Embedded terminal text size in logical pixels (12–24).
    pub terminal_font_size: f32,
    /// Use Medium rather than Regular for source and terminal text.
    pub medium_code_font: bool,
    /// Remember the explorer and Git panel width independently of chat.
    pub sidebar_width: f32,
    /// Remember the conversation panel width.
    pub chat_width: f32,
    pub tab_size: usize,
    pub use_spaces: bool,
    /// copy the leading whitespaces of the current line onto the new line on enter
    pub auto_indent_enabled: bool,
    /// Render spaces as `·` and tabs as `→` in the editor (off by default).
    pub show_whitespace: bool,
    /// Show the `project › file › symbol` breadcrumb row under the tab bar.
    pub show_breadcrumbs: bool,
    pub vim_mode_enabled: bool,
    pub discord_rpc_enabled: bool,
    pub restore_session_enabled: bool,
    pub autosave_enabled: bool,
    pub autosave_interval_ms: u64,
    pub theme_name: String,
    /// Switch between `light_theme_name` and `dark_theme_name` when the
    /// operating system's appearance changes, instead of using `theme_name`.
    pub follow_system_appearance: bool,
    /// Theme used in light mode when following the system appearance.
    pub light_theme_name: String,
    /// Theme used in dark mode when following the system appearance.
    pub dark_theme_name: String,
    pub window_width: f32,
    pub window_height: f32,
    /// Width of the line-number gutter in logical pixels (default 40).
    pub line_number_width: f32,
    pub tab_drag_floating: bool,
    /// Enable developer mode with debug logging
    #[cfg(feature = "unstable-comet")]
    pub developer_mode: bool,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            first_launch: true,
            ui_scale: 1.0,
            editor_font_size: crate::theme::CODE_FONT_SIZE,
            terminal_font_size: crate::theme::CODE_FONT_SIZE,
            medium_code_font: true,
            sidebar_width: crate::theme::SIDEBAR_DEFAULT_WIDTH,
            chat_width: crate::theme::CHAT_DEFAULT_WIDTH,
            tab_size: 4,
            use_spaces: true,
            auto_indent_enabled: true,
            show_whitespace: false,
            show_breadcrumbs: true,
            vim_mode_enabled: false,
            discord_rpc_enabled: false,
            restore_session_enabled: true,
            autosave_enabled: true,
            autosave_interval_ms: 300,
            theme_name: "Pinel Blueberry Dark".to_string(),
            follow_system_appearance: false,
            light_theme_name: "Pinel Blueberry Light".to_string(),
            dark_theme_name: "Pinel Blueberry Dark".to_string(),
            window_width: 1200.0,
            window_height: 800.0,
            line_number_width: 40.0,
            tab_drag_floating: true,
            #[cfg(feature = "unstable-comet")]
            developer_mode: false,
        }
    }
}

#[allow(dead_code)]
impl EditorPreferences {
    /// Font shared by the editor, previews, and embedded terminal.
    pub fn code_font(&self) -> iced::Font {
        iced::Font {
            weight: if self.medium_code_font {
                iced::font::Weight::Medium
            } else {
                iced::font::Weight::Normal
            },
            ..crate::theme::CODE_FONT
        }
    }

    /// Terminal metrics; changing these preserves the running shell.
    pub fn terminal_font(&self) -> iced_term::settings::FontSettings {
        iced_term::settings::FontSettings {
            size: self.terminal_font_size,
            scale_factor: 1.5,
            font_type: self.code_font(),
        }
    }

    /// The theme to use for system appearance `mode` when following the
    /// system: the light or dark theme, or `theme_name` if the system
    /// doesn't say.
    pub fn theme_for_appearance(&self, mode: iced::theme::Mode) -> &str {
        match mode {
            iced::theme::Mode::Light => &self.light_theme_name,
            iced::theme::Mode::Dark => &self.dark_theme_name,
            iced::theme::Mode::None => &self.theme_name,
        }
    }

    pub fn indent_unit(&self) -> String {
        if self.use_spaces {
            " ".repeat(self.tab_size)
        } else {
            "\t".to_string()
        }
    }
}

pub fn get_preferences_path() -> PathBuf {
    get_config_dir().join("preferences.lua")
}

pub fn load_preferences() -> EditorPreferences {
    let primary = get_preferences_path();
    let legacy = legacy_preferences_path();

    let primary_prefs = read_preferences_from(&primary);
    let legacy_prefs = legacy.as_ref().and_then(read_preferences_from);

    match (primary_prefs, legacy_prefs) {
        (Some(prefs), None) => prefs,
        (None, Some(prefs)) => {
            let _ = save_preferences_to_path(&prefs, &primary);
            prefs
        },
        (Some(primary_prefs), Some(legacy_prefs)) => {
            if legacy_is_newer_than_primary(legacy.as_ref(), &primary) {
                let _ = save_preferences_to_path(&legacy_prefs, &primary);
                legacy_prefs
            } else {
                primary_prefs
            }
        },
        (None, None) => {
            let prefs = EditorPreferences::default();
            let _ = save_preferences_to_path(&prefs, &primary);
            prefs
        },
    }
}

fn legacy_preferences_path() -> Option<PathBuf> {
    Some(get_config_dir().join("preferences.lua"))
}

fn parse_preferences(content: &str) -> EditorPreferences {
    let mut prefs = EditorPreferences::default();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("--") || line == "return {" || line == "}" {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            let value = value.trim().trim_end_matches(',').trim_matches('"').trim_matches('\'');
            match key {
                "ui_scale" => parse_dimension(value, &mut prefs.ui_scale, 0.8, 1.5),
                "editor_font_size" => {
                    parse_dimension(value, &mut prefs.editor_font_size, 12.0, 24.0)
                },
                "terminal_font_size" => {
                    parse_dimension(value, &mut prefs.terminal_font_size, 12.0, 24.0)
                },
                "sidebar_width" => parse_dimension(value, &mut prefs.sidebar_width, 220.0, 500.0),
                "chat_width" => parse_dimension(value, &mut prefs.chat_width, 320.0, 640.0),
                "medium_code_font" => prefs.medium_code_font = value != "false",
                "tab_size" => {
                    if let Ok(size) = value.parse::<usize>() {
                        prefs.tab_size = size.clamp(1, 16);
                    }
                },
                "use_spaces" => {
                    prefs.use_spaces = value == "true";
                },
                "auto_indent_enabled" => {
                    prefs.auto_indent_enabled = value == "true";
                },
                "show_whitespace" => {
                    prefs.show_whitespace = value == "true";
                },
                "show_breadcrumbs" => {
                    prefs.show_breadcrumbs = value == "true";
                },
                "vim_mode_enabled" => {
                    prefs.vim_mode_enabled = value == "true";
                },
                "discord_rpc_enabled" => {
                    prefs.discord_rpc_enabled = value == "true";
                },
                "restore_session_enabled" => {
                    prefs.restore_session_enabled = value == "true";
                },
                "autosave_enabled" => {
                    prefs.autosave_enabled = value == "true";
                },
                "autosave_interval_ms" => {
                    if let Ok(interval) = value.parse::<u64>() {
                        prefs.autosave_interval_ms = interval.clamp(30, 1000);
                    }
                },
                "theme_name" => {
                    prefs.theme_name = value.to_string();
                },
                "follow_system_appearance" => {
                    prefs.follow_system_appearance = value == "true";
                },
                "light_theme_name" if !value.is_empty() => {
                    prefs.light_theme_name = value.to_string();
                },
                "dark_theme_name" if !value.is_empty() => {
                    prefs.dark_theme_name = value.to_string();
                },
                "window_width" => {
                    if let Ok(width) = value.parse::<f32>() {
                        prefs.window_width = width.clamp(640.0, 10000.0);
                    }
                },
                "window_height" => {
                    if let Ok(height) = value.parse::<f32>() {
                        prefs.window_height = height.clamp(480.0, 10000.0);
                    }
                },
                "line_number_width" => {
                    if let Ok(w) = value.parse::<f32>() {
                        prefs.line_number_width = w.clamp(20.0, 120.0);
                    }
                },
                "first_launch" => {
                    prefs.first_launch = value == "true";
                },
                "tab_drag_floating" => {
                    prefs.tab_drag_floating = value == "true";
                },
                #[cfg(feature = "unstable-comet")]
                "developer_mode" => {
                    prefs.developer_mode = value == "true";
                },
                _ => {},
            }
        }
    }
    prefs
}

// Reject non-finite Lua values before they can reach layout or font measurement.
fn parse_dimension(value: &str, target: &mut f32, min: f32, max: f32) {
    if let Ok(value) = value.parse::<f32>() {
        if value.is_finite() {
            *target = value.clamp(min, max);
        }
    }
}

pub fn save_preferences(prefs: &EditorPreferences) -> Result<(), std::io::Error> {
    let path = get_preferences_path();
    save_preferences_to_path(prefs, &path)
}

fn read_preferences_from(path: &PathBuf) -> Option<EditorPreferences> {
    let content = fs::read_to_string(path).ok()?;
    Some(parse_preferences(&content))
}

fn legacy_is_newer_than_primary(legacy: Option<&PathBuf>, primary: &PathBuf) -> bool {
    let Some(legacy) = legacy else {
        return false;
    };
    let legacy_meta = fs::metadata(legacy).ok();
    let primary_meta = fs::metadata(primary).ok();
    let legacy_mtime = legacy_meta.and_then(|m| m.modified().ok());
    let primary_mtime = primary_meta.and_then(|m| m.modified().ok());
    match (legacy_mtime, primary_mtime) {
        (Some(legacy_mtime), Some(primary_mtime)) => legacy_mtime > primary_mtime,
        (Some(_), None) => true,
        _ => false,
    }
}

fn save_preferences_to_path(prefs: &EditorPreferences, path: &Path) -> Result<(), std::io::Error> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(feature = "unstable-comet")]
    let developer_mode_config = format!(
        "    -- Enable developer mode with debug logging (WARNING: Logs may contain sensitive data)\n    developer_mode = {},\n",
        prefs.developer_mode
    );
    #[cfg(not(feature = "unstable-comet"))]
    let developer_mode_config = String::new();

    let content = format!(
        r#"-- Pinel Editor Preferences
-- Edit these values to customize your editor

return {{
    first_launch = {},
    -- Additional UI zoom (0.8–1.5); font sizes are logical pixels (12–24)
    ui_scale = {},
    editor_font_size = {},
    terminal_font_size = {},
    medium_code_font = {},
    sidebar_width = {},
    chat_width = {},
    tab_size = {},
    use_spaces = {},
    auto_indent_enabled = {},
    -- Render spaces as · and tabs as → in the editor
    show_whitespace = {},
    -- Show the project › file › symbol row under the tab bar
    show_breadcrumbs = {},
    vim_mode_enabled = {},
    discord_rpc_enabled = {},
    restore_session_enabled = {},
    autosave_enabled = {},
    -- Autosave interval in milliseconds (30–1000)
    autosave_interval_ms = {},
    theme_name = "{}",
    -- Switch between the light and dark theme with the system appearance
    follow_system_appearance = {},
    light_theme_name = "{}",
    dark_theme_name = "{}",
    window_width = {},
    window_height = {},
    -- Width of the line-number gutter in logical pixels (20–120)
    line_number_width = {},
    -- Tab drag style: true = floating ghost (default), false = static shift
    tab_drag_floating = {},
{}}}
"#,
        prefs.first_launch,
        prefs.ui_scale,
        prefs.editor_font_size,
        prefs.terminal_font_size,
        prefs.medium_code_font,
        prefs.sidebar_width,
        prefs.chat_width,
        prefs.tab_size,
        prefs.use_spaces,
        prefs.auto_indent_enabled,
        prefs.show_whitespace,
        prefs.show_breadcrumbs,
        prefs.vim_mode_enabled,
        prefs.discord_rpc_enabled,
        prefs.restore_session_enabled,
        prefs.autosave_enabled,
        prefs.autosave_interval_ms,
        prefs.theme_name,
        prefs.follow_system_appearance,
        prefs.light_theme_name,
        prefs.dark_theme_name,
        prefs.window_width,
        prefs.window_height,
        prefs.line_number_width,
        prefs.tab_drag_floating,
        developer_mode_config,
    );
    crate::fs_util::write_atomic(path, content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    #[test]
    fn test_parse_preferences_typography_legacy_and_invalid_values() {
        let defaults = EditorPreferences::default();
        for content in ["tab_size = 2", "ui_scale = NaN\neditor_font_size = inf\nterminal_font_size = -inf\nsidebar_width = nope\nchat_width = NaN"] {
            let prefs = parse_preferences(content);
            assert_eq!(prefs.ui_scale, defaults.ui_scale);
            assert_eq!(prefs.editor_font_size, defaults.editor_font_size);
            assert_eq!(prefs.terminal_font_size, defaults.terminal_font_size);
            assert_eq!(prefs.sidebar_width, defaults.sidebar_width);
            assert_eq!(prefs.chat_width, defaults.chat_width);
            assert!(prefs.medium_code_font);
        }
    }

    #[test]
    fn test_parse_preferences_typography_bounds() {
        let prefs = parse_preferences("ui_scale = 99\neditor_font_size = 0\nterminal_font_size = 100\nsidebar_width = 1\nchat_width = 900");
        assert_eq!(prefs.ui_scale, 1.5);
        assert_eq!(prefs.editor_font_size, 12.0);
        assert_eq!(prefs.terminal_font_size, 24.0);
        assert_eq!(prefs.sidebar_width, 220.0);
        assert_eq!(prefs.chat_width, 640.0);
    }

    #[test]
    fn test_save_preferences_typography_roundtrip() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");
        let prefs = EditorPreferences {
            ui_scale: 1.2,
            editor_font_size: 18.0,
            terminal_font_size: 17.0,
            medium_code_font: false,
            sidebar_width: 310.0,
            chat_width: 440.0,
            ..EditorPreferences::default()
        };
        save_preferences_to_path(&prefs, &path)?;
        let loaded = read_preferences_from(&path).ok_or("preferences did not load")?;
        assert_eq!(loaded.ui_scale, prefs.ui_scale);
        assert_eq!(loaded.editor_font_size, prefs.editor_font_size);
        assert_eq!(loaded.terminal_font_size, prefs.terminal_font_size);
        assert_eq!(loaded.sidebar_width, prefs.sidebar_width);
        assert_eq!(loaded.chat_width, prefs.chat_width);
        assert_eq!(loaded.code_font().weight, iced::font::Weight::Normal);
        assert_eq!(loaded.terminal_font().size, 17.0);
        assert_eq!(loaded.terminal_font().font_type, loaded.code_font());
        Ok(())
    }

    #[test]
    fn parse_preferences_empty_returns_defaults() {
        let prefs = parse_preferences("");
        let defaults = EditorPreferences::default();
        assert_eq!(prefs.tab_size, defaults.tab_size);
        assert_eq!(prefs.use_spaces, defaults.use_spaces);
        assert_eq!(prefs.theme_name, defaults.theme_name);
    }

    #[test]
    fn parse_preferences_reads_known_keys() {
        let content = r#"
            return {
                tab_size = 2,
                use_spaces = false,
                auto_indent_enabled = false,
                vim_mode_enabled = true,
                theme_name = "Solarized",
                window_width = 1000.0,
                window_height = 700.0,
            }
        "#;
        let prefs = parse_preferences(content);
        assert_eq!(prefs.tab_size, 2);
        assert!(!prefs.use_spaces);
        assert!(!prefs.auto_indent_enabled);
        assert!(prefs.vim_mode_enabled);
        assert_eq!(prefs.theme_name, "Solarized");
        assert_eq!(prefs.window_width, 1000.0);
        assert_eq!(prefs.window_height, 700.0);
    }

    #[test]
    fn parse_preferences_clamps_out_of_range_values() {
        let content = r#"
            tab_size = 99,
            autosave_interval_ms = 5,
            window_width = 1.0,
            window_height = 1.0,
            line_number_width = 500.0,
        "#;
        let prefs = parse_preferences(content);
        assert_eq!(prefs.tab_size, 16); // clamped to max
        assert_eq!(prefs.autosave_interval_ms, 30); // clamped to min
        assert_eq!(prefs.window_width, 640.0); // clamped to min
        assert_eq!(prefs.window_height, 480.0); // clamped to min
        assert_eq!(prefs.line_number_width, 120.0); // clamped to max
    }

    #[test]
    fn parse_preferences_ignores_comments_and_unknown_keys() {
        let content = r#"
            -- this is a comment
            return {
            unknown_key = "whatever",
            tab_size = 8,
            }
        "#;
        let prefs = parse_preferences(content);
        assert_eq!(prefs.tab_size, 8);
    }

    #[test]
    fn indent_unit_returns_spaces_when_uses_spaces_true() {
        let prefs = EditorPreferences {
            use_spaces: true,
            tab_size: 3,
            ..EditorPreferences::default()
        };
        assert_eq!(prefs.indent_unit(), "   ");
    }

    #[test]
    fn indent_unit_returns_tab_when_use_spaces_false() {
        let prefs = EditorPreferences {
            use_spaces: false,
            ..EditorPreferences::default()
        };
        assert_eq!(prefs.indent_unit(), "\t");
    }

    #[test]
    fn legacy_is_newer_than_primary_true_when_legacy_has_later_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.lua");
        let primary = dir.path().join("primary.lua");
        fs::write(&primary, "").unwrap();
        fs::write(&legacy, "").unwrap();

        // force legacys mtime to be strictly after primarys
        let future = SystemTime::now() + Duration::from_secs(10);
        let file = fs::OpenOptions::new().write(true).open(&legacy).unwrap();
        file.set_modified(future).unwrap();

        assert!(legacy_is_newer_than_primary(Some(&legacy), &primary));
    }

    #[test]
    fn legacy_is_newer_than_primary_false_when_legacy_missing() {
        let dir = tempfile::tempdir().unwrap();
        let primary = dir.path().join("primary.lua");
        fs::write(&primary, "").unwrap();
        assert!(!legacy_is_newer_than_primary(None, &primary));
    }

    #[test]
    fn legacy_is_newer_than_primary_true_when_primary_missing() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.lua");
        let primary = dir.path().join("does_not_exist.lua");
        fs::write(&legacy, "").unwrap();
        assert!(legacy_is_newer_than_primary(Some(&legacy), &primary));
    }

    #[test]
    fn save_then_read_preferences_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.lua");

        let prefs = EditorPreferences {
            tab_size: 2,
            use_spaces: false,
            theme_name: "Custom Theme".to_string(),
            ..EditorPreferences::default()
        };

        save_preferences_to_path(&prefs, &path).unwrap();
        let loaded = read_preferences_from(&path).expect("file should parse");

        assert_eq!(loaded.tab_size, prefs.tab_size);
        assert_eq!(loaded.use_spaces, prefs.use_spaces);
        assert_eq!(loaded.theme_name, prefs.theme_name);
    }

    #[test]
    fn test_save_preferences_to_path_roundtrips_show_whitespace(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");

        assert!(!EditorPreferences::default().show_whitespace);

        let prefs = EditorPreferences {
            show_whitespace: true,
            ..EditorPreferences::default()
        };
        save_preferences_to_path(&prefs, &path)?;
        let loaded = read_preferences_from(&path).ok_or("file should parse")?;

        assert!(loaded.show_whitespace);
        Ok(())
    }

    #[test]
    fn test_save_preferences_to_path_roundtrips_show_breadcrumbs(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");

        assert!(EditorPreferences::default().show_breadcrumbs);

        let prefs = EditorPreferences {
            show_breadcrumbs: false,
            ..EditorPreferences::default()
        };
        save_preferences_to_path(&prefs, &path)?;
        let loaded = read_preferences_from(&path).ok_or("file should parse")?;

        assert!(!loaded.show_breadcrumbs);
        Ok(())
    }

    #[test]
    fn read_preferences_from_missing_file_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nope.lua");
        assert!(read_preferences_from(&path).is_none());
    }

    #[test]
    fn test_save_preferences_to_path_leaves_no_temp_files() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");

        save_preferences_to_path(&EditorPreferences::default(), &path)?;
        save_preferences_to_path(&EditorPreferences::default(), &path)?;

        let mut names = Vec::new();
        for entry in fs::read_dir(dir.path())? {
            names.push(entry?.file_name());
        }
        assert_eq!(names, vec![std::ffi::OsString::from("preferences.lua")]);
        Ok(())
    }

    #[test]
    fn test_save_preferences_to_path_replaces_existing_content(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");
        let garbage = "GARBAGE ".repeat(10_000);
        fs::write(&path, &garbage)?;

        let prefs = EditorPreferences::default();
        save_preferences_to_path(&prefs, &path)?;

        let content = fs::read_to_string(&path)?;
        assert!(!content.contains("GARBAGE"));
        assert!(content.len() < garbage.len());
        let loaded = read_preferences_from(&path).ok_or("file should parse")?;
        assert_eq!(loaded.window_width, prefs.window_width);
        assert_eq!(loaded.window_height, prefs.window_height);
        assert_eq!(loaded.theme_name, prefs.theme_name);
        Ok(())
    }

    #[test]
    fn test_save_preferences_to_path_creates_parent_dir() -> Result<(), Box<dyn std::error::Error>>
    {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("nested").join("config").join("preferences.lua");

        save_preferences_to_path(&EditorPreferences::default(), &path)?;

        assert!(path.is_file());
        read_preferences_from(&path).ok_or("file should parse")?;
        Ok(())
    }

    #[test]
    fn test_theme_for_appearance_picks_light_or_dark() {
        let prefs = EditorPreferences {
            theme_name: "Nord".to_string(),
            light_theme_name: "Day".to_string(),
            dark_theme_name: "Night".to_string(),
            ..EditorPreferences::default()
        };
        assert_eq!(prefs.theme_for_appearance(iced::theme::Mode::Light), "Day");
        assert_eq!(prefs.theme_for_appearance(iced::theme::Mode::Dark), "Night");
        assert_eq!(prefs.theme_for_appearance(iced::theme::Mode::None), "Nord");
    }

    #[test]
    fn test_save_preferences_to_path_roundtrips_appearance_themes(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("preferences.lua");
        let prefs = EditorPreferences {
            follow_system_appearance: true,
            light_theme_name: "GitHub Dark".to_string(),
            dark_theme_name: "Deep Ocean".to_string(),
            ..EditorPreferences::default()
        };
        save_preferences_to_path(&prefs, &path)?;
        let loaded = parse_preferences(&std::fs::read_to_string(&path)?);
        assert!(loaded.follow_system_appearance);
        assert_eq!(loaded.light_theme_name, "GitHub Dark");
        assert_eq!(loaded.dark_theme_name, "Deep Ocean");
        Ok(())
    }

    #[test]
    fn test_parse_preferences_appearance_defaults() {
        let loaded = parse_preferences("return {\n}\n");
        assert!(!loaded.follow_system_appearance);
        assert_eq!(loaded.light_theme_name, "Pinel Blueberry Light");
        assert_eq!(loaded.dark_theme_name, "Pinel Blueberry Dark");
    }
}
