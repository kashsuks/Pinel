# Work on a remote host over SSH

Pinel can open a folder on another machine and work in it like a local
one. The file tree lists the remote folder, and files open and save on the
host itself. Nothing is copied to a temporary file and nothing needs to be
installed on the host.

Pinel uses the `ssh` already on your machine, so your `~/.ssh/config`,
agent, keys, `ProxyJump` and `known_hosts` all work as they do in a
terminal.

## Connect

From inside Pinel:

1. Open the command palette (`Cmd/Ctrl+Shift+P`) and run
   **Connect to Remote Host...**, or press **Connect to Remote Host...** on the
   welcome screen.
2. Type a target or pick one from the list:
   - `user@host`
   - `host:port` (Pinel passes it to ssh as `ssh://host:port`)
   - a `Host` alias from `~/.ssh/config`

   Hosts you connected to before are listed first.
3. Pick a folder. The input starts at your remote home folder and suggests
   subfolders as you type. `~/src` and paths relative to home work too.
   Folders you opened before on that host are listed below.

From a terminal:

```sh
pinel connect user@host            # asks which folder to open
pinel connect devbox ~/src/app     # opens that folder straight away
```

The welcome screen also lists recent remote folders, so you can open one
in a single click.

## Passwords and host keys

You sign in once per connection. If the host wants a password, a key
passphrase or confirmation of a new host key, Pinel shows a dialog
(`osascript` on macOS, `zenity` or `kdialog` on Linux). Every later action
reuses the same connection (an OpenSSH `ControlMaster` socket), so there
are no more prompts and each action skips the SSH handshake.

## While connected

- The status bar shows `SSH: user@host` on the left. Click it for
  **Open Folder on Remote Host...**, **Reconnect** and **Disconnect**. The
  same commands are in the command palette.
- The window title and tab tooltips show the host, e.g.
  `main.rs — user@host`.
- New file, new folder, rename and delete in the file tree work on the
  host. Remote files can't go to the trash, so delete asks first and then
  deletes for good.
- Saves are atomic. Pinel writes the new contents to `<file>.pinel-tmp`
  next to the file and only moves it over the original once every byte has
  arrived, keeping the original's permissions. If the connection drops
  mid-save, the original file is left untouched.
- Every remote call runs in the background, so a slow link never freezes
  the editor.

## If the connection drops

Pinel checks the connection every few seconds. When it drops, the status
bar item turns red and says *disconnected*. Your tabs stay open with their
unsaved changes, and autosave waits. Choose **Reconnect** to connect again
(you may be asked for your password again). Your edits are kept and pending
autosaves go out once the connection is back.

**Disconnect** returns the window to the local machine. It is refused while
a remote tab has unsaved changes. Save those tabs, or close them to discard
the changes. Connecting is refused in the same way while a local tab has
unsaved changes, because the window switches over to the host.

## Not available on a remote host yet

These still work only on local folders. They will be added later:

- the integrated terminal (it opens on your machine)
- workspace search and git
- language servers (completion, hover, go to definition)
- previews of images, audio and video
- Save As, and opening local files or folders (disconnect first)
- port forwarding, containers and WSL

## Platform notes

- Shared connections need OpenSSH's `ControlMaster`, which Windows' OpenSSH
  doesn't support. On Windows each action makes its own connection, so use
  key-based login there.
- The host needs a POSIX shell with `cat`, `find`, `mv`, `stat` and `wc`.
  Any Linux, macOS or BSD system has these.
- Saving over a symlink replaces the link with a regular file.
- `Include` lines in `~/.ssh/config` aren't followed when Pinel suggests
  hosts, but ssh still follows them when connecting.

## Testing against a real host

The SSH tests that need a server are skipped by default. To run them,
use a host that accepts key-based login:

```sh
PINEL_TEST_SSH_TARGET=user@host cargo test --bin pinel ssh:: -- --ignored
```

They only create and delete files inside a fresh temporary folder on the
host.
