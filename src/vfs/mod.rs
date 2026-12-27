//! The filesystem a workspace lives on, local or over SSH.
//!
//! The file tree, tabs, saving and the fuzzy finder go through
//! [`Filesystem`] instead of calling `std::fs`, so one code path serves both
//! a local folder ([`LocalFs`]) and a folder on a remote host ([`RemoteFs`]).
//!
//! Every method blocks, and a remote one takes at least a network round
//! trip, so callers run them with `tokio::task::spawn_blocking` from an
//! `iced::Task`, never on the UI thread.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

mod local;
#[cfg(test)]
pub mod mock;
mod remote;

pub use local::LocalFs;
pub use remote::RemoteFs;

/// One entry of a directory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntry {
    /// Full path of the entry.
    pub path: PathBuf,
    /// The entry's file name.
    pub name: String,
    /// Whether the entry is a directory (following symlinks).
    pub is_dir: bool,
}

/// File operations a workspace needs, implemented for each place a
/// workspace can live.
pub trait Filesystem: std::fmt::Debug + Send + Sync {
    /// Lists `path`, folders first, then by name ignoring case.
    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>>;

    /// Reads the whole file at `path`.
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;

    /// Replaces the file at `path` with `contents` so that a failure part way
    /// leaves the old contents in place, keeping the file's permissions.
    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()>;

    /// Renames `from` to `to`, failing with [`io::ErrorKind::AlreadyExists`]
    /// rather than replacing something already at `to`.
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;

    /// Deletes `path` for good; a directory is removed with its contents.
    fn remove(&self, path: &Path, is_dir: bool) -> io::Result<()>;

    /// Creates the directory `path`. Its parent must exist.
    fn create_dir(&self, path: &Path) -> io::Result<()>;

    /// Creates an empty file at `path`, failing with
    /// [`io::ErrorKind::AlreadyExists`] if something is there.
    fn create_file(&self, path: &Path) -> io::Result<()>;

    /// Whether anything exists at `path`.
    fn exists(&self, path: &Path) -> io::Result<bool>;

    fn modified(&self, _path: &Path) -> io::Result<Option<SystemTime>> {
        Ok(None)
    }

    /// Whether this filesystem is on another machine.
    fn is_remote(&self) -> bool {
        false
    }

    /// Reads `path` as UTF-8 text.
    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        String::from_utf8(self.read(path)?)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not valid UTF-8"))
    }

    /// Every file under `root` for the fuzzy finder, skipping hidden entries
    /// and [`IGNORED_DIRS`](crate::features::file_tree::IGNORED_DIRS).
    ///
    /// The default walks with [`Filesystem::read_dir`]; a remote
    /// filesystem overrides it to do the walk in one call.
    fn walk_files(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        let mut files = Vec::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = self.read_dir(&dir) else {
                continue;
            };
            for entry in entries {
                if is_skipped_when_walking(&entry.name) {
                    continue;
                }
                if entry.is_dir {
                    pending.push(entry.path);
                } else {
                    files.push(entry.path);
                }
            }
        }
        files.sort();
        Ok(files)
    }
}

/// A filesystem shared between the app and its background tasks.
pub type SharedFs = Arc<dyn Filesystem>;

/// The local disk as a [`SharedFs`].
pub fn local() -> SharedFs {
    Arc::new(LocalFs)
}

pub async fn blocking<T, F>(fs: SharedFs, op: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&dyn Filesystem) -> io::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || op(fs.as_ref()))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Whether the fuzzy finder's walk skips an entry named `name`.
pub(crate) fn is_skipped_when_walking(name: &str) -> bool {
    name.starts_with('.') || crate::features::file_tree::IGNORED_DIRS.contains(&name)
}

/// Sorts a listing the way the file tree shows it: folders first, then by
/// name ignoring case.
pub(crate) fn sort_entries(entries: &mut [DirEntry]) {
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

#[cfg(test)]
mod tests {
    use super::mock::MockFs;
    use super::*;

    #[test]
    fn test_sort_entries_puts_folders_first_then_ignores_case() {
        let entry = |name: &str, is_dir| DirEntry {
            path: PathBuf::from(name),
            name: name.to_string(),
            is_dir,
        };
        let mut entries = vec![
            entry("b.rs", false),
            entry("Zed", true),
            entry("A.rs", false),
            entry("apps", true),
        ];
        sort_entries(&mut entries);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["apps", "Zed", "A.rs", "b.rs"]);
    }

    #[test]
    fn test_walk_files_skips_hidden_and_ignored_folders() -> io::Result<()> {
        let fs = MockFs::new();
        fs.add_file("/w/src/main.rs", "");
        fs.add_file("/w/README.md", "");
        fs.add_file("/w/.git/config", "");
        fs.add_file("/w/target/debug/pinel", "");
        fs.add_file("/w/.env", "");

        let files = fs.walk_files(Path::new("/w"))?;

        assert_eq!(
            files,
            [
                PathBuf::from("/w/README.md"),
                PathBuf::from("/w/src/main.rs")
            ]
        );
        Ok(())
    }

    #[tokio::test]
    async fn test_blocking_runs_the_operation_and_reports_errors() {
        let fs = Arc::new(MockFs::new());
        fs.add_file("/w/a.txt", "hi");

        let read = blocking(fs.clone(), |fs| fs.read_to_string(Path::new("/w/a.txt"))).await;
        let missing = blocking(fs, |fs| fs.read(Path::new("/w/none"))).await;

        assert_eq!(read, Ok("hi".to_string()));
        assert!(missing.is_err());
    }

    #[test]
    fn test_read_to_string_rejects_invalid_utf8() {
        let fs = MockFs::new();
        fs.add_file("/w/bin", vec![0xff, 0xfe]);

        let error = fs.read_to_string(Path::new("/w/bin")).err();

        assert_eq!(error.map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
    }
}
