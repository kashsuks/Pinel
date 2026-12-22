use std::path::{Path, PathBuf};

use crate::config::recent_remotes::RecentRemote;
use crate::ssh::session::SshSession;
use crate::vfs::DirEntry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Connecting,
    Connected,
    Disconnected(String),
}

#[derive(Debug)]
pub struct RemoteWorkspace {
    pub target: String,
    pub state: ConnectionState,
    pub session: Option<SshSession>,
    pub home: Option<PathBuf>,
    pub pending_folder: Option<PathBuf>,
    health_check_in_flight: bool,
}

impl RemoteWorkspace {
    pub fn connecting(target: String, pending_folder: Option<PathBuf>) -> Self {
        Self {
            target,
            state: ConnectionState::Connecting,
            session: None,
            home: None,
            pending_folder,
            health_check_in_flight: false,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.state == ConnectionState::Connected
    }

    pub fn start_health_check(&mut self) -> Option<SshSession> {
        if !self.is_connected() || self.health_check_in_flight {
            return None;
        }
        let session = self.session.clone()?;
        self.health_check_in_flight = true;
        Some(session)
    }

    pub fn finish_health_check(&mut self, result: Result<(), String>) -> bool {
        self.health_check_in_flight = false;
        match result {
            Err(reason) if self.is_connected() => {
                self.mark_disconnected(reason);
                true
            },
            _ => false,
        }
    }

    pub fn mark_disconnected(&mut self, reason: String) {
        self.state = ConnectionState::Disconnected(reason);
        self.session = None;
    }

    pub fn begin_reconnect(&mut self) -> Option<String> {
        if self.state == ConnectionState::Connecting {
            return None;
        }
        self.state = ConnectionState::Connecting;
        self.session = None;
        self.health_check_in_flight = false;
        Some(self.target.clone())
    }

    pub fn finish_reconnect(&mut self, result: Result<SshSession, String>) -> Option<SshSession> {
        match result {
            Ok(session) => {
                self.state = ConnectionState::Connected;
                self.session = Some(session.clone());
                Some(session)
            },
            Err(reason) => {
                self.state = ConnectionState::Disconnected(reason);
                None
            },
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
    OpenFolder(String),
    Complete(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub detail: String,
    pub action: PickerAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerStep {
    Host,
    Folder,
}

#[derive(Debug)]
pub struct RemotePicker {
    pub open: bool,
    pub step: PickerStep,
    pub input: String,
    pub suggestions: Vec<Suggestion>,
    pub selected: usize,
    pub input_id: iced::widget::Id,
    config_hosts: Vec<String>,
    recent_folders: Vec<PathBuf>,
    home: PathBuf,
    listing: Option<(PathBuf, Vec<DirEntry>)>,
    requested: Option<PathBuf>,
}

impl Default for RemotePicker {
    fn default() -> Self {
        Self {
            open: false,
            step: PickerStep::Host,
            input: String::new(),
            suggestions: Vec::new(),
            selected: 0,
            input_id: iced::widget::Id::unique(),
            config_hosts: Vec::new(),
            recent_folders: Vec::new(),
            home: PathBuf::from("/"),
            listing: None,
            requested: None,
        }
    }
}

impl RemotePicker {
    pub fn open_hosts(&mut self, config_hosts: Vec<String>, recent: &[RecentRemote]) {
        self.open = true;
        self.step = PickerStep::Host;
        self.config_hosts = config_hosts;
        self.set_input(String::new(), recent);
    }

    pub fn open_folders(&mut self, home: PathBuf, recent_folders: Vec<PathBuf>) {
        self.open = true;
        self.step = PickerStep::Folder;
        self.recent_folders = recent_folders;
        self.listing = None;
        self.requested = None;
        let start = format!("{}/", home.to_string_lossy().trim_end_matches('/'));
        self.home = home;
        self.set_input(start, &[]);
    }

    pub fn set_input(&mut self, input: String, recent: &[RecentRemote]) {
        self.input = input;
        self.refresh_suggestions(recent);
    }

    fn refresh_suggestions(&mut self, recent: &[RecentRemote]) {
        self.suggestions = match self.step {
            PickerStep::Host => host_suggestions(&self.input, &self.config_hosts, recent),
            PickerStep::Folder => folder_suggestions(
                &self.input,
                &self.home,
                self.listing.as_ref(),
                &self.recent_folders,
            ),
        };
        self.selected = 0;
    }

    pub fn take_listing_request(&mut self) -> Option<PathBuf> {
        if !self.open || self.step != PickerStep::Folder {
            return None;
        }
        let (dir, _) = split_folder_input(&self.input);
        let dir = expand_remote_path(&dir, &self.home);
        let listed = self.listing.as_ref().is_some_and(|(listed, _)| *listed == dir);
        if listed || self.requested.as_ref() == Some(&dir) {
            return None;
        }
        self.requested = Some(dir.clone());
        Some(dir)
    }

    pub fn apply_listing(&mut self, dir: PathBuf, entries: Vec<DirEntry>) {
        if self.requested.as_ref() != Some(&dir) {
            return;
        }
        self.listing = Some((dir, entries));
        self.refresh_suggestions(&[]);
    }

    pub fn close(&mut self) {
        self.open = false;
        self.input.clear();
        self.suggestions.clear();
        self.selected = 0;
        self.listing = None;
        self.requested = None;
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

pub fn split_folder_input(input: &str) -> (String, String) {
    match input.rsplit_once('/') {
        Some((dir, prefix)) => (format!("{dir}/"), prefix.to_string()),
        None => (String::new(), input.to_string()),
    }
}

pub fn folder_suggestions(
    input: &str,
    home: &Path,
    listing: Option<&(PathBuf, Vec<DirEntry>)>,
    recent_folders: &[PathBuf],
) -> Vec<Suggestion> {
    let mut rows = Vec::new();
    let typed = input.trim();
    if !typed.is_empty() {
        rows.push(Suggestion {
            label: format!("Open {typed}"),
            detail: String::new(),
            action: PickerAction::OpenFolder(typed.to_string()),
        });
    }

    let (dir, prefix) = split_folder_input(typed);
    let wanted = expand_remote_path(&dir, home);
    if let Some((_, entries)) = listing.filter(|(listed, _)| *listed == wanted) {
        let prefix_lower = prefix.to_lowercase();
        let show_hidden = prefix.starts_with('.');
        for entry in entries.iter().filter(|e| e.is_dir) {
            if entry.name.starts_with('.') && !show_hidden {
                continue;
            }
            if !entry.name.to_lowercase().starts_with(&prefix_lower) {
                continue;
            }
            rows.push(Suggestion {
                label: format!("{}/", entry.name),
                detail: "Folder".to_string(),
                action: PickerAction::Complete(format!("{dir}{}/", entry.name)),
            });
        }
    }

    let lower = typed.to_lowercase();
    for folder in recent_folders {
        let shown = folder.to_string_lossy();
        if shown.to_lowercase().contains(&lower) {
            rows.push(Suggestion {
                label: shown.to_string(),
                detail: "Recent".to_string(),
                action: PickerAction::OpenFolder(shown.to_string()),
            });
        }
    }
    rows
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

pub fn describe(target: &str, name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{name} — {target}"),
        None => target.to_string(),
    }
}

pub fn expand_remote_path(input: &str, home: &Path) -> PathBuf {
    let input = input.trim();
    if input == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = input.strip_prefix("~/") {
        return home.join(rest);
    }
    if input.starts_with('/') {
        return PathBuf::from(input);
    }
    home.join(input)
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

    fn connected_without_session() -> RemoteWorkspace {
        let mut workspace = RemoteWorkspace::connecting("me@box".into(), None);
        workspace.state = ConnectionState::Connected;
        workspace
    }

    #[test]
    fn test_finish_health_check_failure_marks_disconnected_once() {
        let mut workspace = connected_without_session();

        assert!(workspace.finish_health_check(Err("Broken pipe".into())));
        assert_eq!(
            workspace.state,
            ConnectionState::Disconnected("Broken pipe".into())
        );
        assert!(
            !workspace.finish_health_check(Err("again".into())),
            "already disconnected"
        );
    }

    #[test]
    fn test_finish_health_check_success_keeps_connected() {
        let mut workspace = connected_without_session();

        assert!(!workspace.finish_health_check(Ok(())));
        assert!(workspace.is_connected());
    }

    #[test]
    fn test_start_health_check_needs_a_live_session() {
        let mut workspace = connected_without_session();
        assert!(
            workspace.start_health_check().is_none(),
            "no session to check"
        );

        workspace.mark_disconnected("gone".into());
        assert!(workspace.start_health_check().is_none());
    }

    #[test]
    fn test_reconnect_runs_once_and_failure_stays_disconnected() {
        let mut workspace = connected_without_session();
        workspace.mark_disconnected("gone".into());

        assert_eq!(workspace.begin_reconnect(), Some("me@box".into()));
        assert_eq!(workspace.begin_reconnect(), None, "already reconnecting");
        assert!(workspace.finish_reconnect(Err("timed out".into())).is_none());
        assert_eq!(
            workspace.state,
            ConnectionState::Disconnected("timed out".into())
        );
        assert_eq!(workspace.begin_reconnect(), Some("me@box".into()));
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

    #[test]
    fn test_expand_remote_path_handles_home_and_relative() {
        let home = Path::new("/home/me");
        assert_eq!(expand_remote_path("~", home), PathBuf::from("/home/me"));
        assert_eq!(
            expand_remote_path("~/src", home),
            PathBuf::from("/home/me/src")
        );
        assert_eq!(
            expand_remote_path("src", home),
            PathBuf::from("/home/me/src")
        );
        assert_eq!(expand_remote_path(" /srv ", home), PathBuf::from("/srv"));
    }

    #[test]
    fn test_describe_adds_the_host() {
        assert_eq!(describe("me@box", Some("main.rs")), "main.rs — me@box");
        assert_eq!(describe("me@box", None), "me@box");
    }

    fn dir(path: &str) -> DirEntry {
        DirEntry {
            path: PathBuf::from(path),
            name: Path::new(path).file_name().unwrap_or_default().to_string_lossy().into_owned(),
            is_dir: true,
        }
    }

    #[test]
    fn test_split_folder_input_separates_the_last_name() {
        assert_eq!(
            split_folder_input("/home/me/sr"),
            ("/home/me/".into(), "sr".into())
        );
        assert_eq!(
            split_folder_input("/home/me/"),
            ("/home/me/".into(), String::new())
        );
        assert_eq!(split_folder_input("src"), (String::new(), "src".into()));
    }

    #[test]
    fn test_folder_suggestions_completes_from_the_listing() {
        let listing = (
            PathBuf::from("/home/me"),
            vec![
                dir("/home/me/src"),
                dir("/home/me/Scratch"),
                dir("/home/me/.cache"),
                dir("/home/me/docs"),
            ],
        );

        let rows = folder_suggestions("/home/me/s", Path::new("/home/me"), Some(&listing), &[]);

        assert_eq!(
            rows[0].action,
            PickerAction::OpenFolder("/home/me/s".into())
        );
        let completions: Vec<_> = rows[1..].iter().map(|r| r.action.clone()).collect();
        assert_eq!(
            completions,
            [
                PickerAction::Complete("/home/me/src/".into()),
                PickerAction::Complete("/home/me/Scratch/".into())
            ]
        );
    }

    #[test]
    fn test_folder_suggestions_ignores_a_listing_for_another_folder() {
        let listing = (PathBuf::from("/srv"), vec![dir("/srv/app")]);

        let rows = folder_suggestions("/home/me/", Path::new("/home/me"), Some(&listing), &[]);

        assert_eq!(rows.len(), 1, "only the Open row");
    }

    #[test]
    fn test_folder_suggestions_offers_recent_folders() {
        let recent = [PathBuf::from("/srv/app"), PathBuf::from("/home/me/pinel")];

        let rows = folder_suggestions("pin", Path::new("/home/me"), None, &recent);

        assert_eq!(
            rows.last().map(|r| r.action.clone()),
            Some(PickerAction::OpenFolder("/home/me/pinel".into()))
        );
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn test_picker_requests_each_folder_listing_once() {
        let mut picker = RemotePicker::default();
        picker.open_folders(PathBuf::from("/home/me"), Vec::new());

        assert_eq!(
            picker.take_listing_request(),
            Some(PathBuf::from("/home/me"))
        );
        assert_eq!(picker.take_listing_request(), None);

        picker.apply_listing(PathBuf::from("/home/me"), vec![dir("/home/me/src")]);
        assert!(picker.suggestions.iter().any(|s| s.label == "src/"));

        picker.set_input("/home/me/src/".into(), &[]);
        assert_eq!(
            picker.take_listing_request(),
            Some(PathBuf::from("/home/me/src"))
        );
    }

    #[test]
    fn test_picker_drops_a_stale_listing() {
        let mut picker = RemotePicker::default();
        picker.open_folders(PathBuf::from("/home/me"), Vec::new());
        let _ = picker.take_listing_request();

        picker.apply_listing(PathBuf::from("/elsewhere"), vec![dir("/elsewhere/x")]);

        assert!(!picker.suggestions.iter().any(|s| s.label == "x/"));
    }
}
