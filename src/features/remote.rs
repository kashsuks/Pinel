use crate::config::recent_remotes::RecentRemote;
use crate::ssh::session::SshSession;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
}

#[derive(Debug)]
pub struct RemoteWorkspace {
    pub target: String,
    pub state: ConnectionState,
    pub session: Option<SshSession>,
}

impl RemoteWorkspace {
    pub fn connecting(target: String) -> Self {
        Self {
            target,
            state: ConnectionState::Connecting,
            session: None,
        }
    }
}

pub async fn connect(target: String) -> Result<SshSession, String> {
    tokio::task::spawn_blocking(move || SshSession::connect(&target))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}

pub fn normalize_target(input: &str) -> String {
    let input = input.trim();
    if input.contains("://") {
        return input.to_string();
    }
    let host_part = input.rsplit_once('@').map_or(input, |(_, host)| host);
    if let Some((host, port)) = host_part.rsplit_once(':') {
        let plain_host = !host.is_empty() && !host.contains([':', '[', ']']);
        if plain_host && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return format!("ssh://{input}");
        }
    }
    input.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerAction {
    Connect(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub detail: String,
    pub action: PickerAction,
}

#[derive(Debug)]
pub struct RemotePicker {
    pub open: bool,
    pub input: String,
    pub suggestions: Vec<Suggestion>,
    pub selected: usize,
    pub input_id: iced::widget::Id,
    config_hosts: Vec<String>,
}

impl Default for RemotePicker {
    fn default() -> Self {
        Self {
            open: false,
            input: String::new(),
            suggestions: Vec::new(),
            selected: 0,
            input_id: iced::widget::Id::unique(),
            config_hosts: Vec::new(),
        }
    }
}

impl RemotePicker {
    pub fn open_hosts(&mut self, config_hosts: Vec<String>, recent: &[RecentRemote]) {
        self.open = true;
        self.config_hosts = config_hosts;
        self.set_input(String::new(), recent);
    }

    pub fn set_input(&mut self, input: String, recent: &[RecentRemote]) {
        self.suggestions = host_suggestions(&input, &self.config_hosts, recent);
        self.input = input;
        self.selected = 0;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.input.clear();
        self.suggestions.clear();
        self.selected = 0;
    }

    pub fn navigate(&mut self, delta: i32) {
        let count = self.suggestions.len();
        if count > 0 {
            self.selected = (self.selected as i32 + delta).rem_euclid(count as i32) as usize;
        }
    }

    pub fn selected_action(&self) -> Option<PickerAction> {
        self.suggestions.get(self.selected).map(|s| s.action.clone())
    }
}

pub fn host_suggestions(
    input: &str,
    config_hosts: &[String],
    recent: &[RecentRemote],
) -> Vec<Suggestion> {
    let query = input.trim();
    let lower = query.to_lowercase();
    let matches = |host: &str| host.to_lowercase().contains(&lower);

    let mut rows: Vec<Suggestion> = Vec::new();
    let push = |rows: &mut Vec<Suggestion>, host: &str, detail: &str| {
        if !rows.iter().any(|row| row.action == PickerAction::Connect(host.to_string())) {
            rows.push(Suggestion {
                label: host.to_string(),
                detail: detail.to_string(),
                action: PickerAction::Connect(host.to_string()),
            });
        }
    };

    let known = recent.iter().any(|r| r.target == query) || config_hosts.iter().any(|h| h == query);
    if !query.is_empty() && !known {
        push(&mut rows, query, "Connect");
    }
    for remote in recent.iter().filter(|r| matches(&r.target)) {
        push(&mut rows, &remote.target, "Recent");
    }
    for host in config_hosts.iter().filter(|h| matches(h)) {
        push(&mut rows, host, "~/.ssh/config");
    }
    rows
}

pub fn parse_ssh_config_hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let (keyword, rest) = match line.find(|c: char| c.is_whitespace() || c == '=') {
            Some(at) => (
                &line[..at],
                line[at..].trim_start_matches(|c: char| c.is_whitespace() || c == '='),
            ),
            None => continue,
        };
        if !keyword.eq_ignore_ascii_case("host") {
            continue;
        }
        for name in rest.split_whitespace().map(|name| name.trim_matches('"')) {
            let is_pattern = name.contains(['*', '?', '!']);
            if !name.is_empty() && !is_pattern && !hosts.iter().any(|h| h == name) {
                hosts.push(name.to_string());
            }
        }
    }
    hosts
}

pub fn load_ssh_config_hosts() -> Vec<String> {
    let Some(path) = dirs::home_dir().map(|home| home.join(".ssh").join("config")) else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .map(|text| parse_ssh_config_hosts(&text))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn recent(targets: &[&str]) -> Vec<RecentRemote> {
        targets
            .iter()
            .map(|t| RecentRemote {
                target: t.to_string(),
                folders: Vec::new(),
            })
            .collect()
    }

    fn labels(rows: &[Suggestion]) -> Vec<&str> {
        rows.iter().map(|row| row.label.as_str()).collect()
    }

    #[test]
    fn test_parse_ssh_config_hosts_skips_patterns_and_comments() {
        let text = "\
# work machines
Host devbox prod-1
    HostName 10.0.0.5
Host *
    ForwardAgent no
host=gpu  \"quoted\"
Host !bad web-?? devbox
Match host foo
";
        assert_eq!(
            parse_ssh_config_hosts(text),
            ["devbox", "prod-1", "gpu", "quoted"]
        );
    }

    #[test]
    fn test_parse_ssh_config_hosts_empty_file() {
        assert!(parse_ssh_config_hosts("").is_empty());
    }

    #[test]
    fn test_normalize_target_turns_a_port_into_an_ssh_url() {
        assert_eq!(normalize_target("host:2222"), "ssh://host:2222");
        assert_eq!(normalize_target(" me@host:22 "), "ssh://me@host:22");
    }

    #[test]
    fn test_normalize_target_leaves_other_targets_alone() {
        for target in [
            "devbox",
            "me@host",
            "me@[::1]",
            "ssh://me@host:22",
            "host:",
            "a:b",
        ] {
            assert_eq!(normalize_target(target), target);
        }
    }

    #[test]
    fn test_host_suggestions_empty_query_lists_recent_then_config() {
        let rows = host_suggestions("", &["devbox".into(), "pi".into()], &recent(&["pi"]));

        assert_eq!(labels(&rows), ["pi", "devbox"]);
        assert_eq!(rows[0].detail, "Recent");
    }

    #[test]
    fn test_host_suggestions_typed_target_comes_first() {
        let rows = host_suggestions("me@dev", &["devbox".into()], &[]);

        assert_eq!(
            rows.first().map(|r| &r.action),
            Some(&PickerAction::Connect("me@dev".into()))
        );
    }

    #[test]
    fn test_host_suggestions_known_target_is_not_repeated() {
        let rows = host_suggestions("devbox", &["devbox".into()], &recent(&["devbox"]));

        assert_eq!(labels(&rows), ["devbox"]);
    }

    #[test]
    fn test_picker_navigate_wraps() {
        let mut picker = RemotePicker::default();
        picker.open_hosts(vec!["a".into(), "b".into()], &[]);

        picker.navigate(-1);
        assert_eq!(
            picker.selected_action(),
            Some(PickerAction::Connect("b".into()))
        );
        picker.navigate(1);
        assert_eq!(
            picker.selected_action(),
            Some(PickerAction::Connect("a".into()))
        );
    }
}
