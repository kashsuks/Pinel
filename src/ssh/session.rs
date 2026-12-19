//! A connection to a remote host over the system `ssh` binary.
//!
//! On Unix, [`SshSession::connect`] starts one OpenSSH ControlMaster per
//! session and every later call reuses its socket, so the user
//! authenticates once and each action skips the handshake. Windows OpenSSH
//! has no ControlMaster, so there each call starts its own connection.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::Arc,
};

use anyhow::{bail, Context, Result};

/// How long the master waits for the host before giving up.
const CONNECT_TIMEOUT_SECS: u32 = 15;
/// Seconds between keepalives on the master connection.
const SERVER_ALIVE_INTERVAL_SECS: u32 = 15;
/// Missed keepalives before the master treats the link as dropped.
const SERVER_ALIVE_COUNT_MAX: u32 = 3;

#[derive(Debug, Clone)]
pub struct RemoteEntry {
    pub path: PathBuf,
    pub name: String,
    pub is_dir: bool,
}

/// An open connection to one remote host. Cloning is cheap and every clone
/// shares the same connection, which closes when the last clone is dropped.
#[derive(Debug, Clone)]
pub struct SshSession {
    inner: Arc<SessionInner>,
}

#[derive(Debug)]
struct SessionInner {
    target: String,
    /// The master's socket, or `None` where ControlMaster isn't available.
    control: Option<ControlSocket>,
}

/// A ControlMaster socket inside a private temporary directory, removed
/// with the directory when the session ends.
#[derive(Debug)]
struct ControlSocket {
    /// Held so the directory lives as long as the socket.
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Drop for SessionInner {
    fn drop(&mut self) {
        if let Some(control) = &self.control {
            // the master may already be gone, which is fine
            let _ = control_command(&control.path, &self.target, "exit")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl SshSession {
    /// Connects to `target` (`user@host`, `host`, or a `~/.ssh/config`
    /// alias), asking for any password or passphrase in a dialog.
    ///
    /// The error carries `ssh`'s own message, e.g. `Permission denied
    /// (publickey)`.
    pub fn connect(target: &str) -> Result<Self> {
        validate_target(target)?;

        let control = if cfg!(unix) {
            Some(start_master(target)?)
        } else {
            let mut cmd = ssh_command(None, target, "true");
            super::askpass::configure(&mut cmd);
            let output = cmd
                .stdin(Stdio::null())
                .output()
                .with_context(|| format!("failed to launch ssh for {target}"))?;
            ensure_success(output, &format!("could not connect to {target}"))?;
            None
        };

        Ok(Self {
            inner: Arc::new(SessionInner {
                target: target.to_string(),
                control,
            }),
        })
    }

    /// The target this session was opened with.
    pub fn target(&self) -> &str {
        &self.inner.target
    }

    pub fn canonicalize(&self, path: &str) -> Result<PathBuf> {
        let output = self.run_ssh_capture(&format!("cd {} && pwd -P", shell_quote(path)))?;
        let canonical = output.trim();

        if canonical.is_empty() {
            bail!("remote path resolved to an empty value");
        }

        Ok(PathBuf::from(canonical))
    }

    pub fn read_dir(&self, path: &Path) -> Result<Vec<RemoteEntry>> {
        let remote_path = path.to_string_lossy();
        let script = format!(
            "cd {} && \
             for item in .?* *; do \
                 [ \"$item\" = '.?*' ] && [ ! -e \"$item\" ] && continue; \
                 [ \"$item\" = '*' ] && [ ! -e \"$item\" ] && continue; \
                 [ \"$item\" = '.' ] && continue; \
                 [ \"$item\" = '..' ] && continue; \
                 if [ -d \"$item\" ]; then \
                     printf 'd\\0%s\\0' \"$item\"; \
                 else \
                     printf 'f\\0%s\\0' \"$item\"; \
                 fi; \
             done",
            shell_quote(&remote_path)
        );

        let output = self.run_ssh_bytes(&script)?;
        let mut fields = output.stdout.split(|byte| *byte == 0);
        let mut entries = Vec::new();

        while let Some(kind) = fields.next() {
            if kind.is_empty() {
                continue;
            }

            let Some(name) = fields.next() else {
                bail!("malformed remote directory listing");
            };

            let name = String::from_utf8(name.to_vec())
                .context("remote directory entry was not valid UTF-8")?;
            let is_dir = kind == b"d";

            entries.push(RemoteEntry {
                path: path.join(&name),
                name,
                is_dir,
            });
        }

        entries.sort_by(|a, b| match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        });

        Ok(entries)
    }

    pub fn download_file(&self, remote_path: &Path, local_path: &Path) -> Result<()> {
        let script = format!("cat -- {}", shell_quote(&remote_path.to_string_lossy()));
        let output = self.run_ssh_bytes(&script)?;
        let contents = ensure_success_bytes(output, "ssh download failed")?;

        crate::fs_util::write_atomic(local_path, contents)
            .with_context(|| format!("could not write {}", local_path.display()))
    }

    pub fn upload_file(&self, local_path: &Path, remote_path: &Path) -> Result<()> {
        let contents = std::fs::read(local_path)
            .with_context(|| format!("could not read {}", local_path.display()))?;
        let script = format!("cat > {}", shell_quote(&remote_path.to_string_lossy()));
        let output = self.run_ssh_with_stdin(&script, contents)?;

        ensure_success(output, "ssh upload failed")
    }

    fn run_ssh_capture(&self, remote_command: &str) -> Result<String> {
        let output = self.run_ssh_bytes(remote_command)?;
        ensure_success_with_stdout(output, "ssh command failed")
    }

    fn run_ssh_bytes(&self, remote_command: &str) -> Result<Output> {
        self.command(remote_command)
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to launch ssh for {}", self.target()))
    }

    /// An `ssh` call running `remote_command` over this session's connection.
    fn command(&self, remote_command: &str) -> Command {
        let control = self.inner.control.as_ref().map(|c| c.path.as_path());
        ssh_command(control, self.target(), remote_command)
    }

    /// Runs `remote_command` and feeds `input` to its standard input
    fn run_ssh_with_stdin(&self, remote_command: &str, input: Vec<u8>) -> Result<Output> {
        let mut child = self
            .command(remote_command)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("failed to launch ssh for {}", self.target()))?;

        let mut stdin = child.stdin.take().context("ssh stdin was not available")?;
        let writer = std::thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });

        let output = child.wait_with_output().context("failed while waiting for ssh")?;
        let _ = writer.join();
        Ok(output)
    }
}

/// Starts the ControlMaster for `target` and waits until it is
/// authenticated. The master stays in the background afterwards.
fn start_master(target: &str) -> Result<ControlSocket> {
    // /tmp keeps the socket path well under the 104-byte limit on macOS;
    // the directory itself is private to this user.
    let base = if cfg!(target_os = "macos") {
        PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    let dir = tempfile::Builder::new()
        .prefix("pinel-ssh-")
        .tempdir_in(base)
        .context("could not create a directory for the ssh control socket")?;
    let path = dir.path().join("cm");

    // The backgrounded master keeps any pipe it inherits open, which would
    // make waiting on its output hang, so its stderr goes to a file.
    let log_path = dir.path().join("connect.log");
    let log = std::fs::File::create(&log_path).context("could not create the ssh log")?;

    let mut cmd = master_command(&path, target);
    super::askpass::configure(&mut cmd);
    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .status()
        .with_context(|| format!("failed to launch ssh for {target}"))?;

    if !status.success() {
        let stderr = std::fs::read_to_string(&log_path).unwrap_or_default();
        let stderr = stderr.trim();
        if stderr.is_empty() {
            bail!("could not connect to {target}");
        }
        bail!("could not connect to {target}: {stderr}");
    }

    Ok(ControlSocket { _dir: dir, path })
}

/// The command that authenticates and leaves a master listening on `socket`.
fn master_command(socket: &Path, target: &str) -> Command {
    let mut cmd = Command::new("ssh");
    cmd.arg("-o")
        .arg("ControlMaster=yes")
        .arg("-o")
        .arg(control_path_option(socket))
        .arg("-o")
        .arg("ControlPersist=yes")
        .arg("-o")
        .arg(format!("ConnectTimeout={CONNECT_TIMEOUT_SECS}"))
        .arg("-o")
        .arg(format!("ServerAliveInterval={SERVER_ALIVE_INTERVAL_SECS}"))
        .arg("-o")
        .arg(format!("ServerAliveCountMax={SERVER_ALIVE_COUNT_MAX}"))
        .arg("--")
        .arg(target)
        .arg("true");
    cmd
}

/// Sends `operation` (such as `check` or `exit`) to the master on `socket`.
fn control_command(socket: &Path, target: &str, operation: &str) -> Command {
    let mut cmd = Command::new("ssh");
    cmd.arg("-o")
        .arg(control_path_option(socket))
        .arg("-O")
        .arg(operation)
        .arg("--")
        .arg(target);
    cmd
}

/// An `ssh` call running `remote_command`, through the master on `control`
/// when there is one.
///
/// It never prompts: with a master the user has already authenticated, and
/// if the master is gone the call should fail fast rather than wait on a
/// password nobody can see.
fn ssh_command(control: Option<&Path>, target: &str, remote_command: &str) -> Command {
    let mut cmd = Command::new("ssh");
    if let Some(socket) = control {
        cmd.arg("-o")
            .arg("ControlMaster=no")
            .arg("-o")
            .arg(control_path_option(socket))
            .arg("-o")
            .arg("BatchMode=yes");
    }
    cmd.arg("--").arg(target).arg(remote_command);
    cmd
}

/// `ControlPath=<socket>`, with `%` doubled since ssh expands `%` tokens in it.
fn control_path_option(socket: &Path) -> String {
    format!(
        "ControlPath={}",
        socket.to_string_lossy().replace('%', "%%")
    )
}

fn validate_target(target: &str) -> Result<()> {
    if target.trim().is_empty() {
        bail!("ssh target is empty");
    }
    if target.starts_with('-') {
        bail!("ssh target {target:?} must not start with '-'");
    }
    if target.chars().any(|c| c.is_whitespace() || c.is_control()) {
        bail!("ssh target {target:?} must not contain whitespace or control characters");
    }
    Ok(())
}

fn ensure_success(output: Output, context: &str) -> Result<()> {
    if output.status.success() {
        return Ok(());
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        bail!("{context}");
    }

    bail!("{context}: {stderr}");
}

fn ensure_success_bytes(output: Output, context: &str) -> Result<Vec<u8>> {
    if output.status.success() {
        return Ok(output.stdout);
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        bail!("{context}");
    }

    bail!("{context}: {stderr}");
}

fn ensure_success_with_stdout(output: Output, context: &str) -> Result<String> {
    if output.status.success() {
        return String::from_utf8(output.stdout).context("ssh output was not valid UTF-8");
    }

    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stderr.is_empty() {
        bail!("{context}");
    }

    bail!("{context}: {stderr}");
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn ssh_command_puts_double_dash_before_the_target() {
        let cmd = ssh_command(None, "user@host", "true");

        assert_eq!(cmd.get_program(), "ssh");
        assert_eq!(args(&cmd), ["--", "user@host", "true"]);
    }

    #[test]
    fn ssh_command_keeps_an_option_looking_target_as_a_plain_argument() {
        // validate_target rejects this first, but the command must be safe on its own too.
        let cmd = ssh_command(None, "-oProxyCommand=touch /tmp/pwned", "true");

        let args = args(&cmd);
        assert_eq!(args[0], "--");
        assert_eq!(args[1], "-oProxyCommand=touch /tmp/pwned");
    }

    #[test]
    fn test_ssh_command_reuses_the_master_without_prompting() {
        let cmd = ssh_command(Some(Path::new("/tmp/pinel-ssh-x/cm")), "user@host", "true");

        assert_eq!(
            args(&cmd),
            [
                "-o",
                "ControlMaster=no",
                "-o",
                "ControlPath=/tmp/pinel-ssh-x/cm",
                "-o",
                "BatchMode=yes",
                "--",
                "user@host",
                "true"
            ]
        );
    }

    #[test]
    fn test_master_command_persists_and_keeps_the_target_after_double_dash() {
        let args = args(&master_command(Path::new("/tmp/s"), "user@host"));

        assert!(args.contains(&"ControlMaster=yes".to_string()));
        assert!(args.contains(&"ControlPersist=yes".to_string()));
        assert!(args.contains(&"ControlPath=/tmp/s".to_string()));
        assert!(args.iter().any(|a| a.starts_with("ServerAliveInterval=")));
        assert_eq!(args[args.len() - 3..], ["--", "user@host", "true"]);
    }

    #[test]
    fn test_control_command_sends_the_operation_to_the_socket() {
        let args = args(&control_command(Path::new("/tmp/s"), "user@host", "exit"));

        assert_eq!(
            args,
            ["-o", "ControlPath=/tmp/s", "-O", "exit", "--", "user@host"]
        );
    }

    #[test]
    fn test_control_path_option_escapes_percent_tokens() {
        assert_eq!(
            control_path_option(Path::new("/tmp/50%/cm")),
            "ControlPath=/tmp/50%%/cm"
        );
    }

    #[test]
    fn validate_target_accepts_normal_targets() {
        for target in [
            "host",
            "user@host",
            "user@192.168.1.5",
            "user@[::1]",
            "ssh://user@host:2222",
            "my-alias",
        ] {
            assert!(
                validate_target(target).is_ok(),
                "{target} should be accepted"
            );
        }
    }

    #[test]
    fn validate_target_rejects_empty_option_like_and_whitespace_targets() {
        for target in [
            "",
            "   ",
            "-oProxyCommand=id",
            "-v",
            "host name",
            "host\nname",
            "host\0",
        ] {
            assert!(
                validate_target(target).is_err(),
                "{target:?} should be rejected"
            );
        }
    }

    #[test]
    fn connect_rejects_a_bad_target_before_running_ssh() {
        let error = SshSession::connect("-oProxyCommand=id").err().expect("must fail");

        assert!(error.to_string().contains("must not start with '-'"));
    }

    #[test]
    fn shell_quote_wraps_and_escapes_single_quotes() {
        assert_eq!(shell_quote("plain"), "'plain'");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), r#"'it'\''s'"#);
        assert_eq!(shell_quote("$(id) `id` ; &"), "'$(id) `id` ; &'");
    }

    // The tests below talk to a real SSH server, so they only run on request:
    //
    //   PINEL_TEST_SSH_TARGET=user@host cargo test --bin pinel ssh:: -- --ignored
    //
    // The target must accept non-interactive (key based) logins. They only
    // create and delete files inside a fresh temporary directory on the host.

    fn live_session() -> Option<SshSession> {
        let target = std::env::var("PINEL_TEST_SSH_TARGET").ok()?;
        Some(SshSession::connect(&target).expect("connect to PINEL_TEST_SSH_TARGET"))
    }

    fn remote_tempdir(session: &SshSession) -> PathBuf {
        let out = session.run_ssh_capture("mktemp -d").expect("mktemp -d on remote");
        PathBuf::from(out.trim())
    }

    fn sample_bytes() -> Vec<u8> {
        // Every byte value, repeated, to prove the transfer is binary safe.
        (0..=255u8).cycle().take(256 * 40).collect()
    }

    #[test]
    #[ignore = "needs PINEL_TEST_SSH_TARGET"]
    fn live_upload_then_download_roundtrips_tricky_file_names() {
        let Some(session) = live_session() else {
            panic!("set PINEL_TEST_SSH_TARGET")
        };
        let remote_dir = remote_tempdir(&session);
        let local = tempfile::tempdir().unwrap();
        let data = sample_bytes();

        for name in [
            "plain.bin",
            "with space.bin",
            "it's.bin",
            "dollar$(id).bin",
            "semi;colon&amp.bin",
            "uni\u{e9}.bin",
        ] {
            let source = local.path().join("source");
            std::fs::write(&source, &data).unwrap();
            let remote = remote_dir.join(name);

            session
                .upload_file(&source, &remote)
                .unwrap_or_else(|e| panic!("upload {name}: {e:#}"));

            let back = local.path().join("back");
            session
                .download_file(&remote, &back)
                .unwrap_or_else(|e| panic!("download {name}: {e:#}"));
            assert_eq!(
                std::fs::read(&back).unwrap(),
                data,
                "{name} changed in transit"
            );
        }

        let listing = session.read_dir(&remote_dir).unwrap();
        assert_eq!(listing.len(), 6);
        session
            .run_ssh_capture(&format!(
                "rm -rf {}",
                shell_quote(&remote_dir.to_string_lossy())
            ))
            .unwrap();
    }

    #[test]
    #[ignore = "needs PINEL_TEST_SSH_TARGET"]
    fn live_upload_replaces_an_existing_longer_file() {
        let Some(session) = live_session() else {
            panic!("set PINEL_TEST_SSH_TARGET")
        };
        let remote_dir = remote_tempdir(&session);
        let local = tempfile::tempdir().unwrap();
        let remote = remote_dir.join("file.txt");

        let long = local.path().join("long");
        std::fs::write(&long, "a much longer original body").unwrap();
        session.upload_file(&long, &remote).unwrap();
        let short = local.path().join("short");
        std::fs::write(&short, "short").unwrap();
        session.upload_file(&short, &remote).unwrap();

        let back = local.path().join("back");
        session.download_file(&remote, &back).unwrap();
        assert_eq!(std::fs::read_to_string(&back).unwrap(), "short");
        session
            .run_ssh_capture(&format!(
                "rm -rf {}",
                shell_quote(&remote_dir.to_string_lossy())
            ))
            .unwrap();
    }

    #[test]
    #[ignore = "needs PINEL_TEST_SSH_TARGET"]
    fn live_failed_download_reports_the_error_and_leaves_no_local_file() {
        let Some(session) = live_session() else {
            panic!("set PINEL_TEST_SSH_TARGET")
        };
        let remote_dir = remote_tempdir(&session);
        let local = tempfile::tempdir().unwrap();
        let target = local.path().join("never-created");

        let error = session
            .download_file(&remote_dir.join("missing.txt"), &target)
            .expect_err("missing file must fail");

        assert!(
            error.to_string().contains("ssh download failed"),
            "{error:#}"
        );
        assert!(!target.exists());
        session
            .run_ssh_capture(&format!(
                "rm -rf {}",
                shell_quote(&remote_dir.to_string_lossy())
            ))
            .unwrap();
    }

    #[test]
    #[ignore = "needs PINEL_TEST_SSH_TARGET"]
    fn live_failed_upload_reports_the_error() {
        let Some(session) = live_session() else {
            panic!("set PINEL_TEST_SSH_TARGET")
        };
        let remote_dir = remote_tempdir(&session);
        let local = tempfile::tempdir().unwrap();
        let source = local.path().join("source");
        std::fs::write(&source, vec![7u8; 2_000_000]).unwrap();

        let error = session
            .upload_file(&source, &remote_dir.join("no-such-dir").join("file.txt"))
            .expect_err("missing directory must fail");

        assert!(error.to_string().contains("ssh upload failed"), "{error:#}");
        session
            .run_ssh_capture(&format!(
                "rm -rf {}",
                shell_quote(&remote_dir.to_string_lossy())
            ))
            .unwrap();
    }

    #[test]
    #[ignore = "needs PINEL_TEST_SSH_TARGET"]
    fn live_large_file_roundtrips() {
        let Some(session) = live_session() else {
            panic!("set PINEL_TEST_SSH_TARGET")
        };
        let remote_dir = remote_tempdir(&session);
        let local = tempfile::tempdir().unwrap();
        let data: Vec<u8> = (0..20_000_000u32).map(|i| (i % 251) as u8).collect();
        let source = local.path().join("source");
        std::fs::write(&source, &data).unwrap();
        let remote = remote_dir.join("big.bin");

        session.upload_file(&source, &remote).unwrap();
        let back = local.path().join("back");
        session.download_file(&remote, &back).unwrap();

        assert!(
            std::fs::read(&back).unwrap() == data,
            "20 MB file changed in transit"
        );
        session
            .run_ssh_capture(&format!(
                "rm -rf {}",
                shell_quote(&remote_dir.to_string_lossy())
            ))
            .unwrap();
    }
}
