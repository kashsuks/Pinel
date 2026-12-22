//! An in-memory [`Filesystem`] for tests, standing in for a remote host.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Mutex,
    },
};

use super::{sort_entries, DirEntry, Filesystem};

#[derive(Debug, Clone)]
enum Node {
    File(Vec<u8>),
    Dir,
}

/// Files and folders kept in memory. Parent folders are created as files
/// are added. [`MockFs::set_offline`] makes every call fail the way a
/// dropped connection does.
#[derive(Debug, Default)]
pub struct MockFs {
    nodes: Mutex<BTreeMap<PathBuf, Node>>,
    offline: AtomicBool,
    remote: bool,
    read_dir_calls: AtomicUsize,
}

impl MockFs {
    /// An empty filesystem that reports itself as local.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty filesystem that reports itself as remote.
    pub fn new_remote() -> Self {
        Self {
            remote: true,
            ..Self::default()
        }
    }

    fn nodes(&self) -> std::sync::MutexGuard<'_, BTreeMap<PathBuf, Node>> {
        self.nodes.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds a file, creating its parent folders.
    pub fn add_file(&self, path: impl AsRef<Path>, contents: impl Into<Vec<u8>>) {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            self.add_dir(parent);
        }
        self.nodes().insert(path.to_path_buf(), Node::File(contents.into()));
    }

    /// Adds a folder and its parents.
    pub fn add_dir(&self, path: impl AsRef<Path>) {
        let mut nodes = self.nodes();
        for ancestor in path.as_ref().ancestors() {
            if ancestor.as_os_str().is_empty() {
                break;
            }
            nodes.entry(ancestor.to_path_buf()).or_insert(Node::Dir);
        }
    }

    /// The contents of the file at `path`, if there is one.
    pub fn file(&self, path: impl AsRef<Path>) -> Option<Vec<u8>> {
        match self.nodes().get(path.as_ref()) {
            Some(Node::File(contents)) => Some(contents.clone()),
            _ => None,
        }
    }

    /// Makes every later call fail (or succeed again) like a dropped link.
    pub fn set_offline(&self, offline: bool) {
        self.offline.store(offline, Ordering::SeqCst);
    }

    /// How many times `read_dir` has been called.
    pub fn read_dir_calls(&self) -> usize {
        self.read_dir_calls.load(Ordering::SeqCst)
    }

    fn online(&self) -> io::Result<()> {
        if self.offline.load(Ordering::SeqCst) {
            return Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the ssh connection was lost",
            ));
        }
        Ok(())
    }
}

fn not_found(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("{} not found", path.display()),
    )
}

fn already_exists(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{} already exists", path.display()),
    )
}

impl Filesystem for MockFs {
    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        self.online()?;
        self.read_dir_calls.fetch_add(1, Ordering::SeqCst);
        let nodes = self.nodes();
        if !matches!(nodes.get(path), Some(Node::Dir)) {
            return Err(not_found(path));
        }
        let mut entries: Vec<DirEntry> = nodes
            .iter()
            .filter(|(p, _)| p.parent() == Some(path))
            .map(|(p, node)| DirEntry {
                path: p.clone(),
                name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                is_dir: matches!(node, Node::Dir),
            })
            .collect();
        sort_entries(&mut entries);
        Ok(entries)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.online()?;
        self.file(path).ok_or_else(|| not_found(path))
    }

    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        self.online()?;
        let mut nodes = self.nodes();
        let parent_is_dir =
            path.parent().is_some_and(|parent| matches!(nodes.get(parent), Some(Node::Dir)));
        if !parent_is_dir {
            return Err(not_found(path));
        }
        nodes.insert(path.to_path_buf(), Node::File(contents.to_vec()));
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.online()?;
        let mut nodes = self.nodes();
        if nodes.contains_key(to) {
            return Err(already_exists(to));
        }
        if !nodes.contains_key(from) {
            return Err(not_found(from));
        }
        let moved: Vec<PathBuf> = nodes.keys().filter(|p| p.starts_with(from)).cloned().collect();
        for old in moved {
            if let (Some(node), Ok(rest)) = (nodes.remove(&old), old.strip_prefix(from)) {
                let new = if rest.as_os_str().is_empty() {
                    to.to_path_buf()
                } else {
                    to.join(rest)
                };
                nodes.insert(new, node);
            }
        }
        Ok(())
    }

    fn remove(&self, path: &Path, _is_dir: bool) -> io::Result<()> {
        self.online()?;
        let mut nodes = self.nodes();
        if !nodes.contains_key(path) {
            return Err(not_found(path));
        }
        nodes.retain(|p, _| !p.starts_with(path));
        Ok(())
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.online()?;
        let mut nodes = self.nodes();
        if nodes.contains_key(path) {
            return Err(already_exists(path));
        }
        nodes.insert(path.to_path_buf(), Node::Dir);
        Ok(())
    }

    fn create_file(&self, path: &Path) -> io::Result<()> {
        self.online()?;
        let mut nodes = self.nodes();
        if nodes.contains_key(path) {
            return Err(already_exists(path));
        }
        nodes.insert(path.to_path_buf(), Node::File(Vec::new()));
        Ok(())
    }

    fn exists(&self, path: &Path) -> io::Result<bool> {
        self.online()?;
        Ok(self.nodes().contains_key(path))
    }

    fn is_remote(&self) -> bool {
        self.remote
    }
}
