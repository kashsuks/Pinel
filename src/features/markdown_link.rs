//! Works out where a link clicked in the Markdown preview should go.

use std::path::{Component, Path, PathBuf};

/// Where a link in the Markdown preview points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewLink {
    /// An `https://`, `http://` or `mailto:` link for the system's handler.
    Web(String),
    /// A file on disk, to open in an editor tab.
    File(PathBuf),
    /// A `#heading` link within the same document.
    Anchor,
    /// An empty link, or a scheme Pinel won't open (`file:`, `javascript:`).
    Unsupported,
}

/// Sorts an `href` clicked in the preview of a file in `source_dir`.
///
/// Relative paths resolve against `source_dir` (the previewed file's
/// folder), the same as on GitHub. A path starting with `/` resolves
/// against `workspace_root` when a folder is open, otherwise it's taken as
/// an absolute path. Any `#fragment` or `?query` is dropped and `%20`-style
/// escapes are decoded, so `My%20Notes.md#setup` opens `My Notes.md`.
/// `source_dir` is expected to be absolute.
pub fn classify(href: &str, source_dir: &Path, workspace_root: Option<&Path>) -> PreviewLink {
    let href = href.trim();
    if href.starts_with('#') {
        return PreviewLink::Anchor;
    }
    if crate::browser::is_web_link(href) {
        return PreviewLink::Web(href.to_string());
    }
    if has_scheme(href) {
        return PreviewLink::Unsupported;
    }

    let path_part = href.split(['#', '?']).next().unwrap_or_default();
    let Some(decoded) = percent_decode(path_part).filter(|path| !path.is_empty()) else {
        return PreviewLink::Unsupported;
    };

    let path = match (decoded.strip_prefix('/'), workspace_root) {
        (Some(rest), Some(root)) => root.join(rest),
        (Some(_), None) => PathBuf::from(&decoded),
        (None, _) => source_dir.join(&decoded),
    };
    PreviewLink::File(normalize(&path))
}

/// Whether `href` starts with a URL scheme such as `file:` or `vscode:`.
/// A single letter before the colon is a Windows drive (`C:`), not a scheme.
fn has_scheme(href: &str) -> bool {
    let Some((scheme, _)) = href.split_once(':') else {
        return false;
    };
    scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Decodes `%XX` escapes. Returns `None` when the result isn't UTF-8.
/// A `%` not followed by two hex digits is kept as written.
fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .filter(|hex| hex.iter().all(u8::is_ascii_hexdigit))
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 3;
            },
            None => {
                out.push(bytes[i]);
                i += 1;
            },
        }
    }
    String::from_utf8(out).ok()
}

/// Drops `.` and folds `..` without touching the disk, so `./a/../b.md`
/// matches the path of a tab already open on `b.md`. Unlike
/// `canonicalize`, this keeps symlinks as written, like the file tree does.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {},
            Component::ParentDir => {
                out.pop();
            },
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        PathBuf::from("/work/notes")
    }

    #[test]
    fn test_classify_web_links_keep_their_url() {
        for url in [
            "https://hackclub.com",
            "http://localhost:3000/a",
            "mailto:hi@example.com",
        ] {
            assert_eq!(
                classify(url, &dir(), None),
                PreviewLink::Web(url.to_string())
            );
        }
    }

    #[test]
    fn test_classify_other_schemes_are_unsupported() {
        for href in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "vscode://file/x",
            "",
        ] {
            assert_eq!(
                classify(href, &dir(), None),
                PreviewLink::Unsupported,
                "{href}"
            );
        }
    }

    #[test]
    fn test_classify_fragment_only_is_anchor() {
        assert_eq!(classify("#setup", &dir(), None), PreviewLink::Anchor);
    }

    #[test]
    fn test_classify_relative_path_resolves_against_source_dir() {
        assert_eq!(
            classify("./docs/setup.md", &dir(), None),
            PreviewLink::File(PathBuf::from("/work/notes/docs/setup.md"))
        );
        assert_eq!(
            classify("../README.md", &dir(), None),
            PreviewLink::File(PathBuf::from("/work/README.md"))
        );
    }

    #[test]
    fn test_classify_path_drops_fragment_and_query() {
        assert_eq!(
            classify("setup.md#install?x=1", &dir(), None),
            PreviewLink::File(PathBuf::from("/work/notes/setup.md"))
        );
        assert_eq!(classify("?x=1", &dir(), None), PreviewLink::Unsupported);
    }

    #[test]
    fn test_classify_path_decodes_escapes() {
        assert_eq!(
            classify("My%20Notes.md", &dir(), None),
            PreviewLink::File(PathBuf::from("/work/notes/My Notes.md"))
        );
        assert_eq!(
            classify("caf%C3%A9.md", &dir(), None),
            PreviewLink::File(PathBuf::from("/work/notes/café.md"))
        );
    }

    #[test]
    fn test_classify_rooted_path_uses_workspace_when_open() {
        let root = PathBuf::from("/work");
        assert_eq!(
            classify("/docs/setup.md", &dir(), Some(&root)),
            PreviewLink::File(PathBuf::from("/work/docs/setup.md"))
        );
        assert_eq!(
            classify("/docs/setup.md", &dir(), None),
            PreviewLink::File(PathBuf::from("/docs/setup.md"))
        );
    }

    #[test]
    fn test_has_scheme_drive_letter_is_not_a_scheme() {
        assert!(!has_scheme("C:/notes/a.md"));
        assert!(!has_scheme("docs/a:b.md"));
        assert!(has_scheme("file:///a"));
    }

    #[test]
    fn test_percent_decode_bad_escapes_are_kept_or_refused() {
        assert_eq!(percent_decode("100%"), Some("100%".to_string()));
        assert_eq!(percent_decode("%zz.md"), Some("%zz.md".to_string()));
        assert_eq!(percent_decode("%+1.md"), Some("%+1.md".to_string()));
        assert_eq!(percent_decode("%FF.md"), None);
    }
}
