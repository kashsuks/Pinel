#!/bin/sh
# Installs the latest Pinel release. Written for POSIX sh so it works with
# `curl ... | sh` on systems where sh is dash (Debian, Ubuntu) as well as bash.
set -eu

REPO="${PINEL_REPO:-kashsuks/pinel}"
BIN_NAME="pinel"
INSTALL_DIR="${PINEL_INSTALL_DIR:-${HOME}/.local/bin}"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"
TMP_DIR=""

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

detect_target() {
  os="$(uname -s)"
  arch="$(uname -m)"

  case "$os" in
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
      fail "unsupported operating system: $os (on Windows, download pinel-windows-x86_64.exe from https://github.com/${REPO}/releases/latest)"
      ;;
  esac
}

fetch_release_metadata() {
  RELEASE_JSON="$(curl -fsSL \
    -H "Accept: application/vnd.github+json" \
    -H "X-GitHub-Api-Version: 2022-11-28" \
    "$API_URL")" || fail "failed to fetch latest release metadata from $API_URL"
}

release_version() {
  printf '%s\n' "$RELEASE_JSON" \
    | grep -m1 '"tag_name":' \
    | sed -E 's/.*"tag_name": ?"v?([^"]+)".*/\1/'
}

# Prints the download URL of the first release asset named exactly
# pinel-<target>, pinel-<target>.tar.gz, .tgz or .zip.
find_asset_url() {
  printf '%s\n' "$RELEASE_JSON" \
    | grep '"browser_download_url":' \
    | sed -E 's/.*"browser_download_url": ?"([^"]+)".*/\1/' \
    | grep -E "/${BIN_NAME}-${TARGET}(\.tar\.gz|\.tgz|\.zip)?\$" \
    | head -n 1
}

download_from_release() {
  version="$(release_version)"
  [ -n "$version" ] || fail "could not determine latest release version"

  asset_url="$(find_asset_url || true)"
  [ -n "$asset_url" ] || return 1

  TMP_DIR="$(mktemp -d)"
  trap cleanup EXIT INT TERM

  asset_name="${asset_url##*/}"
  archive_path="${TMP_DIR}/${asset_name}"
  log "downloading ${BIN_NAME} ${version} for ${TARGET}..."
  curl -fsSL "$asset_url" -o "$archive_path" || fail "failed to download $asset_url"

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
  log "installed ${BIN_NAME} ${version} to ${INSTALL_DIR}/${BIN_NAME}"
}

check_rustc_version() {
  required_major=1
  required_minor=88
  rustc_version="$(rustc --version 2>/dev/null | grep -oE '[0-9]+\.[0-9]+' | head -n 1 || true)"
  if [ -z "$rustc_version" ]; then
    fail "rustc not found; pinel requires rustc ${required_major}.${required_minor}+"
  fi
  actual_major="${rustc_version%%.*}"
  actual_minor="${rustc_version##*.}"
  if [ "$actual_major" -lt "$required_major" ] || \
     { [ "$actual_major" -eq "$required_major" ] && [ "$actual_minor" -lt "$required_minor" ]; }; then
    log "error: rustc ${rustc_version} is too old; pinel requires rustc ${required_major}.${required_minor}+"
    log "update with: rustup update stable"
    exit 1
  fi
}

install_with_cargo() {
  need_cmd cargo
  check_rustc_version
  cargo install "${BIN_NAME}" --locked
  log "installed ${BIN_NAME} with cargo"
}

main() {
  need_cmd curl
  detect_target
  fetch_release_metadata

  if download_from_release; then
    :
  else
    log "no release asset found for ${TARGET}; falling back to cargo install"
    install_with_cargo
    return 0
  fi

  case ":$PATH:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
      log "warning: ${INSTALL_DIR} is not on PATH"
      log "add this to your shell config:"
      log "  export PATH=\"${INSTALL_DIR}:\$PATH\""
      ;;
  esac
}

main "$@"
