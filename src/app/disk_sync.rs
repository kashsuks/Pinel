//! Keeps open tabs in step with their files on disk
//!
//! Each editor tab remembers the modification time its file had when Pinel
//! last read or wrote it. Writes check that time first, so a file changed by
//! `git checkout`, `git pull` or another editor is never silently replaced
//! by a stale buffer

use std::{
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use crate::vfs::{Filesystem, SharedFs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteError {
    ChangedOnDisk,
    Io(String),
}

impl std::fmt::Display for WriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ChangedOnDisk => f.write_str("the file changed on disk"),
            Self::Io(err) => f.write_str(err),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DiskConflict {
    #[default]
    None,
    Asking,
    Deferred, // if the user chose to keep editing
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Overwrite,
    Reload,
    KeepEditing,
}

pub fn modified_or_none(fs: &dyn Filesystem, path: &Path) -> Option<SystemTime> {
    fs.modified(path).ok().flatten()
}

/// Writes `contents` to `path` unless the files modification time not longer
/// matches `expected`, and returns the time the file has after the write
///
/// With `expected` set to `None` there is still a short window between the
/// check and the write
pub fn write_guarded(
    fs: &dyn Filesystem,
    path: &Path,
    contents: &[u8],
    expected: Option<SystemTime>,
) -> Result<Option<SystemTime>, WriteError> {
    if let Some(expected) = expected {
        match fs.modified(path) {
            Ok(Some(now)) if now != expected => return Err(WriteError::ChangedOnDisk),
            Ok(_) => {},
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Err(WriteError::ChangedOnDisk)
            },
            Err(err) => return Err(WriteError::Io(err.to_string())),
        }
    }
    fs.write_atomic(path, contents).map_err(|err| WriteError::Io(err.to_string()))?;
    Ok(modified_or_none(fs, path))
}

/// [`write_guarded`] off the UI thread.
pub async fn write_guarded_on(
    fs: SharedFs,
    path: PathBuf,
    content: String,
    expected: Option<SystemTime>,
) -> Result<Option<SystemTime>, WriteError> {
    tokio::task::spawn_blocking(move || {
        write_guarded(fs.as_ref(), &path, content.as_bytes(), expected)
    })
    .await
    .map_err(|err| WriteError::Io(err.to_string()))?
}

pub async fn read_with_mtime(
    fs: SharedFs,
    path: PathBuf,
) -> (Result<String, String>, Option<SystemTime>) {
    let result = tokio::task::spawn_blocking(move || {
        let mtime = modified_or_none(fs.as_ref(), &path);
        (
            fs.read_to_string(&path).map_err(|err| err.to_string()),
            mtime,
        )
    })
    .await;
    match result {
        Ok(read) => read,
        Err(err) => (Err(err.to_string()), None),
    }
}

pub async fn stat_all(fs: SharedFs, paths: Vec<PathBuf>) -> Vec<(PathBuf, Option<SystemTime>)> {
    tokio::task::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| {
                let mtime = modified_or_none(fs.as_ref(), &path);
                (path, mtime)
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

pub async fn ask_conflict(name: String) -> ConflictChoice {
    const OVERWRITE: &str = "Overwrite";
    const RELOAD: &str = "Reload";
    const KEEP: &str = "Keep Editing";
    let answer = rfd::AsyncMessageDialog::new()
        .set_level(rfd::MessageLevel::Warning)
        .set_title("File changed on disk")
        .set_description(format!(
            "\"{name}\" was changed outside Pinel and you have unsaved edits. \
             Overwrite the file with your version, or reload it and discard your edits?"
        ))
        .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
            OVERWRITE.to_string(),
            RELOAD.to_string(),
            KEEP.to_string(),
        ))
        .show()
        .await;
    match answer {
        rfd::MessageDialogResult::Custom(label) if label == OVERWRITE => ConflictChoice::Overwrite,
        rfd::MessageDialogResult::Yes => ConflictChoice::Overwrite,
        rfd::MessageDialogResult::Custom(label) if label == RELOAD => ConflictChoice::Reload,
        rfd::MessageDialogResult::No => ConflictChoice::Reload,
        _ => ConflictChoice::KeepEditing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::LocalFs;
    use std::time::Duration;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn set_mtime(path: &Path, time: SystemTime) -> io::Result<()> {
        std::fs::OpenOptions::new().write(true).open(path)?.set_modified(time)
    }

    #[test]
    fn test_write_guarded_unstamped_writes_unchecked() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "disk")?;

        let stamp = write_guarded(&LocalFs, &path, b"mine", None);

        assert!(matches!(stamp, Ok(Some(_))));
        assert_eq!(std::fs::read_to_string(&path)?, "mine");
        Ok(())
    }

    #[test]
    fn test_write_guarded_matching_stamp_writes_and_returns_new_stamp() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "disk")?;
        let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        set_mtime(&path, old)?;

        let stamp =
            write_guarded(&LocalFs, &path, b"mine", Some(old)).map_err(|e| e.to_string())?;

        assert_eq!(std::fs::read_to_string(&path)?, "mine");
        assert_ne!(stamp, Some(old));
        assert_eq!(stamp, modified_or_none(&LocalFs, &path));
        Ok(())
    }

    #[test]
    fn test_write_guarded_changed_on_disk_refuses() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "theirs")?;
        let opened = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        set_mtime(&path, opened + Duration::from_secs(60))?;

        let result = write_guarded(&LocalFs, &path, b"mine", Some(opened));

        assert_eq!(result, Err(WriteError::ChangedOnDisk));
        assert_eq!(std::fs::read_to_string(&path)?, "theirs");
        Ok(())
    }

    #[test]
    fn test_write_guarded_deleted_file_refuses() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("gone.txt");
        let opened = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);

        let result = write_guarded(&LocalFs, &path, b"mine", Some(opened));

        assert_eq!(result, Err(WriteError::ChangedOnDisk));
        assert!(!path.exists());
        Ok(())
    }

    #[tokio::test]
    async fn test_read_with_mtime_returns_text_and_stamp() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("a.txt");
        std::fs::write(&path, "hello")?;

        let (text, mtime) = read_with_mtime(crate::vfs::local(), path.clone()).await;

        assert_eq!(text?, "hello");
        assert_eq!(mtime, modified_or_none(&LocalFs, &path));
        Ok(())
    }

    #[tokio::test]
    async fn test_stat_all_missing_file_is_none() -> TestResult {
        let dir = tempfile::tempdir()?;
        let present = dir.path().join("a.txt");
        std::fs::write(&present, "x")?;
        let missing = dir.path().join("b.txt");

        let stats = stat_all(crate::vfs::local(), vec![present.clone(), missing.clone()]).await;

        assert!(stats[0].1.is_some());
        assert_eq!(stats[1], (missing, None));
        Ok(())
    }
}
