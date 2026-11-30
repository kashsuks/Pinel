//! Theme files: the built-in themes, user themes in
//! `~/.config/pinel/themes/`, `~/.config/pinel/theme.lua`, and the config
//! directory.

use std::{fs, path::PathBuf};

use crate::theme::{theme_from_entries, ThemeColors};

/// Name the custom theme from `theme.lua` is shown under.
pub const CUSTOM_THEME_NAME: &str = "Custom (theme.lua)";

/// The built-in theme files, embedded in the binary. Names match
/// [`crate::theme::BUILTIN_THEMES`].
const BUILTIN_THEME_FILES: &[(&str, &str, &str)] = &[
    (
        "Pinel Blueberry Dark",
        "pinel-blueberry-dark.lua",
        include_str!("../themes/pinel-blueberry-dark.lua"),
    ),
    (
        "Pinel Blueberry Light",
        "pinel-blueberry-light.lua",
        include_str!("../themes/pinel-blueberry-light.lua"),
    ),
    (
        "Catppuccin Mocha",
        "catppuccin-mocha.lua",
        include_str!("../themes/catppuccin-mocha.lua"),
    ),
    (
        "Gruvbox Dark",
        "gruvbox-dark.lua",
        include_str!("../themes/gruvbox-dark.lua"),
    ),
    (
        "GitHub Dark",
        "github-dark.lua",
        include_str!("../themes/github-dark.lua"),
    ),
    ("Nord", "nord.lua", include_str!("../themes/nord.lua")),
    (
        "TokyoNight",
        "tokyonight.lua",
        include_str!("../themes/tokyonight.lua"),
    ),
    (
        "Ayu Dark",
        "ayu-dark.lua",
        include_str!("../themes/ayu-dark.lua"),
    ),
];

/// How many `extends` steps a theme may chain through.
const MAX_EXTENDS_DEPTH: usize = 8;

/// A theme file that has been run, before `extends` is resolved.
#[derive(Debug, Clone)]
pub struct ThemeSource {
    /// Name shown in the theme picker: the file's `name`, or its file name.
    pub name: String,
    /// File name, used in messages.
    pub file_name: String,
    /// Theme this one builds on, from the file's `extends`.
    pub extends: Option<String>,
    /// Colour entries, sorted by key.
    pub entries: Vec<(String, String)>,
    /// `false` if the file failed to run (syntax or runtime error), so it
    /// contributed no colours.
    pub ran: bool,
}

/// A theme ready to apply.
#[derive(Clone)]
pub struct LoadedTheme {
    /// The theme's colours.
    pub colors: ThemeColors,
    /// Everything the user should be told about.
    pub warnings: Vec<String>,
    /// `true` if the theme file, or one it extends, failed to run. The
    /// colours are then mostly defaults, so a live reload should keep the
    /// previous theme instead.
    pub broken: bool,
}

/// Runs a theme file and splits out its `name` and `extends` keys.
///
/// The file runs in a restricted Lua engine (no files, no programs) and must
/// return a table of colours: palette slots (`bg2 = "#1e1e2e"`), token
/// overrides (`["syntax.keyword"] = "#cba6f7"`) or older Catppuccin-style
/// keys (`base`, `mauve`, …), plus optional `name` and `extends`.
pub fn read_theme_source(
    file_name: &str,
    default_name: &str,
    content: &str,
) -> (ThemeSource, Vec<String>) {
    let mut warnings = Vec::new();
    let mut ran = true;
    let mut entries = match eval_theme_entries(file_name, content, &mut warnings) {
        Ok(entries) => entries,
        Err(err) => {
            warnings.push(err);
            ran = false;
            Vec::new()
        },
    };
    // Lua tables have no order; sort so results and warnings are stable.
    entries.sort();

    let mut name = None;
    let mut extends = None;
    entries.retain(|(key, value)| match key.as_str() {
        "name" => {
            name = Some(value.trim().to_string());
            false
        },
        "extends" => {
            extends = Some(value.trim().to_string());
            false
        },
        _ => true,
    });

    let source = ThemeSource {
        name: name.filter(|n| !n.is_empty()).unwrap_or_else(|| default_name.to_string()),
        file_name: file_name.to_string(),
        extends: extends.filter(|e| !e.is_empty()),
        entries,
        ran,
    };
    (source, warnings)
}

/// Whether a path names a supported theme file.
fn is_theme_path(path: &std::path::Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext == "lua" || ext.eq_ignore_ascii_case("tmTheme"))
}

/// Every theme Pinel knows about, by name.
#[derive(Debug, Clone, Default)]
pub struct ThemeLibrary {
    sources: Vec<ThemeSource>,
    /// Problems found while reading the theme files.
    pub warnings: Vec<String>,
}

impl ThemeLibrary {
    /// Only the built-in themes. They're read once and cached.
    pub fn builtin() -> Self {
        BUILTIN_LIBRARY.clone()
    }

    fn read_builtin() -> Self {
        let mut library = Self::default();
        for (name, file_name, content) in BUILTIN_THEME_FILES {
            let (source, warnings) = read_theme_source(file_name, name, content);
            library.warnings.extend(warnings);
            library.add(source);
        }
        library
    }

    /// The built-in themes plus every `*.lua` or `*.tmTheme` file in `themes_dir`.
    ///
    /// A user theme with the same name as one already loaded is skipped with
    /// a warning, so names (and `extends`) stay unambiguous.
    pub fn with_user_themes(themes_dir: &std::path::Path) -> Self {
        let mut library = Self::builtin();
        let Ok(dir) = fs::read_dir(themes_dir) else {
            return library;
        };
        let mut paths: Vec<PathBuf> = dir
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| is_theme_path(path))
            .collect();
        paths.sort();

        for path in paths {
            let file_name =
                path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let stem =
                path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let content = match fs::read_to_string(&path) {
                Ok(content) => content,
                Err(err) => {
                    library.warnings.push(format!("couldn't read {}: {err}", path.display()));
                    continue;
                },
            };
            let (source, warnings) =
                if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("tmTheme")) {
                    super::theme_import::read_textmate_source(&file_name, &stem, &content)
                } else {
                    read_theme_source(&file_name, &stem, &content)
                };
            library.warnings.extend(warnings);
            if library.get(&source.name).is_some() || source.name == CUSTOM_THEME_NAME {
                library.warnings.push(format!(
                    "{file_name}: a theme named \"{}\" already exists, so this one was skipped. Give it a different `name`.",
                    source.name
                ));
                continue;
            }
            library.add(source);
        }
        library
    }

    /// The built-in themes plus the user's, from `~/.config/pinel/themes`.
    pub fn load() -> Self {
        Self::with_user_themes(&get_themes_dir())
    }

    /// Adds a theme. Used by tests and by [`ThemeLibrary::with_user_themes`].
    pub fn add(&mut self, source: ThemeSource) {
        self.sources.push(source);
    }

    /// Theme names in picker order: built-in first, then the user's.
    pub fn names(&self) -> Vec<String> {
        self.sources.iter().map(|s| s.name.clone()).collect()
    }

    /// The theme called `name`.
    pub fn get(&self, name: &str) -> Option<&ThemeSource> {
        self.sources.iter().find(|s| s.name == name)
    }

    /// Builds `source`, applying the themes it `extends` first. Returns the
    /// theme plus a message for everything that was ignored.
    pub fn build(&self, source: &ThemeSource) -> (ThemeColors, Vec<String>) {
        let loaded = self.build_loaded(source);
        (loaded.colors, loaded.warnings)
    }

    /// Like [`build`](Self::build), also reporting whether any file in the
    /// `extends` chain failed to run.
    pub fn build_loaded(&self, source: &ThemeSource) -> LoadedTheme {
        let mut warnings = Vec::new();
        let mut chain = vec![source];
        let mut current = source;
        while let Some(parent_name) = &current.extends {
            if chain.len() > MAX_EXTENDS_DEPTH {
                warnings.push(format!(
                    "{}: `extends` goes more than {MAX_EXTENDS_DEPTH} themes deep; stopped there",
                    source.file_name
                ));
                break;
            }
            if chain.iter().any(|s| &s.name == parent_name) {
                warnings.push(format!(
                    "{}: `extends = \"{parent_name}\"` loops back on itself; ignored",
                    current.file_name
                ));
                break;
            }
            match self.get(parent_name) {
                Some(parent) => {
                    chain.push(parent);
                    current = parent;
                },
                None => {
                    warnings.push(format!(
                        "{}: `extends = \"{parent_name}\"`: no theme has that name",
                        current.file_name
                    ));
                    break;
                },
            }
        }

        // Furthest ancestor first, so each theme overrides what it extends.
        let entries: Vec<(String, String)> =
            chain.iter().rev().flat_map(|s| s.entries.iter().cloned()).collect();
        let (colors, problems) = theme_from_entries(&source.name, &entries);
        warnings.extend(problems.into_iter().map(|p| format!("{}: {p}", source.file_name)));
        LoadedTheme {
            colors,
            warnings,
            broken: chain.iter().any(|s| !s.ran),
        }
    }

    /// Builds the theme called `name`, or `None` if there isn't one.
    pub fn build_named(&self, name: &str) -> Option<(ThemeColors, Vec<String>)> {
        self.get(name).map(|source| self.build(source))
    }
}

/// Built-in theme files, read once.
static BUILTIN_LIBRARY: once_cell::sync::Lazy<ThemeLibrary> =
    once_cell::sync::Lazy::new(ThemeLibrary::read_builtin);

/// Built-in themes, built once.
static BUILTIN_COLORS: once_cell::sync::Lazy<Vec<(String, ThemeColors)>> =
    once_cell::sync::Lazy::new(|| {
        let library = ThemeLibrary::builtin();
        library
            .names()
            .into_iter()
            .filter_map(|name| library.build_named(&name).map(|(theme, _)| (name, theme)))
            .collect()
    });

/// The built-in theme called `name`.
pub fn builtin_theme_colors(name: &str) -> Option<ThemeColors> {
    BUILTIN_COLORS.iter().find(|(n, _)| n == name).map(|(_, theme)| theme.clone())
}

/// Builds a theme from the source of `theme.lua`-style content named
/// `file_name`, resolving `extends` against the built-in themes.
#[cfg(test)]
pub fn parse_theme(file_name: &str, content: &str) -> (ThemeColors, Vec<String>) {
    parse_theme_with(&ThemeLibrary::builtin(), file_name, content)
}

/// Like [`parse_theme`], resolving `extends` against `library`.
#[cfg(test)]
pub fn parse_theme_with(
    library: &ThemeLibrary,
    file_name: &str,
    content: &str,
) -> (ThemeColors, Vec<String>) {
    let loaded = parse_theme_loaded(library, file_name, content);
    (loaded.colors, loaded.warnings)
}

/// Like [`parse_theme_with`], also reporting whether the file failed to run.
fn parse_theme_loaded(library: &ThemeLibrary, file_name: &str, content: &str) -> LoadedTheme {
    let (mut source, warnings) = read_theme_source(file_name, CUSTOM_THEME_NAME, content);
    // theme.lua is always shown as the custom theme, whatever its `name`.
    source.name = CUSTOM_THEME_NAME.to_string();
    let mut loaded = library.build_loaded(&source);
    loaded.warnings.splice(0..0, warnings);
    loaded
}

/// Builds the theme saved as `name` in preferences: a built-in theme, a
/// user theme, or [`CUSTOM_THEME_NAME`] for `theme.lua`. `None` if no theme
/// has that name.
pub fn load_named_theme(name: &str) -> Option<(ThemeColors, Vec<String>)> {
    load_named_theme_checked(name).map(|loaded| (loaded.colors, loaded.warnings))
}

/// Like [`load_named_theme`], also reporting whether a theme file failed to
/// run (see [`LoadedTheme::broken`]).
pub fn load_named_theme_checked(name: &str) -> Option<LoadedTheme> {
    let library = ThemeLibrary::load();
    let mut result = if name == CUSTOM_THEME_NAME {
        Some(load_custom_theme(&library))
    } else {
        library.get(name).map(|source| library.build_loaded(source))
    }?;
    // Problems in other theme files only matter when they're in use.
    let relevant: Vec<String> = library
        .warnings
        .iter()
        .filter(|w| library.get(name).is_some_and(|s| w.starts_with(&format!("{}:", s.file_name))))
        .cloned()
        .collect();
    result.warnings.splice(0..0, relevant);
    Some(result)
}

/// Size and modification time of every file a theme can come from:
/// `theme.lua` and `themes/*.lua` and `themes/*.tmTheme`. Comparing two of these tells whether a
/// theme file was added, removed or saved.
pub type ThemeFilesFingerprint = Vec<(PathBuf, Option<std::time::SystemTime>, u64)>;

/// The current [`ThemeFilesFingerprint`].
pub fn theme_files_fingerprint() -> ThemeFilesFingerprint {
    fingerprint_of(&get_theme_path(), &get_themes_dir())
}

fn fingerprint_of(
    theme_lua: &std::path::Path,
    themes_dir: &std::path::Path,
) -> ThemeFilesFingerprint {
    let mut paths = vec![theme_lua.to_path_buf()];
    if let Ok(dir) = fs::read_dir(themes_dir) {
        let mut user: Vec<PathBuf> = dir
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| is_theme_path(path))
            .collect();
        user.sort();
        paths.extend(user);
    }
    paths
        .into_iter()
        .map(|path| {
            let meta = fs::metadata(&path).ok();
            let modified = meta.as_ref().and_then(|m| m.modified().ok());
            let len = meta.map(|m| m.len()).unwrap_or(0);
            (path, modified, len)
        })
        .collect()
}

/// Every theme name for the picker (built-in, then user themes, then
/// [`CUSTOM_THEME_NAME`]), plus problems found reading the theme files.
pub fn available_theme_names() -> (Vec<String>, Vec<String>) {
    let library = ThemeLibrary::load();
    let mut names = library.names();
    names.push(CUSTOM_THEME_NAME.to_string());
    (names, library.warnings)
}

/// Directory user themes are loaded from, `~/.config/pinel/themes`.
pub fn get_themes_dir() -> PathBuf {
    get_config_dir().join("themes")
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
    let loaded = load_custom_theme(&ThemeLibrary::load());
    (loaded.colors, loaded.warnings)
}

/// Loads `theme.lua`, resolving `extends` against `library`.
fn load_custom_theme(library: &ThemeLibrary) -> LoadedTheme {
    let path = get_theme_path();
    match fs::read_to_string(&path) {
        Ok(content) => parse_theme_loaded(library, "theme.lua", &content),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            parse_theme_loaded(library, "theme.lua", "return {}")
        },
        Err(err) => {
            let mut loaded = parse_theme_loaded(library, "theme.lua", "return {}");
            loaded.warnings = vec![format!("couldn't read {}: {err}", path.display())];
            loaded.broken = true;
            loaded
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

    fn source(name: &str, content: &str) -> ThemeSource {
        read_theme_source(&format!("{name}.lua"), name, content).0
    }

    #[test]
    fn test_builtin_theme_files_load_without_warnings() {
        let library = ThemeLibrary::read_builtin();
        assert!(library.warnings.is_empty(), "{:?}", library.warnings);
        for name in library.names() {
            let (_, warnings) = library.build_named(&name).unwrap_or_default();
            assert!(warnings.is_empty(), "{name}: {warnings:?}");
        }
    }

    #[test]
    fn test_builtin_theme_files_match_builtin_names() {
        let names = ThemeLibrary::builtin().names();
        let expected: Vec<String> =
            crate::theme::BUILTIN_THEMES.iter().map(|n| n.to_string()).collect();
        assert_eq!(names, expected);
    }

    #[test]
    fn test_builtin_theme_colors_names_the_syntax_theme() {
        let theme = builtin_theme_colors("Nord");
        assert_eq!(
            theme.and_then(|t| t.syntax_theme.name),
            Some("Nord".to_string())
        );
        assert!(builtin_theme_colors("No Such Theme").is_none());
    }

    #[test]
    fn test_read_theme_source_name_defaults_to_file_stem() {
        let src = source("ocean", r##"return { bg2 = "#000000" }"##);
        assert_eq!(src.name, "ocean");
        let named = source(
            "ocean",
            r##"return { name = "Deep Ocean", bg2 = "#000000" }"##,
        );
        assert_eq!(named.name, "Deep Ocean");
        assert_eq!(
            named.entries,
            vec![("bg2".to_string(), "#000000".to_string())]
        );
    }

    #[test]
    fn test_library_build_extends_builtin_and_overrides() -> Result<(), String> {
        let mut library = ThemeLibrary::builtin();
        let child = source(
            "my-nord",
            r##"return { extends = "Nord", ["syntax.keyword"] = "#ff0000" }"##,
        );
        library.add(child.clone());

        let (theme, warnings) = library.build(&child);
        assert!(warnings.is_empty(), "{warnings:?}");
        let nord = builtin_theme_colors("Nord").ok_or("no nord")?;
        assert_eq!(theme.syntax.keyword, parse_hex_color("#ff0000")?);
        assert_eq!(theme.bg_editor, nord.bg_editor);
        assert_eq!(theme.syntax.string, nord.syntax.string);
        assert_eq!(theme.syntax_theme.name.as_deref(), Some("my-nord"));
        Ok(())
    }

    #[test]
    fn test_library_build_chained_extends() -> Result<(), String> {
        let mut library = ThemeLibrary::default();
        library.add(source(
            "a",
            r##"return { bg2 = "#111111", bg1 = "#111111" }"##,
        ));
        library.add(source(
            "b",
            r##"return { extends = "a", bg2 = "#222222" }"##,
        ));
        library.add(source("c", r##"return { extends = "b" }"##));
        let (theme, warnings) = library.build_named("c").ok_or("no c")?;
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(theme.bg_editor, parse_hex_color("#222222")?);
        assert_eq!(theme.bg_primary, parse_hex_color("#111111")?);
        Ok(())
    }

    #[test]
    fn test_library_build_extends_loop_warns() -> Result<(), String> {
        let mut library = ThemeLibrary::default();
        library.add(source("a", r##"return { extends = "b" }"##));
        library.add(source("b", r##"return { extends = "a" }"##));
        let (_, warnings) = library.build_named("a").ok_or("no a")?;
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("loops back"), "{warnings:?}");
        Ok(())
    }

    #[test]
    fn test_library_build_unknown_extends_warns() -> Result<(), String> {
        let mut library = ThemeLibrary::default();
        library.add(source("a", r##"return { extends = "Nrod" }"##));
        let (_, warnings) = library.build_named("a").ok_or("no a")?;
        assert_eq!(
            warnings,
            vec!["a.lua: `extends = \"Nrod\"`: no theme has that name".to_string()]
        );
        Ok(())
    }

    #[test]
    fn test_library_with_user_themes_reads_lua_files() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("ocean.lua"),
            r##"return { extends = "Nord", bg2 = "#001122" }"##,
        )?;
        fs::write(dir.path().join("notes.txt"), "not a theme")?;
        let library = ThemeLibrary::with_user_themes(dir.path());
        assert!(library.warnings.is_empty(), "{:?}", library.warnings);
        assert_eq!(library.names().last().map(String::as_str), Some("ocean"));
        let (theme, _) = library.build_named("ocean").ok_or("no ocean")?;
        assert_eq!(
            theme.syntax.keyword,
            builtin_theme_colors("Nord").ok_or("nord")?.syntax.keyword
        );
        Ok(())
    }

    #[test]
    fn test_library_with_user_themes_skips_duplicate_names(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        fs::write(
            dir.path().join("nord.lua"),
            r##"return { name = "Nord", bg2 = "#000000" }"##,
        )?;
        let library = ThemeLibrary::with_user_themes(dir.path());
        assert_eq!(library.names().iter().filter(|n| *n == "Nord").count(), 1);
        assert_eq!(library.warnings.len(), 1);
        assert!(
            library.warnings[0].contains("already exists"),
            "{:?}",
            library.warnings
        );
        Ok(())
    }

    #[test]
    fn test_library_with_user_themes_missing_dir_is_builtin_only() {
        let library = ThemeLibrary::with_user_themes(std::path::Path::new("/no/such/pinel/themes"));
        assert_eq!(library.names(), ThemeLibrary::builtin().names());
        assert!(library.warnings.is_empty());
    }

    #[test]
    fn test_parse_theme_can_extend_builtin() -> Result<(), String> {
        let (theme, warnings) = parse(r##"return { extends = "Gruvbox Dark" }"##);
        assert!(warnings.is_empty(), "{warnings:?}");
        let gruvbox = builtin_theme_colors("Gruvbox Dark").ok_or("gruvbox")?;
        assert_eq!(theme.bg_editor, gruvbox.bg_editor);
        assert_eq!(theme.syntax_theme.name.as_deref(), Some(CUSTOM_THEME_NAME));
        Ok(())
    }

    #[test]
    fn test_build_loaded_flags_broken_file() -> Result<(), String> {
        let mut library = ThemeLibrary::builtin();
        library.add(source("ok", r##"return { extends = "Nord" }"##));
        library.add(source("bad", r##"return { bg2 = "#000000" "##));
        library.add(source("child", r##"return { extends = "bad" }"##));
        assert!(!library.build_loaded(library.get("ok").ok_or("ok")?).broken);
        assert!(library.build_loaded(library.get("bad").ok_or("bad")?).broken);
        assert!(library.build_loaded(library.get("child").ok_or("child")?).broken);
        Ok(())
    }

    #[test]
    fn test_parse_theme_loaded_flags_syntax_error() {
        let library = ThemeLibrary::builtin();
        assert!(parse_theme_loaded(&library, "theme.lua", "return {").broken);
        assert!(!parse_theme_loaded(&library, "theme.lua", r##"return { bg2 = "#fff" }"##).broken);
    }

    #[test]
    fn test_fingerprint_of_changes_when_files_change() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let theme_lua = dir.path().join("theme.lua");
        let themes = dir.path().join("themes");
        fs::create_dir(&themes)?;

        let empty = fingerprint_of(&theme_lua, &themes);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].1, None);

        fs::write(&theme_lua, "return {}")?;
        let with_theme_lua = fingerprint_of(&theme_lua, &themes);
        assert_ne!(empty, with_theme_lua);

        fs::write(themes.join("a.lua"), "return {}")?;
        fs::write(themes.join("notes.txt"), "x")?;
        let with_user = fingerprint_of(&theme_lua, &themes);
        assert_eq!(with_user.len(), 2);

        fs::write(themes.join("a.lua"), "return { bg2 = \"#000000\" }")?;
        assert_ne!(with_user, fingerprint_of(&theme_lua, &themes));
        fs::write(themes.join("import.tmTheme"), "theme content")?;
        let with_import = fingerprint_of(&theme_lua, &themes);
        assert_eq!(with_import.len(), 3);
        fs::write(themes.join("import.tmTheme"), "edited import")?;
        assert_ne!(with_import, fingerprint_of(&theme_lua, &themes));
        Ok(())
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
