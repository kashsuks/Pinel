//! Remembers the remote hosts the user has connected to, and the folders
//! opened on each, most recent first, for the connect picker and the welcome
//! screen
//!
//! Like `recent_folders.rs`, this is app-managed bookkeeping in its own JSON
//! file rather than in the lua preferences

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::theme_manager::get_config_dir;

pub const MAX_RECENT_HOSTS: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentRemote {
    pub target: String,
    #[serde(default)]
    pub folders: Vec<PathBuf>,
}

fn recent_remote_path() -> PathBuf {
    get_config_dir().join("recent_remotes.json")
}

/// loads the saved list, most recent comes first
///
/// any missing or malformed file gives an empty list
pub fn load() -> Vec<RecentRemote> {
    fs::read_to_string(recent_remote_path())
        .ok()
        .and_then(|content| serde_json::from_str(&content).ok())
        .unwrap_or_default()
}

pub fn save(remotes: &[RecentRemote]) -> std::io::Result<()> {
    fs::create_dir_all(get_config_dir())?;
    let json = serde_json::to_string_pretty(remotes).map_err(std::io::Error::other)?;
    crate::fs_util::write_atomic(&recent_remote_path(), json)
}

/// moves `target` to the front, keeping its folder and trims the list
pub fn push_host(remotes: &mut Vec<RecentRemote>, target: &str) {
    let existing = remotes.iter().position(|r| r.target == target).map(|i| remotes.remove(i));
    remotes.insert(
        0,
        existing.unwrap_or_else(|| RecentRemote {
            target: target.to_string(),
            folders: Vec::new(),
        }),
    );
    remotes.truncate(MAX_RECENT_HOSTS);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_push_host_moves_an_existing_host_to_the_front_with_its_folders() {
        let mut remotes = vec![RecentRemote {
            target: "a".to_string(),
            folders: vec![PathBuf::from("/srv")],
        }];
        push_host(&mut remotes, "b");

        push_host(&mut remotes, "a");

        assert_eq!(remotes[0].target, "a");
        assert_eq!(remotes[0].folders, [PathBuf::from("/srv")]);
        assert_eq!(remotes.len(), 2);
    }

    #[test]
    fn test_push_host_caps_the_list() {
        let mut remotes = Vec::new();
        for i in 0..=MAX_RECENT_HOSTS {
            push_host(&mut remotes, &format!("host{i}"));
        }
        assert_eq!(remotes.len(), MAX_RECENT_HOSTS);
        assert_eq!(remotes[0].target, format!("host{MAX_RECENT_HOSTS}"));
    }
}
