---
title: Pinel Documentation
description: Learn how to install, configure, and use Pinel.
---

# 1. Introduction

## 1.1 What is Pinel?

Pinel is a code-editor written using the Rust programming language as well as the popular [Iced Library](https://iced.rs/) for GUI rendering.
Pinel aims to bridge some gaps between Visual Studio Code as well as editors like Neovim and Helix by being really fast and extremely customizable.

## 1.2 Why use it / key concepts

If you've ever found:
- VSCode (Visual Studio Code) too slow or too much of a gimmick
- Neovim/Vim a bit too complicated (too high of a learning curve)

And if you wanted an editor that just gets things done without throwing everything at you, Pinel might be a good choice. It is in no means a fully fledged editor that I recommend you switch over to, but it is in a decently okay state that you could use for testing and such.

Here are some of the features that are currently working in Pinel:
- Integrated terminal support
    - If you use MacOS, your `zsh` terminal works perfectly fine in Pinel using the `iced-term` package for Rust
    - Windows builds are available too, but they're newer and less tested than macOS and Linux
- LSP (Language Server Protocol) support
    - Out-of-the-box LSP support for Rust (rust-analzyer), Python (), Go, C/C++, and more!
    - Supports Autocomplete, and Hover Documentation
    - De-loads LSP for inactive files (especially useful for rust-analyzer due to memory intensity)
- Custom theming
    - By using Lua you are able to theme your code-editor to your liking
    - Soon to have internal API that can be called using Lua for scripting
- Wakatime support
    - Enjoy tracking time? Or part of Hack Club?
    - Set your own Wakatime URL and API key to send heartbeats to any server of your choice
    - Uses wakatime-cli

## 1.3 Architecture

Pinel uses [Iced](https://iced.rs) for the GUI rendering due to its support for ligatures (allows uses to use nerd fonts), [iced-code-editor](https://github.com/LuDog71FR/iced-code-editor) for core features such as LSP support and line numbers, [iced-term](https://github.com/Harzu/iced_term) for integrated terminal support as well as many other packages and their functions mentioned under the [CREDITS.md](https://github.com/kashsuks/Pinel/blob/master/CREDITS.md) file for Pinel. Go check them out!

# 2. Getting Started

Every release ships prebuilt binaries for:
- macOS: Apple Silicon (M1 and newer) and Intel
- Linux: x86_64 and ARM64
- Windows: x86_64

You can also install Pinel with [Homebrew](https://github.com/kashsuks/homebrew-tap) on macOS, from [Crates.io](https://crates.io/crates/pinel), or, on Arch Linux, from the [AUR](https://aur.archlinux.org/packages/pinel-bin).

There is planned support in the future for the following:
- Winget/Chocolatey (Windows)
- `.deb`/`.rpm` packages for other Linux distros

## 2.1 macOS

Lucky for you, I develop on macOS, therefore every version (Stable, Dev, Alpha, etc) is guaranteed to have every feature on macOS. There have been plans to ship a .DMG file so users can install easily, however that requires `Gatekeeper` access for Mac, meaning I would need a developer account.

The easiest way to install is the install script. Paste this in your terminal:
```bash
curl -fsSL https://pinel.netlify.app/install.sh | sh
```
The script detects whether you're on Apple Silicon or Intel, downloads the matching binary and installs it to `~/.local/bin/pinel`.

You can also download the binary from the [latest release](https://github.com/kashsuks/Pinel/releases/latest): `pinel-macos-arm64` for Apple Silicon (M1 and newer) or `pinel-macos-x86_64` for Intel Macs.

Due to the extra security that macOS has for unverified apps, you will need to grant the app some permissions (that Gatekeeper would otherwise give by default). Here are the steps to follow:
- Copy the path of your download
- Go to your terminal of choice and type in `chmod +x <the path to the download>`
- Then run `./pinel-macos-arm64` (or `./pinel-macos-x86_64` on Intel)

*Optional*: You can also add this binary to your `$PATH` if you would like to just run it as `pinel`

With [Homebrew](https://brew.sh), you can install Pinel from its tap instead. It picks the right binary for your Mac and skips the Gatekeeper steps above:
```bash
brew install kashsuks/tap/pinel
```

## 2.2 Windows

Download `pinel-windows-x86_64.exe` from the [latest release](https://github.com/kashsuks/Pinel/releases/latest) and run it.

The app isn't signed yet, so Windows may show "Windows protected your PC" the first time. Click **More info**, then **Run anyway**.

Windows builds are new and less tested than macOS and Linux. If something breaks, please [open an issue](https://github.com/kashsuks/Pinel/issues).

**There is no active option for Winget or Chocolatey however they are in the works.**

## 2.3 Linux

The easiest way to install on Linux is with the install script:
```bash
curl -fsSL https://pinel.netlify.app/install.sh | sh
```
The script automatically detects your architecture, downloads the correct binary, checks it against the release's `SHA256SUMS`, installs it to `~/.local/bin/pinel` and adds Pinel to your app launcher.

The Linux binaries need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and later) and nothing else; audio support is built in. On musl distros like Alpine, or older glibc, the script offers to build from source with Cargo instead.

On Arch Linux, you can also install from the AUR; see [Package managers](#2-4-package-managers).

Alternatively, grab the binary directly from the [latest release](https://github.com/kashsuks/Pinel/releases/latest):

- **x86_64 (most desktops/servers):** `pinel-linux-x86_64`
- **ARM64 (Raspberry Pi, ARM servers):** `pinel-linux-arm64`

Once downloaded, run `chmod +x <path of the download>` and then `./<path of the download>` to make it executable and launch it. To verify the download, compare `sha256sum <path of the download>` with the matching line in `SHA256SUMS` from the same release.

### Install script options

```bash
# Install a specific release
curl -fsSL https://pinel.netlify.app/install.sh | PINEL_VERSION=v0.12.0 sh

# Install somewhere other than ~/.local/bin
curl -fsSL https://pinel.netlify.app/install.sh | PINEL_INSTALL_DIR="$HOME/bin" sh

# Uninstall (removes the binary and launcher entry)
curl -fsSL https://pinel.netlify.app/install.sh | sh -s -- --uninstall
```

`PINEL_NO_DESKTOP=1` skips the launcher entry, and `PINEL_BUILD_FROM_SOURCE=1` builds with Cargo without asking when no prebuilt binary fits your system. These work on macOS too.

## 2.4 Package managers

Pinel currently has support through the following package managers:

- [Homebrew](https://github.com/kashsuks/homebrew-tap) (macOS)
```bash
brew install kashsuks/tap/pinel
```

- [Crates.io](https://crates.io/crates/pinel) (needs Rust 1.88+; on Linux also a C compiler, `pkg-config` and the ALSA headers: `libasound2-dev` on Debian/Ubuntu, `alsa-lib-devel` on Fedora)
```bash
cargo install pinel --locked
```

- [Arch Linux User Repository](https://aur.archlinux.org/packages/pinel-bin) (x86_64 and ARM64): [`pinel-bin`](https://aur.archlinux.org/packages/pinel-bin) is the prebuilt binary, [`pinel`](https://aur.archlinux.org/packages/pinel) builds from source
```bash
# Prebuilt binary
yay -S pinel-bin    # or: paru -S pinel-bin
# Or build from source
yay -S pinel
```
Without an AUR helper:
```bash
git clone https://aur.archlinux.org/pinel-bin.git
cd pinel-bin
makepkg -si
```

## 3. Internal API

### 3.1 Supported Clients

The only supported client as of now would be using `lua` to invoke the API functions. Support for other languages such as `python` or `javascript` are plans for the future.

*Note*: All configurations must be done through `pinel/init.lua` and the `pinel` folder being located in the dotfiles of your device

### pinel.theme.use_builtin(name)

This function allows you to use one of the builtin themes supported by pinel. They are:
- Nord
- TokyoNight
- ...

Example:
```lua
pinel.theme.use_builtin("Nord")
```
Having this line of code in the `init.lua` file will make sure that the theme is *Nord* by default

### pinel.theme.set_color(name, hex)

Allows you to override a named UI or editor colour slot with hex colour.

Params:
- `name`: Name of the ui component
- `hex`: Hex value for the override

Example:
```lua
pinel.theme.set_color("bg_status_bar", "#101722")
pinel.theme.set_color("editor.current_line_highlight", "#7aa2f733")
```

All of the options for `name` are listed [here](https://github.com/kashsuks/Pinel/blob/master/examples/init.lua)

### pinel.ui.show_sidebar(visible)

Boolean that enables or disables the sidebar on startup

Example:
```lua
pinel.ui.show_sidebar(false)
```
It can also be set to `true`

### pinel.ui.set_sidebar_width(width)

Sets the sidebar width in pixels on startup. Width is clamped to the editors allowed range.

**Allowed range is 20px - 120px**

Example
```lua
pinel.ui.set_sidebar_width(100.0)
```

*TODO*: Not allow the user to exceed these bounds/have a reminder that they cannot

### Extra Resources

A full example file is located [here](https://github.com/kashsuks/Pinel/blob/master/examples/init.lua) that you may refer to.

## 4 Basic Commands

In there future, the scripting API written for Lua will support custom keybinds and macros as well as a UI system for bindings.

### 4.1 Opening

You can either open a file or a whole folder. These are the commands.

- `Command/Control + O`: Opening a specific file
- `Command/Control + Shift + O`: Opening a folder

The command palette is useful since it allows you to control almost everything by just typing it in. Here is how to access it.

- `Command/Control + Shift + P`: Opens the command palette