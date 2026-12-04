//! Opens web links in the user's default browser

/// Prefixes [`open_web_link`] hands to the OS. Anything else (`file:`,
/// `javascript:`, custom app schemes) is refused so a clicked link can't
/// launch local programs.
const WEB_LINK_PREFIXES: [&str; 3] = ["https://", "http://", "mailto:"];

pub fn open_https_url(url: &str) -> bool {
    if !url.starts_with("https://") {
        return false;
    }
    spawn_opener(url)
}

/// Opens an `https://`, `http://` or `mailto:` link
pub fn open_web_link(url: &str) -> bool {
    if !is_web_link(url) {
        return false;
    }
    spawn_opener(url)
}

/// Whether `url` starts with one of [`WEB_LINK_PREFIXES`], ignoring case.
pub fn is_web_link(url: &str) -> bool {
    WEB_LINK_PREFIXES.iter().any(|prefix| {
        url.get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    })
}

fn spawn_opener(url: &str) -> bool {
    #[cfg(target_os = "macos")]
    let spawned = std::process::Command::new("open").arg(url).spawn();
    #[cfg(target_os = "windows")]
    let spawned = std::process::Command::new("rundll32")
        .arg("url.dll,FileProtocolHandler")
        .arg(url)
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let spawned = std::process::Command::new("xdg-open").arg(url).spawn();
    spawned.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_https_url_refuses_non_https() {
        assert!(!open_https_url("file:///etc/passwd"));
        assert!(!open_https_url("http://example.com"));
    }

    #[test]
    fn test_is_web_link_web_schemes_any_case() {
        assert!(is_web_link("https://hackclub.com"));
        assert!(is_web_link("http://localhost:3000"));
        assert!(is_web_link("mailto:team@example.com"));
        assert!(is_web_link("HTTPS://hackclub.com"));
    }

    #[test]
    fn test_is_web_link_other_schemes_are_refused() {
        assert!(!is_web_link("file:///etc/passwd"));
        assert!(!is_web_link("javascript:alert(1)"));
        assert!(!is_web_link("https:/missing-slash"));
        assert!(!is_web_link("docs/setup.md"));
        assert!(!is_web_link(""));
    }

    #[test]
    fn test_open_web_link_refuses_non_web_schemes() {
        assert!(!open_web_link("file:///etc/passwd"));
        assert!(!open_web_link("vscode://file/etc/passwd"));
    }
}
