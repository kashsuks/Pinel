#!/usr/bin/env bash
# Builds a static, position-independent (PIE) alsa-lib so Linux release binaries
# don't need libasound.so.2 installed to start.
#
# Usage: utils/build_static_alsa.sh <install-prefix>
# Then build with:
#   ALSA_STATIC=1 PKG_CONFIG_PATH=<install-prefix>/lib/pkgconfig cargo build --release
set -euo pipefail

ALSA_VERSION="1.2.16.1"
ALSA_SHA256="f740db7f488255944ffd4428416ee3390a96742856916433df468c281436480e"

prefix="${1:?usage: $0 <install-prefix>}"
mkdir -p "$prefix"
prefix="$(cd "$prefix" && pwd)"

workdir="$(mktemp -d)"
trap 'rm -rf "$workdir"' EXIT

tarball="alsa-lib-${ALSA_VERSION}.tar.bz2"
curl -fsSL --retry 3 -o "$workdir/$tarball" \
  "https://www.alsa-project.org/files/pub/lib/${tarball}"
echo "${ALSA_SHA256}  $workdir/$tarball" | sha256sum -c -

tar -xjf "$workdir/$tarball" -C "$workdir"
cd "$workdir/alsa-lib-${ALSA_VERSION}"

# Config files and plugins come from the user's system, so point at the
# standard distro locations rather than the install prefix. Distro plugin
# configs (PipeWire, PulseAudio) reference their modules by absolute path;
# ALSA_PLUGIN_DIR overrides the fallback at runtime.
multiarch="$(gcc -print-multiarch 2>/dev/null || true)"
plugindir="/usr/lib${multiarch:+/$multiarch}/alsa-lib"

# Rust links PIE executables, so the objects must be position-independent.
# alsa-lib's configure refuses --with-pic for static builds and asks for
# PIE flags instead.
CFLAGS="${CFLAGS:--O2} -fPIE" ./configure \
  --prefix="$prefix" \
  --enable-static \
  --disable-shared \
  --disable-python \
  --disable-ucm \
  --disable-topology \
  --with-configdir=/usr/share/alsa \
  --with-plugindir="$plugindir"

make -j"$(nproc)"

# Stage the install so the config files bound for /usr/share/alsa don't
# overwrite the build machine's own, then keep only the library, headers
# and pkg-config file.
make install DESTDIR="$workdir/stage"
cp -a "$workdir/stage$prefix/." "$prefix/"
