//! [`Filesystem`] for a folder on a remote host, over an [`SshSession`].

use std::{
    io,
    path::{Path, PathBuf},
};

use super::{sort_entries, DirEntry, Filesystem};
use crate::ssh::session::SshSession;

/// A remote host's filesystem. Every call goes over the session's shared
/// connection.
#[derive(Debug, Clone)]
pub struct RemoteFs {
    session: SshSession,
}

impl RemoteFs {
    /// Works on the host `session` is connected to.
    pub fn new(session: SshSession) -> Self {
        Self { session }
    }
}

/// Turns an ssh failure into an `io::Error`, keeping ssh's message.
fn to_io(error: anyhow::Error) -> io::Error {
    io::Error::other(format!("{error:#}"))
}

fn already_exists(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{} already exists", path.display()),
    )
}

impl Filesystem for RemoteFs {
    fn read_dir(&self, path: &Path) -> io::Result<Vec<DirEntry>> {
        let mut entries: Vec<DirEntry> = self
            .session
            .read_dir(path)
            .map_err(to_io)?
            .into_iter()
            .map(|entry| DirEntry {
                path: entry.path,
                name: entry.name,
                is_dir: entry.is_dir,
            })
            .collect();
        sort_entries(&mut entries);
        Ok(entries)
    }

    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.session.read(path).map_err(to_io)
    }

    fn write_atomic(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        self.session.write_atomic(path, contents.to_vec()).map_err(to_io)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        match self.session.rename_no_clobber(from, to).map_err(to_io)? {
            true => Ok(()),
            false => Err(already_exists(to)),
        }
    }

    fn remove(&self, path: &Path, is_dir: bool) -> io::Result<()> {
        self.session.remove(path, is_dir).map_err(to_io)
    }

    fn create_dir(&self, path: &Path) -> io::Result<()> {
        self.session.create_dir(path).map_err(to_io)
    }

    fn create_file(&self, path: &Path) -> io::Result<()> {
        match self.session.create_file(path).map_err(to_io)? {
            true => Ok(()),
            false => Err(already_exists(path)),
        }
    }

    fn exists(&self, path: &Path) -> io::Result<bool> {
        self.session.exists(path).map_err(to_io)
    }

    fn is_remote(&self) -> bool {
        true
    }

    fn walk_files(&self, root: &Path) -> io::Result<Vec<PathBuf>> {
        self.session.list_files(root).map_err(to_io)
    }
}
