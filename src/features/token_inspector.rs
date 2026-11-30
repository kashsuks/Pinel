//! "Inspect Token": which syntax scopes the text under the cursor has, and
//! which `syntax.*` theme token colours it, so theme authors know what to
//! change.

use std::str::FromStr;

use iced::Color;
use once_cell::sync::Lazy;
use syntect::{
    highlighting::ScopeSelectors,
    parsing::{ParseState, ScopeStack, SyntaxSet},
};

use crate::theme::{SyntaxColors, SCOPE_RULES};

/// The default grammars, loaded once.
static SYNTAX_SET: Lazy<SyntaxSet> = Lazy::new(SyntaxSet::load_defaults_newlines);

/// What colours one position in a file.
#[derive(Debug, Clone, PartialEq)]
pub struct TokenInspection {
    /// Scope stack at the position, outermost first.
    pub scopes: Vec<String>,
    /// The `syntax.*` token that colours it.
    pub token: &'static str,
    /// The selector of the rule that matched, or `None` if none did (the
    /// text then has `syntax.foreground`).
    pub selector: Option<&'static str>,
    /// The colour.
    pub color: Color,
}

/// Inspects `text` (a file with extension `extension`) at 0-based `line`
/// and character `column`, using `syntax` for colours.
pub fn inspect(
    text: &str,
    extension: &str,
    line: usize,
    column: usize,
    syntax: &SyntaxColors,
) -> TokenInspection {
    let set = &*SYNTAX_SET;
    let grammar = set
        .find_syntax_by_extension(extension)
        .unwrap_or_else(|| set.find_syntax_plain_text());
    let mut state = ParseState::new(grammar);
    let mut stack = ScopeStack::new();

    for (index, source_line) in text.split_inclusive('\n').enumerate() {
        let Ok(ops) = state.parse_line(source_line, set) else {
            break;
        };
        if index < line {
            for (_, op) in &ops {
                let _ = stack.apply(op);
            }
            continue;
        }
        // On the cursor's line, apply what happens up to the cursor.
        let byte = source_line
            .char_indices()
            .nth(column)
            .map(|(b, _)| b)
            .unwrap_or(source_line.len());
        for (at, op) in &ops {
            if *at > byte {
                break;
            }
            let _ = stack.apply(op);
        }
        break;
    }

    // syntect picks the best-scoring rule; later rules win ties.
    let best = SCOPE_RULES
        .iter()
        .filter_map(|rule| {
            let selectors = ScopeSelectors::from_str(rule.selector).ok()?;
            selectors.does_match(stack.as_slice()).map(|power| (power.0, rule))
        })
        .fold(
            None,
            |best: Option<(f64, &crate::theme::ScopeRule)>, (power, rule)| match best {
                Some((top, _)) if top > power => best,
                _ => Some((power, rule)),
            },
        );

    let (token, selector) = match best {
        Some((_, rule)) => (rule.token, Some(rule.selector)),
        None => ("syntax.foreground", None),
    };
    TokenInspection {
        scopes: stack.as_slice().iter().map(|s| s.build_string()).collect(),
        token,
        selector,
        color: syntax.by_token(token).unwrap_or(syntax.foreground),
    }
}

/// `#rrggbb` for `color`.
pub fn hex(color: Color) -> String {
    let c = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", c(color.r), c(color.g), c(color.b))
}

impl TokenInspection {
    /// A short report for a toast.
    pub fn describe(&self) -> String {
        let scopes = if self.scopes.is_empty() {
            "(none)".to_string()
        } else {
            self.scopes.join(" › ")
        };
        format!("{}  {}\nScopes: {scopes}", self.token, hex(self.color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::builtin_theme;

    #[test]
    fn test_inspect_rust_keyword_string_and_comment() {
        let syntax = builtin_theme("Nord").syntax;
        let text = "fn main() {\n    let s = \"hi\"; // note\n}\n";
        let keyword = inspect(text, "rs", 1, 5, &syntax);
        assert_eq!(keyword.token, "syntax.keyword", "{keyword:?}");
        assert_eq!(keyword.color, syntax.keyword);
        assert!(keyword.scopes.iter().any(|s| s.starts_with("source.rust")));

        let string = inspect(text, "rs", 1, 13, &syntax);
        assert_eq!(string.token, "syntax.string", "{string:?}");

        let comment = inspect(text, "rs", 1, 21, &syntax);
        assert_eq!(comment.token, "syntax.comment", "{comment:?}");
    }

    #[test]
    fn test_inspect_plain_text_is_foreground() {
        let syntax = builtin_theme("Nord").syntax;
        let result = inspect("just words", "zzz-unknown", 0, 3, &syntax);
        assert_eq!(result.token, "syntax.foreground");
        assert_eq!(result.selector, None);
        assert_eq!(result.color, syntax.foreground);
    }

    #[test]
    fn test_inspect_out_of_range_position_does_not_panic() {
        let syntax = builtin_theme("Nord").syntax;
        let _ = inspect("fn x() {}", "rs", 40, 400, &syntax);
        let _ = inspect("", "rs", 0, 0, &syntax);
    }

    #[test]
    fn test_inspect_matches_rendered_syntax_colors() -> Result<(), Box<dyn std::error::Error>> {
        use syntect::easy::HighlightLines;
        for name in crate::theme::BUILTIN_THEMES {
            let theme = builtin_theme(name);
            for (ext, text) in [
                (
                    "rs",
                    "/* comment\nstill comment */ fn café() { let s = \"héllo\"; }\n",
                ),
                (
                    "py",
                    "def f():\n    s = \"\"\"hello\nworld\"\"\" # comment\n",
                ),
                (
                    "md",
                    "# Heading\n**bold** and *italic* [link](https://example.com)\n",
                ),
            ] {
                let grammar = SYNTAX_SET.find_syntax_by_extension(ext).ok_or("missing grammar")?;
                let mut editor = iced_code_editor::CodeEditor::new(text, ext);
                crate::theme::apply_editor_theme(&mut editor, &theme);
                let canvas_theme = editor.syntax_theme().ok_or("canvas theme not applied")?;
                let mut highlighter = HighlightLines::new(grammar, canvas_theme);
                for (line, source) in text.split_inclusive('\n').enumerate() {
                    let spans = highlighter.highlight_line(source, &SYNTAX_SET)?;
                    let mut column = 0;
                    for (style, span) in spans {
                        for ch in span.chars() {
                            if ch != '\n' {
                                let result = inspect(text, ext, line, column, &theme.syntax);
                                assert_eq!(
                                    hex(result.color),
                                    format!(
                                        "#{:02x}{:02x}{:02x}",
                                        style.foreground.r, style.foreground.g, style.foreground.b
                                    ),
                                    "{name} {ext} {line}:{column} {result:?}"
                                );
                            }
                            column += 1;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn test_describe_mentions_token_and_colour() {
        let inspection = TokenInspection {
            scopes: vec!["source.rust".into(), "keyword.control.rust".into()],
            token: "syntax.keyword",
            selector: Some("keyword"),
            color: Color::from_rgb8(0xcb, 0xa6, 0xf7),
        };
        assert_eq!(
            inspection.describe(),
            "syntax.keyword  #cba6f7\nScopes: source.rust › keyword.control.rust"
        );
    }
}
