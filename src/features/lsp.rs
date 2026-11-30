//! LSP support using iced-code-editor's lsp-process feature.
//!
//! Provides hover documentation, auto-completion, and go-to-definition
//! for supported language servers.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, PoisonError},
};

use iced_code_editor::{
    LspClient, LspDocument, LspEvent, LspPosition, LspProcessClient, LspTextChange,
    LspWorkspaceRoot,
};

/// Files and folders whose presence marks a directory as a project root.
const ROOT_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "go.mod",
    "pyproject.toml",
    "setup.py",
    "pyrightconfig.json",
    "package.json",
    "tsconfig.json",
    ".luarc.json",
];

pub struct LspManager {
    sender: mpsc::Sender<LspEvent>,
    receiver: Option<mpsc::Receiver<LspEvent>>,
    workspace_root: Option<PathBuf>,
    /// Running servers, one per server and project root, shared by every tab
    /// that uses them. Switching tabs reuses these instead of starting a new
    /// process, so the server doesn't analyse the project again.
    servers: ServerPool<LspProcessClient>,
    /// Set once any language server has started. Until then no events can
    /// arrive, so the app can skip polling for them.
    client_started: bool,
}

impl LspManager {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver: Some(receiver),
            workspace_root: None,
            servers: ServerPool::new(),
            client_started: false,
        }
    }

    pub fn set_workspace_root(&mut self, root: PathBuf) {
        self.workspace_root = Some(root);
    }

    /// Returns a client for the given server key, for a file in `root_hint`.
    /// The client should be attached to a CodeEditor via `editor.attach_lsp()`.
    ///
    /// Tabs in the same project share one server: the first call for a
    /// server and project root starts it, and later calls reuse it. A server
    /// whose process has exited is started again.
    pub fn create_client(
        &mut self,
        server_key: &str,
        root_hint: Option<&Path>,
    ) -> Result<Box<dyn LspClient>, String> {
        let root = self.root_dir(root_hint);
        let id = ServerId {
            key: server_key.to_string(),
            root: root.clone(),
        };
        let sender = self.sender.clone();
        let server = self.servers.get_or_start(id, || {
            let root = root.map(|path| LspWorkspaceRoot {
                uri: document_uri(&path),
                path,
            });
            LspProcessClient::new_with_server(root.as_ref(), sender, server_key)
                .map_err(|e| format!("Failed to start LSP server '{}': {}", server_key, e))
        })?;
        self.client_started = true;
        Ok(Box::new(SharedClient(server)))
    }

    /// Stops every server that none of `open` uses. Each entry is a server
    /// key and the folder of a file that is still open, as passed to
    /// [`Self::create_client`].
    ///
    /// Call this after closing a tab, so the last tab of a project takes its
    /// server with it. A server still attached to an editor keeps running
    /// until that editor detaches it.
    pub fn stop_unused_servers<'a>(
        &mut self,
        open: impl IntoIterator<Item = (&'a str, Option<&'a Path>)>,
    ) {
        let in_use: HashSet<ServerId> = open
            .into_iter()
            .map(|(key, root_hint)| ServerId {
                key: key.to_string(),
                root: self.root_dir(root_hint),
            })
            .collect();
        self.servers.retain(&in_use);
    }

    /// Stops every server, for when LSP support is turned off. A server still
    /// attached to an editor keeps running until that editor detaches it.
    pub fn stop_all_servers(&mut self) {
        self.servers.clear();
    }

    /// Whether any language server has been started, so there may be
    /// events to drain.
    pub fn has_started_client(&self) -> bool {
        self.client_started
    }

    pub fn drain_events(&mut self) -> Vec<LspEvent> {
        let mut events = Vec::new();
        if let Some(ref receiver) = self.receiver {
            loop {
                match receiver.try_recv() {
                    Ok(event) => events.push(event),
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.receiver = None;
                        break;
                    },
                }
            }
        }
        events
    }

    /// The workspace folder for a server started for a file in `root_hint`
    /// (or for the opened folder when there is no hint). `None` when there is
    /// no usable folder, so the server is never told to index `/`.
    fn root_dir(&self, root_hint: Option<&Path>) -> Option<PathBuf> {
        let hint_dir = root_hint.and_then(|path| {
            if path.is_dir() {
                Some(path)
            } else {
                path.parent()
            }
        });
        let root_dir = match hint_dir {
            Some(dir) => project_root(
                dir,
                self.workspace_root.as_deref(),
                dirs::home_dir().as_deref(),
                &has_root_marker,
            ),
            None => self.workspace_root.clone()?,
        };
        usable_root(root_dir)
    }
}

impl Default for LspManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Identifies one running language server: which server, and the project
/// root it was started in.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ServerId {
    key: String,
    root: Option<PathBuf>,
}

/// A language server that [`ServerPool`] can share between tabs.
trait PooledServer: LspClient {
    /// Whether the server's process has exited, so it has to be started
    /// again.
    fn has_exited(&mut self) -> bool;
}

impl PooledServer for LspProcessClient {
    fn has_exited(&mut self) -> bool {
        LspProcessClient::has_exited(self)
    }
}

/// Running language servers, one per [`ServerId`]. Dropping a server here
/// stops its process once no editor holds it any more.
struct ServerPool<S> {
    servers: HashMap<ServerId, Arc<Mutex<S>>>,
}

impl<S: PooledServer> ServerPool<S> {
    fn new() -> Self {
        Self {
            servers: HashMap::new(),
        }
    }

    /// Returns the running server for `id`, or starts one with `start` when
    /// there is none or the old one has exited.
    fn get_or_start(
        &mut self,
        id: ServerId,
        start: impl FnOnce() -> Result<S, String>,
    ) -> Result<Arc<Mutex<S>>, String> {
        if let Some(server) = self.servers.get(&id) {
            if !lock(server).has_exited() {
                return Ok(Arc::clone(server));
            }
            self.servers.remove(&id);
        }
        let server = Arc::new(Mutex::new(start()?));
        self.servers.insert(id, Arc::clone(&server));
        Ok(server)
    }

    /// Drops every server whose id isn't in `in_use`.
    fn retain(&mut self, in_use: &HashSet<ServerId>) {
        self.servers.retain(|id, _| in_use.contains(id));
    }

    fn clear(&mut self) {
        self.servers.clear();
    }
}

/// Locks a shared server. A panic while it was locked doesn't leave the
/// server in a state worth refusing, so a poisoned lock is used as is.
fn lock<S>(server: &Mutex<S>) -> std::sync::MutexGuard<'_, S> {
    server.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One editor's handle on a server from [`ServerPool`]. Dropping it leaves
/// the server running for the other tabs.
struct SharedClient<S>(Arc<Mutex<S>>);

impl<S: LspClient> LspClient for SharedClient<S> {
    fn did_open(&mut self, document: &LspDocument, text: &str) {
        lock(&self.0).did_open(document, text);
    }

    fn did_change(&mut self, document: &LspDocument, changes: &[LspTextChange]) {
        lock(&self.0).did_change(document, changes);
    }

    fn did_save(&mut self, document: &LspDocument, text: &str) {
        lock(&self.0).did_save(document, text);
    }

    fn did_close(&mut self, document: &LspDocument) {
        lock(&self.0).did_close(document);
    }

    fn request_hover(&mut self, document: &LspDocument, position: LspPosition) {
        lock(&self.0).request_hover(document, position);
    }

    fn request_completion(&mut self, document: &LspDocument, position: LspPosition) {
        lock(&self.0).request_completion(document, position);
    }

    fn request_definition(&mut self, document: &LspDocument, position: LspPosition) {
        lock(&self.0).request_definition(document, position);
    }

    fn request_document_symbols(&mut self, document: &LspDocument) {
        lock(&self.0).request_document_symbols(document);
    }
}

/// Whether `dir` holds one of the [`ROOT_MARKERS`]. Uses `exists()` rather
/// than `is_file()` because `.git` is a file in worktrees and submodules.
fn has_root_marker(dir: &Path) -> bool {
    ROOT_MARKERS.iter().any(|marker| dir.join(marker).exists())
}

/// Returns `dir` if a language server can use it as its workspace: an
/// existing directory other than the filesystem root. The server runs in this
/// directory and indexes it, so `/` (from a file at the top of the disk or a
/// folder opened at `/`) is rejected rather than indexed.
fn usable_root(dir: PathBuf) -> Option<PathBuf> {
    (dir.parent().is_some() && dir.is_dir()).then_some(dir)
}

/// Whether `dir` is too broad to be a project root: the filesystem root (a
/// path with no parent), `home`, or any ancestor of `home`.
fn is_too_broad(dir: &Path, home: Option<&Path>) -> bool {
    dir.parent().is_none() || home.is_some_and(|home| home.starts_with(dir))
}

/// Picks the directory a language server should treat as the project root
/// for a file in `file_dir`. The process working directory is never used.
///
/// - If `file_dir` is inside `workspace_root` (the opened folder), the
///   directories from the opened folder down to `file_dir` are checked top
///   first, and the first one with a marker wins. That is the shallowest
///   marker, so an opened project stays the root even for files under its
///   `node_modules/` or `vendor/`, while a folder of projects gives the
///   project the file belongs to. With no marker the root is the opened
///   folder, or `file_dir` if the opened folder is too broad.
/// - Otherwise (no folder open, or the file is outside it), the walk goes up
///   from `file_dir`, nearest first, and returns the first directory with a
///   marker, else `file_dir`.
///
/// Too broad directories (the filesystem root, `home` and its ancestors) are
/// never picked for their markers, so a stray `~/.git` can't make the whole
/// home folder the root. A file directly in `home` with no folder open still
/// gets `home`, because `file_dir` is the fallback. The check is lexical, so
/// a `home` reached through a symlink isn't recognized.
///
/// `has_marker` reports whether a directory holds a root marker. It is
/// injected so the walk can be tested without touching the filesystem.
fn project_root(
    file_dir: &Path,
    workspace_root: Option<&Path>,
    home: Option<&Path>,
    has_marker: &dyn Fn(&Path) -> bool,
) -> PathBuf {
    if let Some(workspace) = workspace_root.filter(|ws| file_dir.starts_with(ws)) {
        let mut inside: Vec<&Path> =
            file_dir.ancestors().take_while(|dir| dir.starts_with(workspace)).collect();
        inside.reverse();
        if let Some(dir) =
            inside.into_iter().find(|dir| !is_too_broad(dir, home) && has_marker(dir))
        {
            return dir.to_path_buf();
        }
        if is_too_broad(workspace, home) {
            return file_dir.to_path_buf();
        }
        return workspace.to_path_buf();
    }

    file_dir
        .ancestors()
        .take_while(|dir| !is_too_broad(dir, home))
        .find(|dir| has_marker(dir))
        .unwrap_or(file_dir)
        .to_path_buf()
}

/// Returns the `file://` URI the editor uses for `path` when talking to a
/// language server. Characters such as spaces and `#` are percent-encoded.
///
/// Must match the URI given to `LspDocument::new` when a client is attached,
/// since responses such as document symbols are looked up by it.
///
/// `path` should be absolute. A relative path can't be turned into a proper
/// `file://` URI, so it falls back to `file://` followed by the raw,
/// unencoded path, with `\` turned into `/` on Windows.
pub fn document_uri(path: &Path) -> String {
    match url::Url::from_file_path(path) {
        Ok(url) => url.into(),
        Err(()) => {
            let raw = path.to_string_lossy();
            if cfg!(windows) {
                format!("file://{}", raw.replace('\\', "/"))
            } else {
                format!("file://{raw}")
            }
        },
    }
}

/// Provides structure for Inline diagnostic
///
/// # Fields
///
/// - `line` (`usize`) - The line that the user requires a diagnostic for.
/// - `severity` (`lsp_types`) - What severity is the error/warning in the users code.
/// - `message` (`String`) - The message that the LSP provides for inline diagnostic visuals.
///
/// # Examples
///
/// ```
/// use crate::lsp;
///
/// let s = InlineDiagnostic {
///     line: value,
///     severity: value,
///     message: value,
/// };
/// ```
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct InlineDiagnostic {
    pub line: usize,
    pub severity: lsp_types::DiagnosticSeverity,
    pub message: String,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct DiagnosticUpdate {
    pub path: PathBuf,
    pub diagnostics: Vec<InlineDiagnostic>,
}

/// How many of `diagnostics` are errors and how many are warnings.
pub(crate) fn diagnostic_counts(
    diagnostics: &[crate::features::lsp::InlineDiagnostic],
) -> (usize, usize) {
    diagnostics.iter().fold((0, 0), |(errors, warnings), diagnostic| {
        match diagnostic.severity {
            lsp_types::DiagnosticSeverity::ERROR => (errors + 1, warnings),
            lsp_types::DiagnosticSeverity::WARNING => (errors, warnings + 1),
            _ => (errors, warnings),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    /// A marker check that reports a marker in exactly the directories listed.
    fn markers_at<'a>(dirs: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |dir| dirs.iter().any(|marked| Path::new(marked) == dir)
    }

    /// A server that only records whether it has "exited" and which calls
    /// reached it.
    #[derive(Default)]
    struct FakeServer {
        exited: bool,
        opened: Vec<String>,
    }

    impl LspClient for FakeServer {
        fn did_open(&mut self, document: &LspDocument, _text: &str) {
            self.opened.push(document.uri.clone());
        }
    }

    impl PooledServer for FakeServer {
        fn has_exited(&mut self) -> bool {
            self.exited
        }
    }

    fn server_id(key: &str, root: &str) -> ServerId {
        ServerId {
            key: key.to_string(),
            root: Some(PathBuf::from(root)),
        }
    }

    fn fake_document(uri: &str) -> LspDocument {
        LspDocument::new(uri.to_string(), "python")
    }

    #[test]
    fn test_get_or_start_same_id_reuses_server() -> Result<(), Box<dyn Error>> {
        let mut pool = ServerPool::new();
        let mut starts = 0;

        let first = pool.get_or_start(server_id("pyright", "/proj"), || {
            starts += 1;
            Ok(FakeServer::default())
        })?;
        let second = pool.get_or_start(server_id("pyright", "/proj"), || {
            starts += 1;
            Ok(FakeServer::default())
        })?;

        assert_eq!(starts, 1);
        assert!(Arc::ptr_eq(&first, &second));
        Ok(())
    }

    #[test]
    fn test_get_or_start_other_root_starts_new_server() -> Result<(), Box<dyn Error>> {
        let mut pool = ServerPool::new();

        let a = pool.get_or_start(server_id("pyright", "/a"), || Ok(FakeServer::default()))?;
        let b = pool.get_or_start(server_id("pyright", "/b"), || Ok(FakeServer::default()))?;
        let other_key =
            pool.get_or_start(server_id("gopls", "/a"), || Ok(FakeServer::default()))?;

        assert!(!Arc::ptr_eq(&a, &b));
        assert!(!Arc::ptr_eq(&a, &other_key));
        Ok(())
    }

    #[test]
    fn test_get_or_start_exited_server_is_restarted() -> Result<(), Box<dyn Error>> {
        let mut pool = ServerPool::new();
        let first =
            pool.get_or_start(server_id("pyright", "/proj"), || Ok(FakeServer::default()))?;
        lock(&first).exited = true;

        let second =
            pool.get_or_start(server_id("pyright", "/proj"), || Ok(FakeServer::default()))?;

        assert!(!Arc::ptr_eq(&first, &second));
        assert!(!lock(&second).exited);
        Ok(())
    }

    #[test]
    fn test_get_or_start_failed_start_keeps_nothing() -> Result<(), Box<dyn Error>> {
        let mut pool: ServerPool<FakeServer> = ServerPool::new();

        let result = pool.get_or_start(server_id("pyright", "/proj"), || Err("missing".into()));

        assert!(result.is_err());
        assert!(pool.servers.is_empty());
        Ok(())
    }

    #[test]
    fn test_retain_drops_servers_not_in_use() -> Result<(), Box<dyn Error>> {
        let mut pool = ServerPool::new();
        pool.get_or_start(server_id("pyright", "/a"), || Ok(FakeServer::default()))?;
        pool.get_or_start(server_id("pyright", "/b"), || Ok(FakeServer::default()))?;

        pool.retain(&HashSet::from([server_id("pyright", "/b")]));

        assert_eq!(pool.servers.len(), 1);
        assert!(pool.servers.contains_key(&server_id("pyright", "/b")));
        Ok(())
    }

    #[test]
    fn test_shared_client_calls_reach_pooled_server() -> Result<(), Box<dyn Error>> {
        let mut pool = ServerPool::new();
        let server =
            pool.get_or_start(server_id("pyright", "/proj"), || Ok(FakeServer::default()))?;
        let mut first_tab = SharedClient(Arc::clone(&server));
        let mut second_tab = SharedClient(Arc::clone(&server));

        first_tab.did_open(&fake_document("file:///proj/a.py"), "");
        drop(first_tab);
        second_tab.did_open(&fake_document("file:///proj/b.py"), "");

        assert_eq!(
            lock(&server).opened,
            ["file:///proj/a.py", "file:///proj/b.py"]
        );
        Ok(())
    }

    #[test]
    fn test_has_started_client_new_manager_is_false() {
        assert!(!LspManager::new().has_started_client());
    }

    #[test]
    fn test_project_root_workspace_with_marker_is_workspace() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/ws", "/ws/node_modules/react"]);

        let root = project_root(
            Path::new("/ws/node_modules/react"),
            Some(Path::new("/ws")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/ws"));
        Ok(())
    }

    #[test]
    fn test_project_root_workspace_without_marker_uses_shallowest_marker(
    ) -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/code/rust/app"]);

        let root = project_root(
            Path::new("/code/rust/app/src"),
            Some(Path::new("/code")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/code/rust/app"));
        Ok(())
    }

    #[test]
    fn test_project_root_workspace_without_any_marker_is_workspace() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&[]);

        let root = project_root(
            Path::new("/ws/src/nested"),
            Some(Path::new("/ws")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/ws"));
        Ok(())
    }

    #[test]
    fn test_project_root_home_workspace_uses_markers() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/home/me", "/home/me/My Projects/app"]);

        let root = project_root(
            Path::new("/home/me/My Projects/app/src"),
            Some(Path::new("/home/me")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/home/me/My Projects/app"));
        Ok(())
    }

    #[test]
    fn test_project_root_home_workspace_without_marker_is_file_dir() -> Result<(), Box<dyn Error>> {
        // A stray marker in the home folder itself must not count.
        let has_marker = markers_at(&["/home/me"]);

        let root = project_root(
            Path::new("/home/me/My Projects/app/src"),
            Some(Path::new("/home/me")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/home/me/My Projects/app/src"));
        Ok(())
    }

    #[test]
    fn test_project_root_sibling_prefix_is_not_inside() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/ws", "/ws2"]);

        let root = project_root(
            Path::new("/ws2/x"),
            Some(Path::new("/ws")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/ws2"));
        Ok(())
    }

    #[test]
    fn test_project_root_outside_workspace_finds_nearest_marker() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/other", "/other/proj"]);

        let root = project_root(
            Path::new("/other/proj/src"),
            Some(Path::new("/ws")),
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/other/proj"));
        Ok(())
    }

    #[test]
    fn test_project_root_no_marker_is_file_dir() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&[]);

        let root = project_root(
            Path::new("/other/proj/src"),
            None,
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/other/proj/src"));
        Ok(())
    }

    #[test]
    fn test_project_root_stops_below_home() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/home/me"]);

        let root = project_root(
            Path::new("/home/me/scripts"),
            None,
            Some(Path::new("/home/me")),
            &has_marker,
        );

        assert_eq!(root, PathBuf::from("/home/me/scripts"));
        Ok(())
    }

    #[test]
    fn test_project_root_never_returns_filesystem_root() -> Result<(), Box<dyn Error>> {
        let has_marker = markers_at(&["/"]);

        let root = project_root(Path::new("/srv/files"), None, None, &has_marker);

        assert_eq!(root, PathBuf::from("/srv/files"));
        Ok(())
    }

    #[test]
    fn test_usable_root_existing_dir_is_kept() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;

        assert_eq!(
            usable_root(dir.path().to_path_buf()),
            Some(dir.path().to_path_buf())
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn test_usable_root_filesystem_root_is_none() -> Result<(), Box<dyn Error>> {
        assert_eq!(usable_root(PathBuf::from("/")), None);
        Ok(())
    }

    #[test]
    fn test_usable_root_missing_dir_is_none() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let missing = dir.path().join("deleted");

        assert_eq!(usable_root(missing), None);
        Ok(())
    }

    #[test]
    fn test_root_dir_file_in_opened_folder_is_opened_folder() -> Result<(), Box<dyn Error>> {
        let workspace = tempfile::tempdir()?;
        let src = workspace.path().join("src");
        std::fs::create_dir(&src)?;
        let mut manager = LspManager::new();
        manager.set_workspace_root(workspace.path().to_path_buf());

        let root = manager.root_dir(Some(&src.join("main.py")));

        assert_eq!(root, Some(workspace.path().to_path_buf()));
        Ok(())
    }

    #[test]
    fn test_root_dir_no_hint_is_opened_folder() -> Result<(), Box<dyn Error>> {
        let workspace = tempfile::tempdir()?;
        let mut manager = LspManager::new();
        manager.set_workspace_root(workspace.path().to_path_buf());

        assert_eq!(manager.root_dir(None), Some(workspace.path().to_path_buf()));
        Ok(())
    }

    #[test]
    fn test_root_dir_nothing_open_is_none() -> Result<(), Box<dyn Error>> {
        assert_eq!(LspManager::new().root_dir(None), None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn test_root_dir_file_at_filesystem_root_is_none() -> Result<(), Box<dyn Error>> {
        let manager = LspManager::new();

        assert_eq!(manager.root_dir(Some(Path::new("/"))), None);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn test_document_uri_percent_encodes_spaces() -> Result<(), Box<dyn Error>> {
        let uri = document_uri(Path::new("/home/me/My Projects/main.rs"));

        assert_eq!(uri, "file:///home/me/My%20Projects/main.rs");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn test_document_uri_round_trips_through_file_uri_to_path() -> Result<(), Box<dyn Error>> {
        let path = Path::new("/home/me/My Projects/C# notes/main.rs");

        let uri = document_uri(path);
        let back = crate::features::definition::file_uri_to_path(&uri).ok_or("expected a path")?;

        assert!(
            !uri.contains('#'),
            "a raw '#' would start a fragment: {uri}"
        );
        assert_eq!(back, path);
        Ok(())
    }
}
