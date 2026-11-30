use std::{str::FromStr, sync::RwLock};

use iced::Color;
use iced_code_editor::{theme::Style as CodeEditorStyle, CodeEditor};
use once_cell::sync::Lazy;
use syntect::{
    highlighting::{
        Color as SynColor, FontStyle, Highlighter, ScopeSelectors, StyleModifier,
        Theme as SynTheme, ThemeItem, ThemeSettings,
    },
    parsing::Scope,
};

// Layout Constants
pub const SIDEBAR_DEFAULT_WIDTH: f32 = 280.0;
pub const SIDEBAR_MIN_WIDTH: f32 = 220.0;
pub const SIDEBAR_MAX_WIDTH: f32 = 500.0;
#[allow(dead_code)]
pub const RESIZE_HIT_WIDTH: f32 = 12.0;
pub const ICON_SIZE: f32 = 16.0;
pub const INDENT_WIDTH: f32 = 16.0;
pub const BORDER_RADIUS: f32 = 14.0;
/// Corner radius for editor tabs; shares the [`RADIUS_LG`] step of the radius scale.
pub const BORDER_RADIUS_TAB: f32 = RADIUS_LG;

/// Default width of the conversation panel, independent of the explorer.
pub const CHAT_DEFAULT_WIDTH: f32 = 400.0;
/// Font used consistently for source text and code previews.
pub const CODE_FONT: iced::Font = iced::Font {
    family: iced::font::Family::Name("Fira Code"),
    weight: iced::font::Weight::Medium,
    ..iced::Font::DEFAULT
};
/// Size for extended prose such as chat messages.
pub const TEXT_BODY: f32 = 16.0;

// Text Size Scale
/// Extra-small UI text: badges, hints and secondary metadata.
pub const TEXT_XS: f32 = 13.0;
/// Small UI text: secondary text such as the status bar, breadcrumbs,
/// metadata (hashes, dates, counts), hints, and loading or empty states.
pub const TEXT_SM: f32 = 14.0;
/// Medium UI text: primary labels, inputs and body copy.
pub const TEXT_MD: f32 = 15.0;
/// Large UI text: prominent inputs such as the finder and palette queries.
pub const TEXT_LG: f32 = 17.0;
/// Font size of the code editor text, in pixels.
///
/// Applied together with [`CODE_LINE_HEIGHT`] by [`apply_code_metrics`].
pub const CODE_FONT_SIZE: f32 = 16.0;
/// Default code line height in logical pixels. User font sizes preserve
/// this ratio to [`CODE_FONT_SIZE`].
pub const CODE_LINE_HEIGHT: f32 = 24.0;

/// Applies a font size and line-height multiple to `editor`.
///
/// The font size is set first: it recomputes the character width, and with
/// auto-adjust off it leaves the line height alone, so the fixed line height
/// set afterwards is the one that sticks.
pub fn apply_code_metrics(editor: &mut CodeEditor, font_size: f32, line_height: f32) {
    editor.set_font_size(font_size, false);
    editor.set_line_height(font_size * line_height);
}

/// Applies canvas and syntax colours together to a new or existing editor.
pub fn apply_editor_theme(editor: &mut CodeEditor, colors: &ThemeColors) {
    editor.set_theme(colors.editor_style);
    editor.set_syntax_theme(Some(colors.syntax_theme.clone()));
}

// Spacing Scale (used for padding and spacing between widgets)
/// Spacing step 1: the tightest gap between related elements.
pub const SPACE_1: f32 = 4.0;
/// Spacing step 2: the default gap and padding inside controls.
pub const SPACE_2: f32 = 8.0;
/// Spacing step 3: padding around groups and panel content.
pub const SPACE_3: f32 = 12.0;
/// Spacing step 4: the widest gap, between sections.
pub const SPACE_4: f32 = 16.0;

// Radius Scale
/// Small corner radius for buttons, inputs and list rows.
pub const RADIUS_SM: f32 = 6.0;
/// Large corner radius for cards, popups and tabs.
pub const RADIUS_LG: f32 = 10.0;

/// Presentation settings shared by UI view functions.
#[derive(Debug, Clone, Copy)]
pub struct Appearance {
    /// Font used for UI labels and inputs.
    pub ui_font: iced::Font,
    /// Independent UI text scale.
    pub text_scale: f32,
    /// Padding and gap scale.
    pub spacing_scale: f32,
    /// Corner radius scale.
    pub radius_scale: f32,
    /// Use generic file and folder icons.
    pub minimal_icons: bool,
}

impl Appearance {
    /// Resolves preferences into render settings.
    pub fn from_preferences(prefs: &crate::config::preferences::EditorPreferences) -> Self {
        Self {
            ui_font: iced::Font {
                family: font_family(&prefs.ui_font_family),
                weight: iced::font::Weight::Medium,
                ..iced::Font::DEFAULT
            },
            text_scale: prefs.ui_text_scale,
            spacing_scale: prefs.spacing_scale,
            radius_scale: prefs.radius_scale,
            minimal_icons: prefs.icon_theme == "minimal",
        }
    }
}

static APPEARANCE: Lazy<RwLock<Appearance>> = Lazy::new(|| {
    RwLock::new(Appearance::from_preferences(
        &crate::config::preferences::EditorPreferences::default(),
    ))
});

/// Applies appearance preferences to subsequent UI renders.
pub fn set_appearance(prefs: &crate::config::preferences::EditorPreferences) {
    *APPEARANCE.write().unwrap_or_else(|e| e.into_inner()) = Appearance::from_preferences(prefs);
}

/// Current UI presentation settings.
pub fn appearance() -> Appearance {
    *APPEARANCE.read().unwrap_or_else(|e| e.into_inner())
}

/// Resolves generic or installed font family names for iced.
/// Named families are interned once because iced requires static family names.
/// Missing installed fonts use the renderer's normal fallback.
pub fn font_family(name: &str) -> iced::font::Family {
    use iced::font::Family;
    match name {
        "monospace" => Family::Monospace,
        "serif" => Family::Serif,
        "sans-serif" | "system" => Family::SansSerif,
        _ => {
            static NAMES: Lazy<std::sync::Mutex<std::collections::HashMap<String, &'static str>>> =
                Lazy::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));
            let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
            if names.len() >= 128 && !names.contains_key(name) {
                return Family::SansSerif;
            }
            let interned = *names
                .entry(name.to_string())
                .or_insert_with(|| Box::leak(name.to_string().into_boxed_str()));
            Family::Name(interned)
        },
    }
}

/// Text input using the configured UI font and text size.
pub fn ui_text_input<'a, Message: Clone>(
    placeholder: &str,
    value: &str,
) -> iced::widget::TextInput<'a, Message> {
    iced::widget::text_input(placeholder, value)
        .font(appearance().ui_font)
        .size(text_md())
}

/// UI text using the configured font and default text size.
pub fn ui_text<'a>(content: impl iced::widget::text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    iced::widget::text(content).font(appearance().ui_font).size(text_md())
}

// ═══════════════════════════════════════════════════════════════════════════
// ThemeColors – the struct the rest of the app consumes
// ═══════════════════════════════════════════════════════════════════════════

/// Named syntax highlighting colours. Each maps onto a group of TextMate
/// scopes in [`build_syntax_theme`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SyntaxColors {
    /// Comments.
    pub comment: Color,
    /// Keywords, storage types and modifiers, tags.
    pub keyword: Color,
    /// Function names and calls, macros, markup headings.
    pub function: Color,
    /// Type and class names, attribute names.
    pub type_name: Color,
    /// Strings.
    pub string: Color,
    /// Numbers.
    pub number: Color,
    /// Language constants, escapes, regexes, decorators.
    pub constant: Color,
    /// Variables and parameters.
    pub variable: Color,
    /// Properties, members, namespaces, links.
    pub property: Color,
    /// Operators, lifetimes, invalid code.
    pub operator: Color,
    /// Punctuation and braces.
    pub punctuation: Color,
    /// Text that no scope rule colours.
    pub foreground: Color,
    /// Background the highlighter assumes, e.g. for previews and finders.
    pub background: Color,
    /// Caret colour the highlighter reports.
    pub caret: Color,
    /// Current-line highlight the highlighter reports.
    pub line_highlight: Color,
}

/// The complete set of colours the UI is drawn with.
///
/// Each colour is also reachable by a dotted token name (see [`TOKENS`],
/// [`ThemeColors::token`] and [`ThemeColors::set_token`]), which is what theme
/// files and `init.lua` use.
#[derive(Clone)]
pub struct ThemeColors {
    pub bg_primary: Color,
    pub bg_secondary: Color,
    pub bg_editor: Color,
    pub bg_tab_active: Color,
    pub bg_tab_inactive: Color,
    pub bg_status_bar: Color,
    pub bg_tab_bar: Color,
    pub bg_hover: Color,
    pub bg_pressed: Color,
    pub bg_drag_handle: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub text_dim: Color,
    pub text_placeholder: Color,
    pub border_subtle: Color,
    pub border_very_subtle: Color,
    pub selection: Color,
    pub shadow_dark: Color,
    pub shadow_light: Color,
    /// Main accent: active indicators, focused controls, primary buttons.
    pub accent: Color,
    /// Text and icons drawn on top of `accent`.
    pub on_accent: Color,
    /// Success state, e.g. "saved", passing checks.
    pub success: Color,
    /// Warning state.
    pub warning: Color,
    /// Error state.
    pub error: Color,
    /// Informational state, e.g. links and hints.
    pub info: Color,
    pub editor_style: CodeEditorStyle,
    /// Syntax colours `syntax_theme` is built from.
    pub syntax: SyntaxColors,
    pub syntax_theme: SynTheme,
}

/// Convert an `iced` colour to `syntect` colour
///
/// # Arguments
///
/// - `c` (`Color`) - The iced colour scheme.
///
/// # Returns
///
/// - `SynColor` - Syntect colour scheme.
fn to_syn(c: Color) -> SynColor {
    // Round rather than truncate: a colour read from "#b4befe" is 180/255,
    // and 180/255 * 255 can land just under 180 in floating point.
    let channel = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    SynColor {
        r: channel(c.r),
        g: channel(c.g),
        b: channel(c.b),
        a: 255,
    }
}

/// Build a single syntect ThemeItem from a scope selector string + foreground Color.
fn scope_item(scope_str: &str, fg: Color, style: FontStyle) -> ThemeItem {
    ThemeItem {
        scope: ScopeSelectors::from_str(scope_str).unwrap_or_default(),
        style: StyleModifier {
            foreground: Some(to_syn(fg)),
            background: None,
            font_style: Some(style),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn editor_style(
    background: Color,
    text_color: Color,
    gutter_background: Color,
    gutter_border: Color,
    line_number_color: Color,
    scrollbar_background: Color,
    scroller_color: Color,
    current_line_highlight: Color,
) -> CodeEditorStyle {
    CodeEditorStyle {
        background,
        text_color,
        gutter_background,
        gutter_border,
        line_number_color,
        line_number_active_color: text_color,
        scrollbar_background,
        scroller_color,
        current_line_highlight,
        whitespace_color: line_number_color,
        indent_guide_color: gutter_border,
        search_match_color: Color::from_rgba(
            scroller_color.r,
            scroller_color.g,
            scroller_color.b,
            0.25,
        ),
        search_match_current_color: Color::from_rgba(
            scroller_color.r,
            scroller_color.g,
            scroller_color.b,
            0.5,
        ),
        selection_color: Color::from_rgba(
            scroller_color.r,
            scroller_color.g,
            scroller_color.b,
            0.25,
        ),
        bracket_match_color: Color::from_rgba(
            scroller_color.r,
            scroller_color.g,
            scroller_color.b,
            0.35,
        ),
        ime_preedit_background_color: current_line_highlight,
    }
}

impl Default for ThemeColors {
    fn default() -> Self {
        // Default is Pinel Blueberry Dark.
        builtin_theme("Pinel Blueberry Dark")
    }
}

impl ThemeColors {
    /// Derives every token from a palette, so a theme only has to pick its
    /// raw colours.
    pub fn from_palette(name: &str, p: &Palette) -> Self {
        let syntax = SyntaxColors {
            comment: p.fg3,
            keyword: p.purple,
            function: p.blue,
            type_name: p.yellow,
            string: p.green,
            number: p.orange,
            constant: p.orange,
            variable: p.fg0,
            property: p.lavender,
            operator: p.red,
            punctuation: p.fg5,
            foreground: p.fg0,
            background: p.bg2,
            caret: p.fg0,
            line_highlight: p.bg3,
        };
        let syn = build_syntax_theme(name, &syntax);
        let blue = p.blue;

        Self {
            bg_primary: p.bg1,
            bg_secondary: p.bg1,
            bg_editor: p.bg2,
            bg_tab_active: p.bg3,
            bg_tab_inactive: p.bg1,
            bg_status_bar: p.bg1,
            bg_tab_bar: p.bg0,
            bg_hover: p.bg4,
            bg_pressed: p.bg5,
            bg_drag_handle: p.bg3,
            text_primary: p.fg0,
            text_secondary: p.fg1,
            text_muted: p.fg2,
            text_dim: p.fg3,
            text_placeholder: p.fg4,
            border_subtle: p.bg4,
            border_very_subtle: p.bg3,
            selection: Color::from_rgba(blue.r, blue.g, blue.b, 0.3),
            shadow_dark: Color::from_rgba(p.bg0.r, p.bg0.g, p.bg0.b, 0.5),
            shadow_light: Color::from_rgba(p.bg5.r, p.bg5.g, p.bg5.b, 0.08),
            accent: syntax.keyword,
            on_accent: readable_on(syntax.keyword),
            success: p.green,
            warning: p.yellow,
            error: p.red,
            info: p.blue,
            editor_style: editor_style(
                p.bg2,
                p.fg0,
                p.bg3,
                p.bg4,
                p.fg3,
                p.bg2,
                blue,
                Color::from_rgba(blue.r, blue.g, blue.b, 0.12),
            ),
            syntax,
            syntax_theme: syn,
        }
    }

    /// Rebuilds `syntax_theme` after `syntax` changed, keeping its name.
    pub fn rebuild_syntax_theme(&mut self) {
        let name = self.syntax_theme.name.clone().unwrap_or_default();
        self.syntax_theme = build_syntax_theme(&name, &self.syntax);
    }
}

/// The raw colours of a theme. [`ThemeColors::from_palette`] derives every
/// token from these.
///
/// Backgrounds run from `bg0` (furthest back, e.g. the tab bar) to `bg5`
/// (pressed controls); foregrounds from `fg0` (main text) to `fg5` (faintest).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Deepest background: tab bar, shadows.
    pub bg0: Color,
    /// Panels, sidebars, status bar.
    pub bg1: Color,
    /// Editor background.
    pub bg2: Color,
    /// Active tab, current line, subtle borders.
    pub bg3: Color,
    /// Hover, borders.
    pub bg4: Color,
    /// Pressed controls.
    pub bg5: Color,
    /// Main text.
    pub fg0: Color,
    /// Secondary text.
    pub fg1: Color,
    /// Muted text.
    pub fg2: Color,
    /// Dim text, comments, line numbers.
    pub fg3: Color,
    /// Placeholder text.
    pub fg4: Color,
    /// Faintest text, punctuation.
    pub fg5: Color,
    /// Red: errors, operators.
    pub red: Color,
    /// Orange: numbers, constants.
    pub orange: Color,
    /// Yellow: types, warnings.
    pub yellow: Color,
    /// Green: strings, success.
    pub green: Color,
    /// Blue: functions, info, selection.
    pub blue: Color,
    /// Purple: keywords, the main accent.
    pub purple: Color,
    /// Lavender: properties.
    pub lavender: Color,
}

/// Palette slot names, as used in theme files.
pub const PALETTE_SLOTS: &[&str] = &[
    "bg0", "bg1", "bg2", "bg3", "bg4", "bg5", "fg0", "fg1", "fg2", "fg3", "fg4", "fg5", "red",
    "orange", "yellow", "green", "blue", "purple", "lavender",
];

/// Catppuccin-style keys from older `theme.lua` files that Pinel never used.
/// They're accepted and ignored so old files load without warnings.
const IGNORED_LEGACY_KEYS: &[&str] = &[
    "teal",
    "sky",
    "pink",
    "rosewater",
    "flamingo",
    "maroon",
    "sapphire",
];

/// Older Catppuccin-style keys that still map onto palette slots.
const LEGACY_PALETTE_KEYS: &[&str] = &[
    "crust", "mantle", "base", "surface0", "surface1", "surface2", "text", "subtext1", "subtext0",
    "overlay2", "overlay1", "overlay0", "peach", "mauve",
];

/// The palette slot an older Catppuccin-style `theme.lua` key maps onto,
/// e.g. `base` → `bg2`, `mauve` → `purple`.
pub fn legacy_palette_slot(name: &str) -> Option<&'static str> {
    Some(match name {
        "crust" => "bg0",
        "mantle" => "bg1",
        "base" => "bg2",
        "surface0" => "bg3",
        "surface1" => "bg4",
        "surface2" => "bg5",
        "text" => "fg0",
        "subtext1" => "fg1",
        "subtext0" => "fg2",
        "overlay2" => "fg3",
        "overlay1" => "fg4",
        "overlay0" => "fg5",
        "peach" => "orange",
        "mauve" => "purple",
        _ => return None,
    })
}

impl Default for Palette {
    /// Catppuccin Mocha, the palette `theme.lua` starts from.
    fn default() -> Self {
        Self {
            bg0: Color::from_rgb8(0x11, 0x11, 0x1b),
            bg1: Color::from_rgb8(0x18, 0x18, 0x25),
            bg2: Color::from_rgb8(0x1e, 0x1e, 0x2e),
            bg3: Color::from_rgb8(0x31, 0x32, 0x44),
            bg4: Color::from_rgb8(0x45, 0x47, 0x5a),
            bg5: Color::from_rgb8(0x58, 0x5b, 0x70),
            fg0: Color::from_rgb8(0xcd, 0xd6, 0xf4),
            fg1: Color::from_rgb8(0xba, 0xc2, 0xde),
            fg2: Color::from_rgb8(0xa6, 0xad, 0xc8),
            fg3: Color::from_rgb8(0x93, 0x99, 0xb2),
            fg4: Color::from_rgb8(0x7f, 0x84, 0x9c),
            fg5: Color::from_rgb8(0x6c, 0x70, 0x86),
            red: Color::from_rgb8(0xf3, 0x8b, 0xa8),
            orange: Color::from_rgb8(0xfa, 0xb3, 0x87),
            yellow: Color::from_rgb8(0xf9, 0xe2, 0xaf),
            green: Color::from_rgb8(0xa6, 0xe3, 0xa1),
            blue: Color::from_rgb8(0x89, 0xb4, 0xfa),
            purple: Color::from_rgb8(0xcb, 0xa6, 0xf7),
            lavender: Color::from_rgb8(0xb4, 0xbe, 0xfe),
        }
    }
}

impl Palette {
    /// The field for slot `name` (see [`PALETTE_SLOTS`]).
    pub fn slot_mut(&mut self, name: &str) -> Option<&mut Color> {
        Some(match name {
            "bg0" => &mut self.bg0,
            "bg1" => &mut self.bg1,
            "bg2" => &mut self.bg2,
            "bg3" => &mut self.bg3,
            "bg4" => &mut self.bg4,
            "bg5" => &mut self.bg5,
            "fg0" => &mut self.fg0,
            "fg1" => &mut self.fg1,
            "fg2" => &mut self.fg2,
            "fg3" => &mut self.fg3,
            "fg4" => &mut self.fg4,
            "fg5" => &mut self.fg5,
            "red" => &mut self.red,
            "orange" => &mut self.orange,
            "yellow" => &mut self.yellow,
            "green" => &mut self.green,
            "blue" => &mut self.blue,
            "purple" => &mut self.purple,
            "lavender" => &mut self.lavender,
            _ => return None,
        })
    }
}

/// Builds a theme named `name` from theme-file entries.
///
/// Each key is either a palette slot ([`PALETTE_SLOTS`], or an older
/// Catppuccin-style key such as `base` or `mauve`), which every token is
/// derived from, or a token name ([`TOKENS`]), which overrides one colour
/// afterwards. Returns the theme plus a message for every entry that was
/// ignored; ignored entries keep their default.
pub fn theme_from_entries(name: &str, entries: &[(String, String)]) -> (ThemeColors, Vec<String>) {
    let mut palette = Palette::default();
    let mut overrides: Vec<(&str, Color)> = Vec::new();
    let mut problems = Vec::new();

    for (key, value) in entries {
        let key = key.as_str();
        if IGNORED_LEGACY_KEYS.contains(&key) {
            continue;
        }
        let slot = PALETTE_SLOTS
            .iter()
            .copied()
            .find(|s| *s == key)
            .or_else(|| legacy_palette_slot(key));
        let is_token = TOKENS.iter().any(|t| t.name == key) || legacy_token_name(key).is_some();
        if slot.is_none() && !is_token {
            problems.push(match closest_theme_key(key) {
                Some(guess) => format!("unknown colour `{key}` (did you mean `{guess}`?)"),
                None => format!("unknown colour `{key}`"),
            });
            continue;
        }

        let color = match parse_hex_color(value) {
            Ok(color) => color,
            Err(err) => {
                problems.push(format!("`{key}`: {err}"));
                continue;
            },
        };

        match slot.and_then(|slot| palette.slot_mut(slot)) {
            Some(target) => *target = color,
            None => overrides.push((key, color)),
        }
    }

    let mut theme = ThemeColors::from_palette(name, &palette);
    for (key, color) in overrides {
        if let Err(err) = theme.set_named_color(key, color) {
            problems.push(err);
        }
    }
    (theme, problems)
}

/// The palette slot or token name closest to `name`, for "did you mean".
fn closest_theme_key(name: &str) -> Option<&'static str> {
    TOKENS
        .iter()
        .map(|t| t.name)
        .chain(PALETTE_SLOTS.iter().copied())
        .chain(LEGACY_PALETTE_KEYS.iter().copied())
        .map(|n| (edit_distance(name, n), n))
        .filter(|(d, _)| *d <= 3)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}

impl ThemeColors {
    /// Foreground colour this theme's syntax highlighting gives `scope`
    /// (for example `"keyword"` or `"string"`), or the editor text colour
    /// when `scope` is not a valid scope name.
    pub fn syntax_color(&self, scope: &str) -> Color {
        let Ok(scope) = Scope::new(scope) else {
            return self.editor_style.text_color;
        };
        let fg = Highlighter::new(&self.syntax_theme).style_for_stack(&[scope]).foreground;
        Color::from_rgba8(fg.r, fg.g, fg.b, f32::from(fg.a) / 255.0)
    }

    /// A short palette that sums the theme up at a glance: editor
    /// background, accent, then the function, string and type colours.
    pub fn preview_swatches(&self) -> [Color; 5] {
        [
            self.bg_editor,
            self.accent,
            self.syntax_color("entity.name.function"),
            self.syntax_color("string"),
            self.syntax_color("entity.name.type"),
        ]
    }
}

/// Preview swatches for every entry of [`BUILTIN_THEMES`], built once since
/// each lookup would otherwise rebuild the whole theme.
static BUILTIN_SWATCHES: Lazy<Vec<[Color; 5]>> = Lazy::new(|| {
    BUILTIN_THEMES
        .iter()
        .map(|name| builtin_theme(name).preview_swatches())
        .collect()
});

/// [`ThemeColors::preview_swatches`] for the built-in theme `name`, or
/// `None` when `name` is not in [`BUILTIN_THEMES`].
pub fn builtin_theme_swatches(name: &str) -> Option<[Color; 5]> {
    let index = BUILTIN_THEMES.iter().position(|builtin| *builtin == name)?;
    BUILTIN_SWATCHES.get(index).copied()
}

pub static THEME: Lazy<RwLock<ThemeColors>> = Lazy::new(|| RwLock::new(ThemeColors::default()));

pub fn theme() -> std::sync::RwLockReadGuard<'static, ThemeColors> {
    THEME.read().unwrap_or_else(|e| e.into_inner())
}

pub fn set_theme(t: ThemeColors) {
    let mut w = THEME.write().unwrap_or_else(|e| e.into_inner());
    *w = t;
}

/// Builds the iced theme that matches a Pinel palette.
///
/// iced picks the window's light or dark appearance from this theme, so a
/// dark palette gets a dark title bar on macOS. Widgets Pinel doesn't style
/// itself fall back to these colours too.
pub fn iced_theme(colors: &ThemeColors) -> iced::Theme {
    let name = format!("Pinel {:?} {:?}", colors.bg_primary, colors.text_primary);
    iced::Theme::custom(
        name,
        iced::theme::Palette {
            background: colors.bg_primary,
            text: colors.text_primary,
            primary: colors.accent,
            success: colors.success,
            warning: colors.warning,
            danger: colors.error,
        },
    )
}

/// Dark or light text, whichever reads better on `background`.
///
/// Uses WCAG relative luminance: backgrounds lighter than about mid-grey get
/// near-black text, darker ones get white.
pub fn readable_on(background: Color) -> Color {
    fn linear(c: f32) -> f32 {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }
    let luminance = 0.2126 * linear(background.r)
        + 0.7152 * linear(background.g)
        + 0.0722 * linear(background.b);
    if luminance > 0.179 {
        Color::from_rgb(0.067, 0.067, 0.106)
    } else {
        Color::WHITE
    }
}

/// Parses `#RRGGBB` or `#RRGGBBAA` (the `#` is optional) into a colour.
pub fn parse_hex_color(input: &str) -> Result<Color, String> {
    let hex = input.trim().trim_start_matches('#');

    // The digits are sliced by byte offset below, so anything non-ASCII
    // would split a character and panic.
    if !hex.is_ascii() {
        return Err(format!("invalid color: {input}"));
    }

    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            Ok(Color::from_rgb8(r, g, b))
        },
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            let g = u8::from_str_radix(&hex[2..4], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            let b = u8::from_str_radix(&hex[4..6], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            let a = u8::from_str_radix(&hex[6..8], 16)
                .map_err(|_| format!("invalid color: {input}"))?;
            Ok(Color::from_rgba8(r, g, b, a as f32 / 255.0))
        },
        _ => Err(format!("expected #RRGGBB or #RRGGBBAA, got: {input}")),
    }
}

/// A theme token: a dotted name for one colour in [`ThemeColors`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenInfo {
    /// Name used in theme files and `init.lua`, e.g. `tab.active.background`.
    pub name: &'static str,
    /// What the colour is used for.
    pub description: &'static str,
}

/// Defines [`TOKENS`] and the lookups behind [`ThemeColors::token`] and
/// [`ThemeColors::set_token`] from one list, so they can't drift apart.
macro_rules! theme_tokens {
    ($( $name:literal => $($field:ident).+ : $desc:literal ),* $(,)?) => {
        /// Every theme token, in the order they're documented.
        pub const TOKENS: &[TokenInfo] = &[
            $( TokenInfo { name: $name, description: $desc } ),*
        ];

        impl ThemeColors {
            /// The colour of token `name`, or `None` if there is no such token.
            // Read by tests for now; theme files and the token inspector use it next.
            #[allow(dead_code)]
            pub fn token(&self, name: &str) -> Option<Color> {
                match name {
                    $( $name => Some(self.$($field).+), )*
                    _ => None,
                }
            }

            fn token_mut(&mut self, name: &str) -> Option<&mut Color> {
                match name {
                    $( $name => Some(&mut self.$($field).+), )*
                    _ => None,
                }
            }
        }
    };
}

theme_tokens! {
    "window.background" => bg_primary: "Main window and panel background",
    "sidebar.background" => bg_secondary: "Sidebar, file tree and side panels",
    "editor.pane.background" => bg_editor: "Area around and behind editors, previews and empty states",
    "tab.active.background" => bg_tab_active: "The selected tab",
    "tab.inactive.background" => bg_tab_inactive: "Tabs that aren't selected",
    "tabbar.background" => bg_tab_bar: "The strip behind the tabs",
    "statusbar.background" => bg_status_bar: "Status bar",
    "control.hover" => bg_hover: "Buttons and rows under the mouse",
    "control.pressed" => bg_pressed: "Buttons and rows being clicked",
    "drag_handle" => bg_drag_handle: "Panel resize handles",
    "text.primary" => text_primary: "Main text",
    "text.secondary" => text_secondary: "Secondary text",
    "text.muted" => text_muted: "Labels, hints and less important text",
    "text.dim" => text_dim: "Faint text, e.g. disabled items",
    "text.placeholder" => text_placeholder: "Placeholder text in empty inputs",
    "border.subtle" => border_subtle: "Panel and control borders",
    "border.faint" => border_very_subtle: "Very light dividers",
    "selection" => selection: "Selected rows and items outside the editor",
    "shadow.dark" => shadow_dark: "Drop shadows",
    "shadow.light" => shadow_light: "Soft glows and highlights",
    "accent.primary" => accent: "Active indicators, focused controls, primary buttons",
    "accent.foreground" => on_accent: "Text and icons on top of the accent colour",
    "status.success" => success: "Success messages and states",
    "status.warning" => warning: "Warnings",
    "status.error" => error: "Errors",
    "status.info" => info: "Information and links",
    "editor.background" => editor_style.background: "Code editor background",
    "editor.text" => editor_style.text_color: "Code editor default text",
    "editor.gutter.background" => editor_style.gutter_background: "Line number gutter",
    "editor.gutter.border" => editor_style.gutter_border: "Line between gutter and code",
    "editor.line_number" => editor_style.line_number_color: "Line numbers",
    "editor.line_number.active" => editor_style.line_number_active_color: "Line number of the cursor's line",
    "editor.scrollbar.background" => editor_style.scrollbar_background: "Scrollbar track",
    "editor.scroller" => editor_style.scroller_color: "Scrollbar thumb",
    "editor.current_line" => editor_style.current_line_highlight: "Highlight on the cursor's line",
    "editor.whitespace" => editor_style.whitespace_color: "Visible spaces and tabs",
    "editor.indent_guide" => editor_style.indent_guide_color: "Indent guides",
    "editor.search_match" => editor_style.search_match_color: "Search matches",
    "editor.search_match.current" => editor_style.search_match_current_color: "The current search match",
    "editor.selection" => editor_style.selection_color: "Selected text",
    "editor.bracket_match" => editor_style.bracket_match_color: "Matching bracket highlight",
    "syntax.comment" => syntax.comment: "Comments",
    "syntax.keyword" => syntax.keyword: "Keywords, storage types, tags",
    "syntax.function" => syntax.function: "Functions, macros, headings",
    "syntax.type" => syntax.type_name: "Types, classes, attribute names",
    "syntax.string" => syntax.string: "Strings",
    "syntax.number" => syntax.number: "Numbers",
    "syntax.constant" => syntax.constant: "Constants, escapes, regexes, decorators",
    "syntax.variable" => syntax.variable: "Variables and parameters",
    "syntax.property" => syntax.property: "Properties, members, namespaces",
    "syntax.operator" => syntax.operator: "Operators, lifetimes, invalid code",
    "syntax.punctuation" => syntax.punctuation: "Punctuation and braces",
    "syntax.foreground" => syntax.foreground: "Code text that no other syntax colour covers",
    "syntax.background" => syntax.background: "Background behind highlighted code in previews and finders",
    "syntax.caret" => syntax.caret: "Caret colour in highlighted previews",
    "syntax.line_highlight" => syntax.line_highlight: "Current-line highlight in highlighted previews",
}

/// The token name closest to `name` by edit distance, if any is close enough
/// to be a likely typo.
pub fn closest_token(name: &str) -> Option<&'static str> {
    TOKENS
        .iter()
        .map(|t| (edit_distance(name, t.name), t.name))
        .filter(|(d, _)| *d <= 3)
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| n)
}

/// Edit distance between `a` and `b`, by characters: insertions, deletions,
/// substitutions and swaps of two neighbouring characters each count as one
/// (optimal string alignment distance).
pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (d[i - 1][j] + 1).min(d[i][j - 1] + 1).min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = best;
        }
    }
    d[a.len()][b.len()]
}

/// The token an older `set_color` name refers to, e.g. `bg_primary` →
/// `window.background`. `None` if `name` isn't an old name.
pub fn legacy_token_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "bg_primary" => "window.background",
        "bg_secondary" => "sidebar.background",
        "bg_editor" => "editor.pane.background",
        "bg_tab_active" => "tab.active.background",
        "bg_tab_inactive" => "tab.inactive.background",
        "bg_status_bar" => "statusbar.background",
        "bg_tab_bar" => "tabbar.background",
        "bg_hover" => "control.hover",
        "bg_pressed" => "control.pressed",
        "bg_drag_handle" => "drag_handle",
        "text_primary" => "text.primary",
        "text_secondary" => "text.secondary",
        "text_muted" => "text.muted",
        "text_dim" => "text.dim",
        "text_placeholder" => "text.placeholder",
        "border_subtle" => "border.subtle",
        "border_very_subtle" => "border.faint",
        "shadow_dark" => "shadow.dark",
        "shadow_light" => "shadow.light",
        "editor.text_color" => "editor.text",
        "editor.gutter_background" => "editor.gutter.background",
        "editor.gutter_border" => "editor.gutter.border",
        "editor.line_number_color" => "editor.line_number",
        "editor.line_number_active_color" => "editor.line_number.active",
        "editor.scrollbar_background" => "editor.scrollbar.background",
        "editor.scroller_color" => "editor.scroller",
        "editor.current_line_highlight" => "editor.current_line",
        _ => return None,
    })
}

impl ThemeColors {
    /// Sets token `name` to `color`. Changing a `syntax.*` token also rebuilds
    /// the syntax highlighting theme.
    pub fn set_token(&mut self, name: &str, color: Color) -> Result<(), String> {
        let slot = self.token_mut(name).ok_or_else(|| match closest_token(name) {
            Some(guess) => format!("unknown theme color: {name} (did you mean {guess}?)"),
            None => format!("unknown theme color: {name}"),
        })?;
        *slot = color;
        if name.starts_with("syntax.") {
            self.rebuild_syntax_theme();
        }
        Ok(())
    }

    /// Like [`set_token`](Self::set_token), but also accepts the older names
    /// from before tokens existed (`bg_primary`, `editor.text_color`, …).
    pub fn set_named_color(&mut self, name: &str, color: Color) -> Result<(), String> {
        self.set_token(legacy_token_name(name).unwrap_or(name), color)
    }
}

/// Pinel Blueberry Dark, the default theme.
pub fn pinel_blueberry_dark_theme() -> ThemeColors {
    builtin_theme("Pinel Blueberry Dark")
}

// ═══════════════════════════════════════════════════════════════════════════
// Built-in themes (the palettes live in src/themes/*.lua)
// ═══════════════════════════════════════════════════════════════════════════

/// List of all built-in theme names.
/// The first two entries are the "Pinel Blueberry" themes and serve as the default.
pub const BUILTIN_THEMES: &[&str] = &[
    "Pinel Blueberry Dark",
    "Pinel Blueberry Light",
    "Catppuccin Mocha",
    "Gruvbox Dark",
    "GitHub Dark",
    "Nord",
    "TokyoNight",
    "Ayu Dark",
];

/// `Ok` if `name` is a built-in theme, otherwise an error that lists them.
pub fn check_builtin_theme_name(name: &str) -> Result<(), String> {
    if BUILTIN_THEMES.contains(&name) {
        Ok(())
    } else {
        Err(format!(
            "unknown built-in theme \"{name}\" (available: {})",
            BUILTIN_THEMES.join(", ")
        ))
    }
}

/// Returns the built-in theme `name`, falling back to Pinel Blueberry Dark
/// for unknown names. The themes are read from `src/themes/*.lua`, embedded
/// in the binary, and built once.
pub fn builtin_theme(name: &str) -> ThemeColors {
    use crate::config::theme_manager::builtin_theme_colors;
    builtin_theme_colors(name)
        .or_else(|| builtin_theme_colors("Pinel Blueberry Dark"))
        .unwrap_or_else(|| ThemeColors::from_palette(name, &Palette::default()))
}

/// One syntax highlighting rule: the TextMate scopes it matches, the
/// `syntax.*` token that colours them, and the font style.
#[derive(Debug, Clone, Copy)]
pub struct ScopeRule {
    /// Scope selector, e.g. `"string, string.quoted"`.
    pub selector: &'static str,
    /// Token whose colour is used, e.g. `"syntax.string"`.
    pub token: &'static str,
    /// Bold / italic.
    pub style: FontStyle,
}

/// Every syntax highlighting rule, in the order syntect sees them.
pub const SCOPE_RULES: &[ScopeRule] = &[
    ScopeRule {
        selector: "comment, comment.line, comment.block, punctuation.definition.comment",
        token: "syntax.comment",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector:
            "keyword, keyword.control, keyword.operator.logical, storage.type, storage.modifier",
        token: "syntax.keyword",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "entity.name.function, support.function, meta.function-call",
        token: "syntax.function",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "entity.name.type, entity.name.class, support.type, support.class",
        token: "syntax.type",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "string, string.quoted, punctuation.definition.string",
        token: "syntax.string",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "constant.numeric, constant.numeric.integer, constant.numeric.float",
        token: "syntax.number",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "constant.language, constant.language.boolean",
        token: "syntax.constant",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector: "constant.other, variable.other.constant",
        token: "syntax.constant",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "variable, variable.other, variable.parameter",
        token: "syntax.variable",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "variable.other.property, variable.other.member, support.variable.property",
        token: "syntax.property",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "keyword.operator, keyword.operator.assignment, punctuation.accessor",
        token: "syntax.operator",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "punctuation, punctuation.section, punctuation.separator, meta.brace",
        token: "syntax.punctuation",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "entity.name.tag, punctuation.definition.tag",
        token: "syntax.keyword",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "entity.other.attribute-name",
        token: "syntax.type",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector: "entity.name.namespace, entity.name.module",
        token: "syntax.property",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "entity.name.macro, support.function.macro",
        token: "syntax.function",
        style: FontStyle::BOLD,
    },
    ScopeRule {
        selector: "storage.modifier.lifetime, entity.name.lifetime",
        token: "syntax.operator",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector: "constant.character.escape",
        token: "syntax.constant",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "string.regexp",
        token: "syntax.constant",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "meta.decorator, meta.annotation, punctuation.decorator",
        token: "syntax.constant",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector: "markup.heading, entity.name.section",
        token: "syntax.function",
        style: FontStyle::BOLD,
    },
    ScopeRule {
        selector: "markup.bold",
        token: "syntax.foreground",
        style: FontStyle::BOLD,
    },
    ScopeRule {
        selector: "markup.italic",
        token: "syntax.foreground",
        style: FontStyle::ITALIC,
    },
    ScopeRule {
        selector: "markup.underline.link, string.other.link",
        token: "syntax.property",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "markup.inserted",
        token: "syntax.string",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "markup.deleted",
        token: "syntax.operator",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "markup.changed",
        token: "syntax.type",
        style: FontStyle::empty(),
    },
    ScopeRule {
        selector: "invalid, invalid.illegal",
        token: "syntax.operator",
        style: FontStyle::empty(),
    },
];

impl SyntaxColors {
    /// The colour of `syntax.*` token `name`.
    pub fn by_token(&self, name: &str) -> Option<Color> {
        Some(match name {
            "syntax.comment" => self.comment,
            "syntax.keyword" => self.keyword,
            "syntax.function" => self.function,
            "syntax.type" => self.type_name,
            "syntax.string" => self.string,
            "syntax.number" => self.number,
            "syntax.constant" => self.constant,
            "syntax.variable" => self.variable,
            "syntax.property" => self.property,
            "syntax.operator" => self.operator,
            "syntax.punctuation" => self.punctuation,
            "syntax.foreground" => self.foreground,
            "syntax.background" => self.background,
            "syntax.caret" => self.caret,
            "syntax.line_highlight" => self.line_highlight,
            _ => return None,
        })
    }
}

/// The scope rules for `c`, from [`SCOPE_RULES`]. `fg` colours bold and
/// italic markup.
fn syntax_scopes(c: &SyntaxColors, fg: Color) -> Vec<ThemeItem> {
    SCOPE_RULES
        .iter()
        .map(|rule| {
            let color = if rule.token == "syntax.foreground" {
                fg
            } else {
                c.by_token(rule.token).unwrap_or(fg)
            };
            scope_item(rule.selector, color, rule.style)
        })
        .collect()
}

fn build_syntax_theme(name: &str, syntax: &SyntaxColors) -> SynTheme {
    let fg = syntax.foreground;
    let scopes = syntax_scopes(syntax, fg);

    SynTheme {
        name: Some(name.to_string()),
        author: None,
        settings: ThemeSettings {
            foreground: Some(to_syn(fg)),
            background: Some(to_syn(syntax.background)),
            caret: Some(to_syn(syntax.caret)),
            line_highlight: Some(to_syn(syntax.line_highlight)),
            selection: Some(SynColor {
                r: (fg.r * 255.0) as u8,
                g: (fg.g * 255.0) as u8,
                b: (fg.b * 255.0) as u8,
                a: 77,
            }),
            ..ThemeSettings::default()
        },
        scopes,
    }
}

/// Configured value of [`TEXT_BODY`].
pub fn text_body() -> f32 {
    TEXT_BODY * appearance().text_scale
}

/// Configured value of [`TEXT_XS`].
pub fn text_xs() -> f32 {
    TEXT_XS * appearance().text_scale
}

/// Configured value of [`TEXT_SM`].
pub fn text_sm() -> f32 {
    TEXT_SM * appearance().text_scale
}

/// Configured value of [`TEXT_MD`].
pub fn text_md() -> f32 {
    TEXT_MD * appearance().text_scale
}

/// Configured value of [`TEXT_LG`].
pub fn text_lg() -> f32 {
    TEXT_LG * appearance().text_scale
}

/// Configured value of [`SPACE_1`].
pub fn space_1() -> f32 {
    SPACE_1 * appearance().spacing_scale
}

/// Configured value of [`SPACE_2`].
pub fn space_2() -> f32 {
    SPACE_2 * appearance().spacing_scale
}

/// Configured value of [`SPACE_3`].
pub fn space_3() -> f32 {
    SPACE_3 * appearance().spacing_scale
}

/// Configured value of [`SPACE_4`].
pub fn space_4() -> f32 {
    SPACE_4 * appearance().spacing_scale
}

/// Configured value of [`RADIUS_SM`].
pub fn radius_sm() -> f32 {
    RADIUS_SM * appearance().radius_scale
}

/// Configured value of [`RADIUS_LG`].
pub fn radius_lg() -> f32 {
    RADIUS_LG * appearance().radius_scale
}

/// Configured value of [`BORDER_RADIUS`].
pub fn border_radius() -> f32 {
    BORDER_RADIUS * appearance().radius_scale
}

/// Configured value of [`BORDER_RADIUS_TAB`].
pub fn border_radius_tab() -> f32 {
    BORDER_RADIUS_TAB * appearance().radius_scale
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_syntax_color_invalid_scope_falls_back_to_text() {
        let theme = builtin_theme("Nord");
        let too_many_atoms = "a.b.c.d.e.f.g.h.i.j";
        assert_eq!(
            theme.syntax_color(too_many_atoms),
            theme.editor_style.text_color
        );
    }

    #[test]
    fn test_builtin_theme_swatches_unknown_name() {
        assert!(builtin_theme_swatches("Not A Theme").is_none());
    }

    #[test]
    fn test_builtin_theme_swatches_differ_between_themes() {
        let swatches: Vec<[Color; 5]> =
            BUILTIN_THEMES.iter().filter_map(|name| builtin_theme_swatches(name)).collect();
        assert_eq!(swatches.len(), BUILTIN_THEMES.len());
        for (i, a) in swatches.iter().enumerate() {
            for b in &swatches[i + 1..] {
                assert_ne!(a, b, "two built-in themes share a preview palette");
            }
        }
    }

    use super::*;
    use iced::theme::{Base, Mode};

    #[test]
    fn test_appearance_resolves_preferences_and_font_families() {
        let prefs = crate::config::preferences::EditorPreferences {
            ui_font_family: "serif".into(),
            code_font_family: "monospace".into(),
            ui_text_scale: 1.25,
            spacing_scale: 0.75,
            radius_scale: 0.0,
            icon_theme: "minimal".into(),
            ..Default::default()
        };
        let appearance = Appearance::from_preferences(&prefs);
        assert_eq!(appearance.ui_font.family, iced::font::Family::Serif);
        assert_eq!(prefs.code_font().family, iced::font::Family::Monospace);
        assert_eq!(appearance.text_scale, 1.25);
        assert_eq!(appearance.spacing_scale, 0.75);
        assert_eq!(appearance.radius_scale, 0.0);
        assert!(appearance.minimal_icons);
        assert_eq!(font_family("Fira Code"), font_family("Fira Code"));
    }

    #[test]
    fn test_apply_code_metrics_supports_custom_line_height() {
        let mut editor = CodeEditor::new("one\ntwo", "txt");
        for (size, multiple) in [(12.0, 1.0), (24.0, 2.5), (16.0, 1.5)] {
            apply_code_metrics(&mut editor, size, multiple);
            assert_eq!(editor.font_size(), size);
            assert_eq!(editor.line_height(), size * multiple);
        }
    }

    #[test]
    fn test_iced_theme_dark_palette_is_dark() {
        let theme = iced_theme(&builtin_theme("Pinel Blueberry Dark"));
        assert_eq!(theme.mode(), Mode::Dark);
    }

    #[test]
    fn test_iced_theme_light_palette_is_light() {
        let theme = iced_theme(&builtin_theme("Pinel Blueberry Light"));
        assert_eq!(theme.mode(), Mode::Light);
    }

    #[test]
    fn test_builtin_theme_catppuccin_mocha_not_fallback() {
        let theme = builtin_theme("Catppuccin Mocha");
        assert_eq!(theme.syntax_theme.name.as_deref(), Some("Catppuccin Mocha"));
    }

    #[test]
    fn test_builtin_theme_every_listed_name_resolves() {
        for name in BUILTIN_THEMES.iter().filter(|name| **name != "Pinel Blueberry Dark") {
            let theme = builtin_theme(name);
            assert_ne!(
                theme.syntax_theme.name.as_deref(),
                Some("Pinel Blueberry Dark"),
                "built-in theme {name:?} fell back to Pinel Blueberry Dark"
            );
        }
    }

    #[test]
    fn test_check_builtin_theme_name_accepts_every_builtin() {
        for name in BUILTIN_THEMES {
            assert!(check_builtin_theme_name(name).is_ok(), "{name}");
        }
    }

    #[test]
    fn test_check_builtin_theme_name_rejects_typo() {
        let err = check_builtin_theme_name("Nrod").err().unwrap_or_default();
        assert!(err.contains("\"Nrod\""), "{err}");
        assert!(err.contains("Nord"), "{err}");
    }

    #[test]
    fn test_parse_hex_color_rejects_non_ascii_without_panicking() {
        // 6 bytes long, but byte 2 falls inside the 'é'.
        assert!(parse_hex_color("aé123").is_err());
        assert!(parse_hex_color("#ééé").is_err());
    }

    #[test]
    fn test_parse_hex_color_rejects_short_and_invalid_values() {
        assert!(parse_hex_color("#fff").is_err());
        assert!(parse_hex_color("").is_err());
        assert!(parse_hex_color("#gggggg").is_err());
    }

    #[test]
    fn test_parse_hex_color_accepts_rgb_and_rgba() -> Result<(), String> {
        assert_eq!(parse_hex_color("#ff0000")?, Color::from_rgb8(255, 0, 0));
        assert_eq!(parse_hex_color("00ff00")?, Color::from_rgb8(0, 255, 0));
        let c = parse_hex_color("#0000ff80")?;
        assert!((c.a - 128.0 / 255.0).abs() < 1e-6);
        Ok(())
    }

    fn entries(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn test_theme_from_entries_malformed_colours_fall_back_to_defaults() {
        let defaults = ThemeColors::from_palette("Custom", &Palette::default());
        let (theme, problems) = theme_from_entries(
            "Custom",
            &entries(&[
                ("base", "#fff"),
                ("mantle", ""),
                ("text", "aé123"),
                ("blue", "nope"),
            ]),
        );
        assert_eq!(problems.len(), 4, "{problems:?}");
        assert_eq!(theme.bg_editor, defaults.bg_editor);
        assert_eq!(theme.bg_primary, defaults.bg_primary);
        assert_eq!(theme.text_primary, defaults.text_primary);
        assert_eq!(theme.selection, defaults.selection);
    }

    #[test]
    fn test_theme_from_entries_legacy_and_slot_names_agree() -> Result<(), String> {
        let (legacy, p1) = theme_from_entries("A", &entries(&[("base", "#102030")]));
        let (slot, p2) = theme_from_entries("A", &entries(&[("bg2", "#102030")]));
        assert!(p1.is_empty() && p2.is_empty());
        assert_eq!(legacy.bg_editor, parse_hex_color("#102030")?);
        assert_eq!(legacy.bg_editor, slot.bg_editor);
        Ok(())
    }

    #[test]
    fn test_theme_from_entries_token_overrides_win_over_palette() -> Result<(), String> {
        let (theme, problems) = theme_from_entries(
            "A",
            &entries(&[("tab.active.background", "#ff0000"), ("bg3", "#00ff00")]),
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(theme.bg_tab_active, parse_hex_color("#ff0000")?);
        // bg3 still reaches the tokens that weren't overridden.
        assert_eq!(theme.bg_drag_handle, parse_hex_color("#00ff00")?);
        Ok(())
    }

    #[test]
    fn test_theme_from_entries_syntax_token_rebuilds_highlighting() -> Result<(), String> {
        let (theme, problems) = theme_from_entries("A", &entries(&[("syntax.string", "#ff0000")]));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(theme.syntax.string, parse_hex_color("#ff0000")?);
        Ok(())
    }

    #[test]
    fn test_theme_from_entries_ignores_unused_legacy_keys_silently() {
        let (_, problems) = theme_from_entries(
            "A",
            &entries(&[("teal", "#123456"), ("flamingo", "#123456")]),
        );
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn test_theme_from_entries_unknown_key_suggests() {
        let (_, problems) = theme_from_entries("A", &entries(&[("purpel", "#123456")]));
        assert_eq!(
            problems,
            vec!["unknown colour `purpel` (did you mean `purple`?)".to_string()]
        );
    }

    #[test]
    fn test_palette_default_matches_from_palette_default_theme() {
        let (theme, problems) = theme_from_entries("Custom", &[]);
        assert!(problems.is_empty());
        let expected = ThemeColors::from_palette("Custom", &Palette::default());
        assert_eq!(theme.bg_editor, expected.bg_editor);
        assert_eq!(theme.syntax, expected.syntax);
    }

    #[test]
    fn test_palette_slot_mut_covers_every_slot() {
        let mut palette = Palette::default();
        for slot in PALETTE_SLOTS {
            assert!(palette.slot_mut(slot).is_some(), "{slot}");
        }
    }

    #[test]
    fn test_legacy_palette_slot_targets_exist() {
        let mut palette = Palette::default();
        for key in LEGACY_PALETTE_KEYS {
            let slot = legacy_palette_slot(key).unwrap_or("missing");
            assert!(palette.slot_mut(slot).is_some(), "{key} -> {slot}");
        }
    }

    #[test]
    fn test_tokens_names_are_unique_and_resolve() {
        let theme = ThemeColors::default();
        let mut seen = std::collections::HashSet::new();
        for token in TOKENS {
            assert!(seen.insert(token.name), "duplicate token {}", token.name);
            assert!(
                theme.token(token.name).is_some(),
                "{} doesn't resolve",
                token.name
            );
            assert!(!token.description.is_empty());
        }
    }

    #[test]
    fn test_set_token_updates_value() -> Result<(), String> {
        let mut theme = ThemeColors::default();
        let red = Color::from_rgb8(255, 0, 0);
        for token in TOKENS {
            theme.set_token(token.name, red)?;
            assert_eq!(theme.token(token.name), Some(red), "{}", token.name);
        }
        Ok(())
    }

    #[test]
    fn test_set_token_unknown_name_suggests_closest() {
        let mut theme = ThemeColors::default();
        let err = theme.set_token("tab.activ.background", Color::BLACK).err().unwrap_or_default();
        assert!(err.contains("did you mean tab.active.background?"), "{err}");
    }

    #[test]
    fn test_closest_token_ignores_unrelated_names() {
        assert_eq!(closest_token("completely.different"), None);
        assert_eq!(closest_token("syntax.strng"), Some("syntax.string"));
    }

    #[test]
    fn test_edit_distance_basics() {
        assert_eq!(edit_distance("", ""), 0);
        assert_eq!(edit_distance("abc", "abc"), 0);
        assert_eq!(edit_distance("abc", "abd"), 1);
        assert_eq!(edit_distance("abc", ""), 3);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
        assert_eq!(edit_distance("bsae", "base"), 1);
    }

    #[test]
    fn test_set_token_syntax_rebuilds_highlighting() -> Result<(), String> {
        let mut theme = builtin_theme("Nord");
        let red = Color::from_rgb8(255, 0, 0);
        theme.set_token("syntax.string", red)?;

        let string_rule = theme
            .syntax_theme
            .scopes
            .iter()
            .find(|item| format!("{:?}", item.scope).contains("string.quoted"))
            .ok_or("no string rule")?;
        assert_eq!(string_rule.style.foreground, Some(to_syn(red)));
        assert_eq!(theme.syntax_theme.name.as_deref(), Some("Nord"));
        Ok(())
    }

    #[test]
    fn test_set_named_color_accepts_legacy_names() -> Result<(), String> {
        let mut theme = ThemeColors::default();
        let red = Color::from_rgb8(255, 0, 0);
        theme.set_named_color("bg_primary", red)?;
        theme.set_named_color("editor.text_color", red)?;
        assert_eq!(theme.bg_primary, red);
        assert_eq!(theme.editor_style.text_color, red);
        Ok(())
    }

    #[test]
    fn test_legacy_token_name_targets_exist() {
        let theme = ThemeColors::default();
        for old in [
            "bg_primary",
            "bg_secondary",
            "bg_editor",
            "bg_tab_active",
            "bg_tab_inactive",
            "bg_status_bar",
            "bg_tab_bar",
            "bg_hover",
            "bg_pressed",
            "bg_drag_handle",
            "text_primary",
            "text_secondary",
            "text_muted",
            "text_dim",
            "text_placeholder",
            "border_subtle",
            "border_very_subtle",
            "shadow_dark",
            "shadow_light",
            "editor.text_color",
            "editor.gutter_background",
            "editor.gutter_border",
            "editor.line_number_color",
            "editor.line_number_active_color",
            "editor.scrollbar_background",
            "editor.scroller_color",
            "editor.current_line_highlight",
        ] {
            let new = legacy_token_name(old).unwrap_or("missing");
            assert!(theme.token(new).is_some(), "{old} -> {new}");
        }
    }

    #[test]
    fn test_from_palette_uses_palette_slots() -> Result<(), String> {
        let palette = Palette {
            purple: parse_hex_color("#ff00ff")?,
            bg2: parse_hex_color("#010203")?,
            ..Palette::default()
        };
        let theme = ThemeColors::from_palette("Test", &palette);
        assert_eq!(theme.syntax.keyword, palette.purple);
        assert_eq!(theme.accent, palette.purple);
        assert_eq!(theme.bg_editor, palette.bg2);
        assert_eq!(theme.editor_style.background, palette.bg2);
        assert_eq!(theme.syntax_theme.name.as_deref(), Some("Test"));
        Ok(())
    }

    #[test]
    fn test_builtin_themes_status_colours_are_distinct() {
        for name in BUILTIN_THEMES {
            let t = builtin_theme(name);
            let status = [t.success, t.warning, t.error, t.info];
            for (i, a) in status.iter().enumerate() {
                for b in &status[i + 1..] {
                    assert_ne!(a, b, "{name} reuses a status colour");
                }
            }
        }
    }

    #[test]
    fn test_readable_on_picks_dark_text_on_light_background() {
        assert_eq!(
            readable_on(Color::WHITE),
            Color::from_rgb(0.067, 0.067, 0.106)
        );
        assert_eq!(
            readable_on(Color::from_rgb(0.796, 0.651, 0.969)),
            readable_on(Color::WHITE)
        );
    }

    #[test]
    fn test_readable_on_picks_white_on_dark_background() {
        assert_eq!(readable_on(Color::BLACK), Color::WHITE);
        assert_eq!(
            readable_on(Color::from_rgb(0.533, 0.224, 0.937)),
            Color::WHITE
        );
    }

    #[test]
    fn test_builtin_themes_on_accent_matches_accent() {
        for name in BUILTIN_THEMES {
            let t = builtin_theme(name);
            assert_eq!(t.on_accent, readable_on(t.accent), "{name}");
        }
    }

    #[test]
    fn test_iced_theme_uses_theme_accent_and_status() {
        for name in BUILTIN_THEMES {
            let colors = builtin_theme(name);
            let palette = iced_theme(&colors).palette();
            assert_eq!(palette.primary, colors.accent, "{name}");
            assert_eq!(palette.success, colors.success, "{name}");
            assert_eq!(palette.warning, colors.warning, "{name}");
            assert_eq!(palette.danger, colors.error, "{name}");
        }
    }

    #[test]
    fn test_size_scale_is_ordered() {
        let text_scale = [TEXT_XS, TEXT_SM, TEXT_MD, TEXT_LG];
        assert!(text_scale.windows(2).all(|w| w[0] < w[1]));

        let space_scale = [SPACE_1, SPACE_2, SPACE_3, SPACE_4];
        assert!(space_scale.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn test_apply_code_metrics_resizes_existing_editor() {
        let mut editor = CodeEditor::new("let value = 42;", "rs");
        for size in [24.0, 12.0, 18.0] {
            apply_code_metrics(&mut editor, size, CODE_LINE_HEIGHT / CODE_FONT_SIZE);
            assert_eq!(editor.font_size(), size);
            assert_eq!(editor.line_height(), size * 1.5);
            assert!(editor.char_width().is_finite() && editor.char_width() > 0.0);
        }
    }

    #[test]
    fn test_apply_code_metrics_sets_font_and_line_height() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut editor = CodeEditor::new("fn main() {}", "rs");
        apply_code_metrics(
            &mut editor,
            CODE_FONT_SIZE,
            CODE_LINE_HEIGHT / CODE_FONT_SIZE,
        );

        assert!((editor.font_size() - CODE_FONT_SIZE).abs() < f32::EPSILON);
        assert!((editor.line_height() - CODE_LINE_HEIGHT).abs() < f32::EPSILON);
        // Keep at least the 20/14 ratio the editor used to derive on its own.
        assert!(editor.line_height() >= editor.font_size() * 1.4);
        Ok(())
    }
}
