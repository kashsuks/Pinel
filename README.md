<h1 align="center">
  <img width="420" alt="Pinel" src="https://github.com/user-attachments/assets/4c7c65c7-5afb-4e1d-affb-1d3e02746671" />
</h1>

<p align="center">A fast, open-source code editor with no config needed.</p>

<p align="center">
  <a href="https://crates.io/crates/pinel"><img alt="crates.io" src="https://img.shields.io/crates/v/pinel.svg"></a>
  <a href="https://github.com/kashsuks/pinel/actions/workflows/test.yml"><img alt="Tests" src="https://github.com/kashsuks/pinel/actions/workflows/test.yml/badge.svg"></a>
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-blue.svg"></a>
</p>

<p align="center">
  <img alt="Editing a Rust file in Pinel" src="DOCS/images/editor.png" width="800" />
</p>

<p align="center">
  <img alt="Fuzzy file finder" src="DOCS/images/file-finder.png" width="800" />
</p>

## Install

### Install script (macOS and Linux)

```bash
curl -fsSL https://pinel.netlify.app/install.sh | sh
```

It downloads the right binary for your system, checks it against the release's `SHA256SUMS`, and installs it to `~/.local/bin/pinel`. On Linux it also adds Pinel to your app launcher. Options:

```bash
# Install a specific release
curl -fsSL https://pinel.netlify.app/install.sh | PINEL_VERSION=v0.12.0 sh

# Install somewhere else
curl -fsSL https://pinel.netlify.app/install.sh | PINEL_INSTALL_DIR="$HOME/bin" sh

# Uninstall
curl -fsSL https://pinel.netlify.app/install.sh | sh -s -- --uninstall
```

`PINEL_NO_DESKTOP=1` skips the launcher entry. If no prebuilt binary fits your system (for example musl distros like Alpine, or glibc older than 2.35), the script offers to build from source with Cargo instead; set `PINEL_BUILD_FROM_SOURCE=1` to do that without being asked.

### Homebrew (macOS)

```bash
brew install kashsuks/tap/pinel
```

### Arch Linux (AUR)

[`pinel-bin`](https://aur.archlinux.org/packages/pinel-bin) installs the prebuilt binary, and [`pinel`](https://aur.archlinux.org/packages/pinel) builds from source. Both support x86_64 and ARM64.

```bash
yay -S pinel-bin    # or: paru -S pinel-bin
yay -S pinel        # build from source
```

Without an AUR helper:

```bash
git clone https://aur.archlinux.org/pinel-bin.git
cd pinel-bin
makepkg -si
```

### Cargo (any platform)

Needs Rust 1.88 or newer. On Linux you also need a C compiler, `pkg-config` and the ALSA headers (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora, `alsa-lib` on Arch).

```bash
cargo install pinel --locked
```

### Prebuilt binaries

Every [release](https://github.com/kashsuks/pinel/releases/latest) has binaries for macOS (Apple Silicon and Intel), Linux (x86_64 and ARM64) and Windows (x86_64), plus a `SHA256SUMS` file to verify them.

- **Linux:** download `pinel-linux-x86_64` or `pinel-linux-arm64`, then `chmod +x` it and run it. It needs glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later) and nothing else; audio support is built in.
- **macOS:** download `pinel-macos-arm64` (Apple Silicon) or `pinel-macos-x86_64` (Intel), then `chmod +x` it and run it. Homebrew or the install script are easier.
- **Windows:** download `pinel-windows-x86_64.exe` and run it. The build isn't signed yet, so choose **More info → Run anyway** if SmartScreen warns you.

Run `pinel .` to open the current folder.

## Features

- Vim motions
- Fuzzy finder and command palette
- LSP support (Rust, Python, TS/JS, Go, Lua)
- Git integration
- Built-in terminal
- AI chat with your own API key, or your Claude or ChatGPT account ([setup](DOCS/AI_CHAT_ACCOUNTS.md))
- Themes and Lua config in `~/.config/pinel/`
- Remote folders over SSH, from the command palette or `pinel connect user@host` ([guide](DOCS/REMOTE_SSH.md))

## Customization

See the [configuration and plugin guide](DOCS/CUSTOMIZATION.md) or
[start with a custom theme](DOCS/CODE_EDITOR_COLOR_CUSTOMIZATION.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Questions go in [Discussions](https://github.com/kashsuks/pinel/discussions).

## License

[GPL-3.0](LICENSE)
