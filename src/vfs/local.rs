//! [`Filesystem`] for the local disk.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use super::{sort_entries, DirEntry, Filesystem};

/// The local disk, through `std::fs` and [`crate::fs_util`].
#[derive(Debug, Clone, Copy, Default)]
pub struct LocalFs;

impl Filesystem for LocalFs {
    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(path)?.flatten() {
            let path = entry.path();
            entries.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: path.is_dir(),
                path,
            });
        }
        sort_entries(&mut entries);
        Ok(entries)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        fs::read(path)
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        fs::read_to_string(path)
    }

    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        crate::fs_util::write_atomic(path, contents)
    }

    fn modified(&self, path: &Path) -> io::Result<Option<SystemTime>> {
        fs::metadata(path)?.modified().map(Some)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        crate::fs_util::rename_no_clobber(from, to)
    }

    fn remove(&self, path: &Path, is_dir: bool) -> io::Result<()> {
        if is_dir {
            fs::remove_dir_all(path)
        } else {
            fs::remove_file(path)
        }
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }

    fn create_file(&self, path: &Path) -> io::Result<()> {
        fs::OpenOptions::new().write(true).create_new(true).open(path).map(|_| ())
    }

    fn exists(&self, path: &Path) -> io::Result<bool> {
        path.try_exists()
    }

    fn walk_files(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        // The fuzzy finder's own walk already knows the local rules.
        Ok(crate::features::fuzzy_finder::scan_folder(root)
            .into_iter()
            .map(|entry| entry.path)
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn test_read_dir_lists_folders_first() -> TestResult {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("b.txt"), "")?;
        fs::create_dir(dir.path().join("src"))?;

        let entries = LocalFs.read_dir(dir.path())?;

        let names: Vec<_> = entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
        assert_eq!(names, [("src", true), ("b.txt", false)]);
        Ok(())
    }

    #[test]
    fn test_read_to_string_rejects_invalid_utf8() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("binary.pdf");
        let bytes = [0x50, 0x44, 0xFF, 0xFE];
        fs::write(&path, bytes)?;

        assert!(LocalFs.read_to_string(&path).is_err());
        assert_eq!(fs::read(&path)?, bytes);
        Ok(())
    }

    #[test]
    fn test_read_to_string_reads_utf8() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("hello.txt");
        fs::write(&path, "héllo\n")?;

        assert_eq!(LocalFs.read_to_string(&path)?, "héllo\n");
        Ok(())
    }

    #[test]
    fn test_write_atomic_then_read_roundtrips() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("f.txt");

        LocalFs.write_atomic(&path, b"hello")?;

        assert_eq!(LocalFs.read(&path)?, b"hello");
        Ok(())
    }

    #[test]
    fn test_rename_refuses_to_replace() -> TestResult {
        let dir = tempfile::tempdir()?;
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        fs::write(&a, "a")?;
        fs::write(&b, "b")?;

        let error = LocalFs.rename(&a, &b).err().map(|e| e.kind());

        assert_eq!(error, Some(io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read_to_string(&b)?, "b");
        Ok(())
    }

    #[test]
    fn test_create_file_refuses_an_existing_path() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("x");
        LocalFs.create_file(&path)?;

        let error = LocalFs.create_file(&path).err().map(|e| e.kind());

        assert_eq!(error, Some(io::ErrorKind::AlreadyExists));
        Ok(())
    }

    #[test]
    fn test_remove_deletes_a_folder_with_its_contents() -> TestResult {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("f");
        LocalFs.create_dir(&folder)?;
        fs::write(folder.join("x"), "")?;

        LocalFs.remove(&folder, true)?;

        assert!(!LocalFs.exists(&folder)?);
        Ok(())
    }
}
