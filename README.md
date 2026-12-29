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

```bash
curl -fsSL https://pinel.netlify.app/install.sh | bash
```

On macOS, with Homebrew:

```bash
brew install kashsuks/tap/pinel
```

Or with Cargo (Rust 1.88+):

```bash
cargo install pinel --locked
```

Prebuilt binaries for macOS (Apple Silicon and Intel), Linux (x86_64 and arm64) and Windows (x86_64) are on the [releases page](https://github.com/kashsuks/pinel/releases/latest). On Windows, download `pinel-windows-x86_64.exe` and run it; the build isn't signed yet, so choose **More info → Run anyway** if SmartScreen warns you. The Linux binaries need glibc 2.35 or newer (Ubuntu 22.04, Debian 12 and later) and nothing else; audio support is built in. Building from source on Linux needs the ALSA headers (`libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora).

On Arch Linux, install `pinel-bin` (prebuilt) or `pinel` (built from source) from the AUR.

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
