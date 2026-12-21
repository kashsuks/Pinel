//! Remembers the remote hosts the user has connected to, and the folders
//! opened on each, most recent first, for the connect picker and the welcome
//! screen
//!
//! Like `recent_folders.rs`, this is app-managed bookkeeping in its own JSON
//! file rather than in the lua preferences

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::theme_manager::get_config_dir;

pub const MAX_RECENT_HOSTS: usize = 10;
pub const MAX_RECENT_FOLDERS_PER_HOST: usize = 10;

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

/// records `folder` as the latest folder opened on `target`, moving
/// the host to the front too
pub fn push_folder(remotes: &mut Vec<RecentRemote>, target: &str, folder: &Path) {
    push_host(remotes, target);
    if let Some(remote) = remotes.first_mut() {
        remote.folders.retain(|f| f != folder);
        remote.folders.insert(0, folder.to_path_buf());
        remote.folders.truncate(MAX_RECENT_FOLDERS_PER_HOST);
    }
}

pub fn folders_for<'a>(remotes: &'a [RecentRemote], target: &str) -> &'a [PathBuf] {
    remotes
        .iter()
        .find(|r| r.target == target)
        .map(|r| r.folders.as_slice())
        .unwrap_or(&[])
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

    #[test]
    fn test_push_folder_dedupes_and_caps_folders() {
        let mut remotes = Vec::new();
        for i in 0..=MAX_RECENT_FOLDERS_PER_HOST {
            push_folder(&mut remotes, "h", Path::new(&format!("/f{i}")));
        }
        push_folder(&mut remotes, "h", Path::new("/f5"));

        let folders = folders_for(&remotes, "h");
        assert_eq!(folders.len(), MAX_RECENT_FOLDERS_PER_HOST);
        assert_eq!(folders[0], PathBuf::from("/f5"));
        assert_eq!(
            folders.iter().filter(|f| f.as_path() == Path::new("/f5")).count(),
            1
        );
    }

    #[test]
    fn test_folders_for_unknown_host_is_empty() {
        assert!(folders_for(&[], "nobody").is_empty());
    }
}
