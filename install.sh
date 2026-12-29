#!/bin/sh
# Installs Pinel from a GitHub release. Written for POSIX sh so it works with
# `curl ... | sh` on systems where sh is dash (Debian, Ubuntu) as well as bash.
#
# Usage:
#   install.sh               install the latest release
#   install.sh --uninstall   remove Pinel and its launcher entry
#
# Environment:
#   PINEL_VERSION=v0.12.0      install this release instead of the latest
#   PINEL_INSTALL_DIR=<dir>    where to put the binary (default ~/.local/bin)
#   PINEL_NO_DESKTOP=1         skip the Linux app launcher entry
#   PINEL_BUILD_FROM_SOURCE=1  build with cargo without asking when no
#                              prebuilt binary fits this system
set -eu

REPO="${PINEL_REPO:-kashsuks/pinel}"
BIN_NAME="pinel"
INSTALL_DIR="${PINEL_INSTALL_DIR:-${HOME}/.local/bin}"
DATA_HOME="${XDG_DATA_HOME:-${HOME}/.local/share}"
DESKTOP_FILE="${DATA_HOME}/applications/${BIN_NAME}.desktop"
ICON_FILE="${DATA_HOME}/icons/hicolor/24x24/apps/${BIN_NAME}.png"
MIN_GLIBC="2.35"
TMP_DIR=""
INSTALLED_BIN=""

if [ -n "${PINEL_VERSION:-}" ]; then
  REQUESTED_TAG="v${PINEL_VERSION#v}"
  API_URL="https://api.github.com/repos/${REPO}/releases/tags/${REQUESTED_TAG}"
else
  REQUESTED_TAG=""
  API_URL="https://api.github.com/repos/${REPO}/releases/latest"
fi

log() {
  printf '%s\n' "$*" >&2
}

fail() {
  log "error: $*"
  exit 1
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1 || fail "missing required command: $1"
}

cleanup() {
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

make_tmp_dir() {
  if [ -z "$TMP_DIR" ]; then
    TMP_DIR="$(mktemp -d)"
    trap cleanup EXIT INT TERM
  fi
}

# Succeeds when version $1 is at least version $2 (major.minor).
version_at_least() {
  have_major="${1%%.*}"
  have_minor="${1#*.}"
  have_minor="${have_minor%%.*}"
  want_major="${2%%.*}"
  want_minor="${2#*.}"
  want_minor="${want_minor%%.*}"
  [ "$have_major" -gt "$want_major" ] || \
    { [ "$have_major" -eq "$want_major" ] && [ "$have_minor" -ge "$want_minor" ]; }
}

detect_target() {
  OS="$(uname -s)"
  arch="$(uname -m)"

  case "$OS" in
    Linux)
      case "$arch" in
        x86_64|amd64) TARGET="linux-x86_64" ;;
        aarch64|arm64) TARGET="linux-arm64" ;;
        *) fail "unsupported Linux architecture: $arch" ;;
      esac
      ;;
    Darwin)
      case "$arch" in
        x86_64) TARGET="macos-x86_64" ;;
        arm64) TARGET="macos-arm64" ;;
        *) fail "unsupported macOS architecture: $arch" ;;
      esac
      ;;
    *)
      fail "unsupported operating system: $OS (on Windows, download pinel-windows-x86_64.exe from https://github.com/${REPO}/releases/latest)"
      ;;
  esac
}

# The Linux binaries are built against glibc $MIN_GLIBC. Sets
# PREBUILT_PROBLEM and fails when they can't run here.
check_linux_runtime() {
  if ls /lib/ld-musl-* >/dev/null 2>&1 || \
     { command -v ldd >/dev/null 2>&1 && ldd --version 2>&1 | grep -qi musl; }; then
    PREBUILT_PROBLEM="this system uses musl libc (e.g. Alpine), and the prebuilt Linux binaries need glibc"
    return 1
  fi

  glibc="$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc //p' || true)"
  if [ -n "$glibc" ] && ! version_at_least "$glibc" "$MIN_GLIBC"; then
    PREBUILT_PROBLEM="this system has glibc ${glibc}, and the prebuilt Linux binaries need glibc ${MIN_GLIBC} or newer"
    return 1
  fi
}

fetch_release_metadata() {
  RELEASE_JSON="$(curl -fsSL \
    -H "Accept: application/vnd.github+json" \
    -H "X-GitHub-Api-Version: 2022-11-28" \
    "$API_URL")" || {
    if [ -n "$REQUESTED_TAG" ]; then
      fail "release ${REQUESTED_TAG} not found (see https://github.com/${REPO}/releases)"
    fi
    fail "failed to fetch latest release metadata from $API_URL"
  }

  RELEASE_TAG="$(printf '%s\n' "$RELEASE_JSON" \
    | grep -m1 '"tag_name":' \
    | sed -E 's/.*"tag_name": ?"([^"]+)".*/\1/')"
  [ -n "$RELEASE_TAG" ] || fail "could not determine the release version"
  RELEASE_VERSION="${RELEASE_TAG#v}"
}

asset_urls() {
  printf '%s\n' "$RELEASE_JSON" \
    | grep '"browser_download_url":' \
    | sed -E 's/.*"browser_download_url": ?"([^"]+)".*/\1/'
}

# Prints the download URL of the first release asset named exactly
# pinel-<target>, pinel-<target>.tar.gz, .tgz or .zip.
find_asset_url() {
  asset_urls \
    | grep -E "/${BIN_NAME}-${TARGET}(\.tar\.gz|\.tgz|\.zip)?\$" \
    | head -n 1
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    fail "need sha256sum or shasum to verify the download"
  fi
}

# Checks $1 (saved as $2) against the release's SHA256SUMS. Releases made
# before checksums were published are installed with a warning.
verify_checksum() {
  file="$1"
  name="$2"
  sums_url="$(asset_urls | grep -E '/SHA256SUMS$' | head -n 1 || true)"
  if [ -z "$sums_url" ]; then
    log "warning: release ${RELEASE_TAG} has no SHA256SUMS; skipping checksum verification"
    return 0
  fi

  sums_path="${TMP_DIR}/SHA256SUMS"
  curl -fsSL "$sums_url" -o "$sums_path" || fail "failed to download $sums_url"
  expected="$(awk -v n="$name" '$2 == n || $2 == "*" n {print $1; exit}' "$sums_path")"
  [ -n "$expected" ] || fail "${name} is not listed in the release's SHA256SUMS"

  actual="$(sha256_of "$file")"
  if [ "$actual" != "$expected" ]; then
    fail "checksum mismatch for ${name} (expected ${expected}, got ${actual}); not installing"
  fi
  log "verified checksum for ${name}"
}

download_from_release() {
  asset_url="$(find_asset_url || true)"
  [ -n "$asset_url" ] || return 1

  make_tmp_dir
  asset_name="${asset_url##*/}"
  archive_path="${TMP_DIR}/${asset_name}"
  log "downloading ${BIN_NAME} ${RELEASE_VERSION} for ${TARGET}..."
  curl -fsSL "$asset_url" -o "$archive_path" || fail "failed to download $asset_url"
  verify_checksum "$archive_path" "$asset_name"

  extract_dir="${TMP_DIR}/extract"
  mkdir -p "$extract_dir"
  case "$asset_name" in
    *.tar.gz|*.tgz)
      tar -xzf "$archive_path" -C "$extract_dir"
      binary_path="$(find "$extract_dir" -type f -name "${BIN_NAME}*" ! -name '*.*' | head -n 1)"
      ;;
    *.zip)
      need_cmd unzip
      unzip -oq "$archive_path" -d "$extract_dir"
      binary_path="$(find "$extract_dir" -type f -name "${BIN_NAME}*" ! -name '*.*' | head -n 1)"
      ;;
    *)
      binary_path="$archive_path"
      ;;
  esac
  [ -n "$binary_path" ] || fail "downloaded asset did not contain a ${BIN_NAME} binary"

  mkdir -p "$INSTALL_DIR"
  install -m 755 "$binary_path" "${INSTALL_DIR}/${BIN_NAME}"
  INSTALLED_BIN="${INSTALL_DIR}/${BIN_NAME}"
  log "installed ${BIN_NAME} ${RELEASE_VERSION} to ${INSTALLED_BIN}"
}

check_rustc_version() {
  required="1.88"
  rustc_version="$(rustc --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n 1 || true)"
  if [ -z "$rustc_version" ]; then
    fail "rustc not found; pinel requires rustc ${required}+ (install it from https://rustup.rs)"
  fi
  if ! version_at_least "$rustc_version" "$required"; then
    log "error: rustc ${rustc_version} is too old; pinel requires rustc ${required}+"
    log "update with: rustup update stable"
    exit 1
  fi
}

print_build_deps() {
  [ "$OS" = "Linux" ] || return 0
  if command -v apt-get >/dev/null 2>&1; then
    cmd="sudo apt-get install -y build-essential pkg-config libasound2-dev"
  elif command -v dnf >/dev/null 2>&1; then
    cmd="sudo dnf install -y gcc pkgconf-pkg-config alsa-lib-devel"
  elif command -v pacman >/dev/null 2>&1; then
    cmd="sudo pacman -S --needed base-devel alsa-lib"
  elif command -v zypper >/dev/null 2>&1; then
    cmd="sudo zypper install -y gcc pkg-config alsa-devel"
  elif command -v apk >/dev/null 2>&1; then
    cmd="sudo apk add build-base pkgconf alsa-lib-dev"
  else
    log "the build needs a C compiler, pkg-config and the ALSA development headers"
    return 0
  fi
  log "the build needs a C compiler, pkg-config and the ALSA headers; install them with:"
  log "  $cmd"
}

# Explains why no prebuilt binary fits and builds from source only once the
# user agrees, since a cargo build takes several minutes.
offer_source_build() {
  log "$1"
  log "pinel can be built from source with cargo instead; this compiles the editor and takes several minutes."
  print_build_deps

  if [ "${PINEL_BUILD_FROM_SOURCE:-}" = "1" ]; then
    :
  elif (exec </dev/tty) 2>/dev/null; then
    printf 'build from source now? [y/N] ' >&2
    answer=""
    read -r answer </dev/tty || true
    case "$answer" in
      y|Y|yes|YES) ;;
      *) fail "not installed" ;;
    esac
  else
    fail "not installed; rerun with PINEL_BUILD_FROM_SOURCE=1 to build from source"
  fi

  install_with_cargo
}

install_with_cargo() {
  need_cmd cargo
  check_rustc_version
  if [ -n "$REQUESTED_TAG" ]; then
    cargo install "${BIN_NAME}" --locked --version "${REQUESTED_TAG#v}"
  else
    cargo install "${BIN_NAME}" --locked
  fi
  INSTALLED_BIN="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-${HOME}/.cargo}}/bin/${BIN_NAME}"
  log "installed ${BIN_NAME} with cargo to ${INSTALLED_BIN}"
}

# Adds Pinel to the app launcher on Linux desktops.
install_desktop_entry() {
  [ "$OS" = "Linux" ] || return 0
  [ "${PINEL_NO_DESKTOP:-}" != "1" ] || return 0
  [ -n "$INSTALLED_BIN" ] || return 0

  mkdir -p "${DESKTOP_FILE%/*}" "${ICON_FILE%/*}"
  icon_url="https://raw.githubusercontent.com/${REPO}/${RELEASE_TAG}/src/assets/icon.png"
  if ! curl -fsSL "$icon_url" -o "$ICON_FILE"; then
    log "warning: could not download the app icon; the launcher entry will use a generic one"
    rm -f "$ICON_FILE"
  fi

  cat > "$DESKTOP_FILE" <<EOF
[Desktop Entry]
Type=Application
Name=Pinel
GenericName=Text Editor
Comment=A fast text editor written in Rust
Exec="${INSTALLED_BIN}" %f
Icon=${BIN_NAME}
Terminal=false
Categories=Development;TextEditor;
MimeType=text/plain;
Keywords=editor;code;text;
StartupWMClass=${BIN_NAME}
EOF

  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${DESKTOP_FILE%/*}" >/dev/null 2>&1 || true
  fi
  log "added Pinel to the app launcher (${DESKTOP_FILE})"
}

usage() {
  cat >&2 <<'EOF'
Installs Pinel from a GitHub release.

Usage:
  install.sh               install the latest release
  install.sh --uninstall   remove Pinel and its launcher entry

Environment:
  PINEL_VERSION=v0.12.0      install this release instead of the latest
  PINEL_INSTALL_DIR=<dir>    where to put the binary (default ~/.local/bin)
  PINEL_NO_DESKTOP=1         skip the Linux app launcher entry
  PINEL_BUILD_FROM_SOURCE=1  build with cargo without asking when no
                             prebuilt binary fits this system
EOF
}

uninstall() {
  removed=0
  for path in "${INSTALL_DIR}/${BIN_NAME}" "$DESKTOP_FILE" "$ICON_FILE"; do
    if [ -e "$path" ]; then
      rm -f "$path"
      log "removed ${path}"
      removed=1
    fi
  done
  if [ -d "${DESKTOP_FILE%/*}" ] && command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${DESKTOP_FILE%/*}" >/dev/null 2>&1 || true
  fi

  cargo_bin="${CARGO_INSTALL_ROOT:-${CARGO_HOME:-${HOME}/.cargo}}/bin/${BIN_NAME}"
  if [ -e "$cargo_bin" ]; then
    log "pinel is also installed with cargo; remove it with: cargo uninstall ${BIN_NAME}"
  elif [ "$removed" -eq 0 ]; then
    log "pinel is not installed in ${INSTALL_DIR}"
  fi
}

main() {
  case "${1:-}" in
    --uninstall)
      uninstall
      return 0
      ;;
    -h|--help)
      usage
      return 0
      ;;
    "") ;;
    *) fail "unknown option: $1 (try --help)" ;;
  esac

  need_cmd curl
  detect_target
  fetch_release_metadata

  PREBUILT_PROBLEM=""
  if [ "$OS" = "Linux" ] && ! check_linux_runtime; then
    offer_source_build "the prebuilt binary won't run here: ${PREBUILT_PROBLEM}."
  elif ! download_from_release; then
    offer_source_build "release ${RELEASE_TAG} has no prebuilt binary for ${TARGET}."
  fi

  install_desktop_entry

  case ":$PATH:" in
    *":${INSTALLED_BIN%/*}:"*) ;;
    *)
      log "warning: ${INSTALLED_BIN%/*} is not on PATH"
      log "add this to your shell config:"
      log "  export PATH=\"${INSTALLED_BIN%/*}:\$PATH\""
      ;;
  esac
}

main "$@"
