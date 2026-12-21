/// This file provides code related to the File Tree and
/// sidebar. Toggling a folder, selecting files/folder, and others
/// are part of this file
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::vfs::{DirEntry, Filesystem, SharedFs};

/// This enum provides the values needed for a file to be registered and accessed
///
/// # Variants
///
/// - `File { path, name }` - The path and name of the file being accessed.
/// - `Directory { path, name, children }` - Information related to a directory such as children.
///
/// # Examples
///
/// ```
/// use crate::...;
///
/// let fileentry = FileEntry::File;
/// match fileentry {
///     FileEntry::File { path, name } => handle_fields,
///     FileEntry::Directory { path, name, children } => handle_fields,
/// }
/// ```
#[derive(Debug, Clone)]
pub enum FileEntry {
    File {
        path: PathBuf,
        name: String,
    },
    Directory {
        path: PathBuf,
        name: String,
        children: Vec<FileEntry>, // A vector containing elements of type FileEntry, meaning either files or other directories, like I said above
    },
}

/// The sidebar's view of a workspace folder.
///
/// Folders are listed lazily: expanding one, or refreshing, only says which
/// folders need listing. The app reads them off the UI thread through
/// [`FileTree::fs`] and hands each listing back to [`FileTree::apply_listing`],
/// so a slow remote link never blocks the editor.
#[derive(Debug, Clone)]
pub struct FileTree {
    pub root: PathBuf,
    pub entries: Vec<FileEntry>,
    pub expanded: HashSet<PathBuf>,
    // Storing only expanded ones, not collapsed ones to save memory
    // Collapsed ones are simply all of those that are not expanded
    pub selected: Option<PathBuf>,
    /// Where the folder lives.
    fs: SharedFs,
    /// Folders whose listing was asked for and hasn't arrived yet.
    loading: HashSet<PathBuf>,
    /// Folders listed at least once, so an empty one isn't read again on
    /// every expand.
    loaded: HashSet<PathBuf>,
}

impl FileTree {
    /// A tree for `root` on `fs`. Nothing is read yet: list
    /// [`FileTree::root`] first (it starts out loading).
    pub fn new(root: PathBuf, fs: SharedFs) -> Self {
        Self {
            loading: HashSet::from([root.clone()]),
            root,
            entries: Vec::new(),
            expanded: HashSet::new(),
            selected: None,
            fs,
            loaded: HashSet::new(),
        }
    }

    /// The filesystem the tree reads from, for listing folders off the UI
    /// thread.
    pub fn fs(&self) -> SharedFs {
        self.fs.clone()
    }

    pub fn set_fs(&mut self, fs: SharedFs) {
        self.fs = fs;
    }

    /// Expands or collapses `path`. Returns `path` when it still has to be
    /// listed.
    pub fn toggle_folder(&mut self, path: &Path) -> Option<PathBuf> {
        if self.expanded.remove(path) {
            return None;
        }
        self.expanded.insert(path.to_path_buf());
        if self.loaded.contains(path) || self.loading.contains(path) {
            return None;
        }
        self.loading.insert(path.to_path_buf());
        Some(path.to_path_buf())
    }

    pub fn is_expanded(&self, path: &Path) -> bool {
        self.expanded.contains(path)
    }

    /// Whether `path`'s listing is on its way.
    pub fn is_loading(&self, path: &Path) -> bool {
        self.loading.contains(path)
    }

    pub fn select(&mut self, path: PathBuf) {
        self.selected = Some(path);
    }

    /// Asks for the root and every expanded folder again, shallowest first.
    /// The current entries stay on screen until the new listings land.
    pub fn refresh(&mut self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        dirs.sort_by_key(|p| p.components().count());
        dirs.insert(0, self.root.clone());
        self.loaded.clear();
        self.loading.extend(dirs.iter().cloned());
        dirs
    }

    /// Puts the listing of `dir` into the tree. Folders already loaded keep
    /// their children until their own listing arrives.
    ///
    /// Returns the error message when the listing failed.
    pub fn apply_listing(
        &mut self,
        dir: &Path,
        listing: Result<Vec<DirEntry>, String>,
    ) -> Result<(), String> {
        self.loading.remove(dir);
        let listing = listing?;
        self.loaded.insert(dir.to_path_buf());

        if self.selected.as_deref().and_then(Path::parent) == Some(dir)
            && !listing.iter().any(|e| Some(e.path.as_path()) == self.selected.as_deref())
        {
            self.selected = None;
        }

        if dir == self.root {
            self.entries = merge_listing(&mut self.entries, listing);
        } else if let Some(children) = find_children(&mut self.entries, dir) {
            *children = merge_listing(children, listing);
        }
        Ok(())
    }
}

/// Directory and file names that workspace walks skip, even when they are not
/// gitignored.
pub(crate) const IGNORED_DIRS: &[&str] =
    &[".git", "node_modules", "target", ".DS_Store", "__pycache__"];

#[derive(Debug, Clone)]
pub struct ContextMenuTarget {
    pub path: PathBuf,
    pub is_dir: bool,
    pub position: iced::Point,
}

/// Creates an empty file (or a folder when `is_folder`) in `parent`, named
/// "Untitled" or "New Folder" with a number added until the name is free
pub fn create_untitled_entry(
    fs: &dyn Filesystem,
    parent: &Path,
    is_folder: bool,
) -> std::io::Result<PathBuf> {
    let base_name = if is_folder {
        "New Folder"
    } else {
        "Untitled"
    };
    let mut candidate = parent.join(base_name);
    let mut suffix = 2;
    while fs.exists(&candidate)? {
        candidate = parent.join(format!("{base_name} {suffix}"));
        suffix += 1;
    }
    if is_folder {
        fs.create_dir(&candidate)?;
    } else {
        fs.create_file(&candidate)?;
    }
    Ok(candidate)
}

/// Renames `old_path` to `new_name` in the same folder and returns the new path
pub fn rename_entry(
    fs: &dyn Filesystem,
    old_path: &Path,
    new_name: &str,
) -> Result<PathBuf, String> {
    let parent = old_path.parent().ok_or_else(|| "Can't rename the root".to_string())?;
    let new_path = parent.join(new_name);
    match fs.rename(old_path, &new_path) {
        Ok(()) => Ok(new_path),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "A file or folder named \"{new_name}\" already exists"
        )),
        Err(err) => Err(format!("Rename failed: {err}")),
    }
}

/// Builds the entries for a fresh listing, carrying over the children of
/// folders that were already loaded.
fn merge_listing(old: &mut [FileEntry], listing: Vec<DirEntry>) -> Vec<FileEntry> {
    listing
        .into_iter()
        .filter(|entry| !IGNORED_DIRS.contains(&entry.name.as_str()))
        .map(|entry| {
            if !entry.is_dir {
                return FileEntry::File {
                    path: entry.path,
                    name: entry.name,
                };
            }
            let children = old
                .iter_mut()
                .find_map(|existing| match existing {
                    FileEntry::Directory { path, children, .. } if *path == entry.path => {
                        Some(std::mem::take(children))
                    },
                    _ => None,
                })
                .unwrap_or_default();
            FileEntry::Directory {
                path: entry.path,
                name: entry.name,
                children,
            }
        })
        .collect()
}

/// The children of the folder at `target`, wherever it is in the tree.
fn find_children<'a>(
    entries: &'a mut [FileEntry],
    target: &Path,
) -> Option<&'a mut Vec<FileEntry>> {
    for entry in entries.iter_mut() {
        if let FileEntry::Directory { path, children, .. } = entry {
            if path == target {
                return Some(children);
            }
            if target.starts_with(path.as_path()) {
                return find_children(children, target);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::vfs::mock::MockFs;

    fn listing(fs: &MockFs, dir: &str) -> Result<Vec<DirEntry>, String> {
        fs.read_dir(Path::new(dir)).map_err(|e| e.to_string())
    }

    fn names(entries: &[FileEntry]) -> Vec<&str> {
        entries
            .iter()
            .map(|entry| match entry {
                FileEntry::File { name, .. } | FileEntry::Directory { name, .. } => name.as_str(),
            })
            .collect()
    }

    fn sample() -> Arc<MockFs> {
        let fs = MockFs::new_remote();
        fs.add_file("/w/src/main.rs", "fn main() {}");
        fs.add_file("/w/src/lib/mod.rs", "");
        fs.add_file("/w/README.md", "");
        fs.add_file("/w/node_modules/x/index.js", "");
        fs.add_file("/w/.git/HEAD", "");
        Arc::new(fs)
    }

    #[test]
    fn test_create_untitled_entry_picks_a_free_name() -> std::io::Result<()> {
        let fs = sample();
        fs.add_file("/w/src/Untitled", "");

        let file = create_untitled_entry(fs.as_ref(), Path::new("/w/src"), false)?;
        let folder = create_untitled_entry(fs.as_ref(), Path::new("/w/src"), true)?;

        assert_eq!(file, PathBuf::from("/w/src/Untitled 2"));
        assert_eq!(fs.file(&file), Some(Vec::new()));
        assert_eq!(folder, PathBuf::from("/w/src/New Folder"));
        assert!(fs.read_dir(&folder)?.is_empty());
        Ok(())
    }

    #[test]
    fn test_create_untitled_entry_offline_fails() {
        let fs = sample();
        fs.set_offline(true);

        assert!(create_untitled_entry(fs.as_ref(), Path::new("/w"), false).is_err());
    }

    #[test]
    fn test_rename_entry_moves_the_file() -> Result<(), String> {
        let fs = sample();

        let new_path = rename_entry(fs.as_ref(), Path::new("/w/README.md"), "NOTES.md")?;

        assert_eq!(new_path, PathBuf::from("/w/NOTES.md"));
        assert_eq!(fs.file("/w/NOTES.md"), Some(Vec::new()));
        assert_eq!(fs.file("/w/README.md"), None);
        Ok(())
    }

    #[test]
    fn test_rename_entry_refuses_a_taken_name() {
        let fs = sample();

        let error = rename_entry(fs.as_ref(), Path::new("/w/README.md"), "src");

        assert_eq!(
            error,
            Err("A file or folder named \"src\" already exists".to_string())
        );
        assert!(fs.file("/w/README.md").is_some());
    }

    #[test]
    fn test_new_reads_nothing_and_waits_for_the_root() {
        let fs = sample();
        let tree = FileTree::new(PathBuf::from("/w"), fs.clone());

        assert!(tree.is_loading(Path::new("/w")));
        assert!(tree.entries.is_empty());
        assert_eq!(fs.read_dir_calls(), 0);
    }

    #[test]
    fn test_apply_listing_root_skips_ignored_folders() -> Result<(), String> {
        let fs = sample();
        let mut tree = FileTree::new(PathBuf::from("/w"), fs.clone());

        tree.apply_listing(Path::new("/w"), listing(&fs, "/w"))?;

        assert_eq!(names(&tree.entries), ["src", "README.md"]);
        assert!(!tree.is_loading(Path::new("/w")));
        Ok(())
    }

    #[test]
    fn test_toggle_folder_loads_lazily_and_only_once() -> Result<(), String> {
        let fs = sample();
        let mut tree = FileTree::new(PathBuf::from("/w"), fs.clone());
        tree.apply_listing(Path::new("/w"), listing(&fs, "/w"))?;

        let needed = tree.toggle_folder(Path::new("/w/src"));
        assert_eq!(needed, Some(PathBuf::from("/w/src")));
        assert!(tree.is_loading(Path::new("/w/src")));
        tree.apply_listing(Path::new("/w/src"), listing(&fs, "/w/src"))?;

        assert_eq!(tree.toggle_folder(Path::new("/w/src")), None, "collapse");
        assert_eq!(
            tree.toggle_folder(Path::new("/w/src")),
            None,
            "already loaded"
        );
        let FileEntry::Directory { children, .. } = &tree.entries[0] else {
            return Err("src should be a folder".into());
        };
        assert_eq!(names(children), ["lib", "main.rs"]);
        Ok(())
    }

    #[test]
    fn test_refresh_keeps_expanded_children_until_they_reload() -> Result<(), String> {
        let fs = sample();
        let mut tree = FileTree::new(PathBuf::from("/w"), fs.clone());
        tree.apply_listing(Path::new("/w"), listing(&fs, "/w"))?;
        tree.toggle_folder(Path::new("/w/src"));
        tree.apply_listing(Path::new("/w/src"), listing(&fs, "/w/src"))?;
        tree.toggle_folder(Path::new("/w/src/lib"));
        tree.apply_listing(Path::new("/w/src/lib"), listing(&fs, "/w/src/lib"))?;
        fs.add_file("/w/src/new.rs", "");

        let dirs = tree.refresh();
        assert_eq!(dirs.first().map(PathBuf::as_path), Some(Path::new("/w")));
        assert_eq!(dirs.len(), 3);
        tree.apply_listing(Path::new("/w"), listing(&fs, "/w"))?;

        // src still shows its old children while its own listing is pending
        let FileEntry::Directory { children, .. } = &tree.entries[0] else {
            return Err("src should be a folder".into());
        };
        assert_eq!(names(children), ["lib", "main.rs"]);

        tree.apply_listing(Path::new("/w/src"), listing(&fs, "/w/src"))?;
        let FileEntry::Directory { children, .. } = &tree.entries[0] else {
            return Err("src should be a folder".into());
        };
        assert_eq!(names(children), ["lib", "main.rs", "new.rs"]);
        let FileEntry::Directory { children: lib, .. } = &children[0] else {
            return Err("lib should be a folder".into());
        };
        assert_eq!(names(lib), ["mod.rs"]);
        Ok(())
    }

    #[test]
    fn test_apply_listing_clears_a_selection_that_disappeared() -> Result<(), String> {
        let fs = sample();
        let mut tree = FileTree::new(PathBuf::from("/w"), fs.clone());
        tree.select(PathBuf::from("/w/README.md"));
        fs.remove(Path::new("/w/README.md"), false).map_err(|e| e.to_string())?;

        tree.apply_listing(Path::new("/w"), listing(&fs, "/w"))?;

        assert_eq!(tree.selected, None);
        Ok(())
    }

    #[test]
    fn test_apply_listing_failure_stops_loading_and_reports() {
        let fs = sample();
        fs.set_offline(true);
        let mut tree = FileTree::new(PathBuf::from("/w"), fs.clone());

        let result = tree.apply_listing(Path::new("/w"), listing(&fs, "/w"));

        assert!(result.is_err());
        assert!(!tree.is_loading(Path::new("/w")));
    }
}
