#!/usr/bin/env bash
# Fails if a Linux release binary needs a shared library outside glibc and
# libgcc_s, or a glibc newer than MAX_GLIBC, so it keeps running on older
# and minimal distros.
#
# Usage: utils/check_linux_binary.sh <binary>
set -euo pipefail

MAX_GLIBC="2.35"
binary="${1:?usage: $0 <binary>}"

allowed='^(libc\.so\.6|libm\.so\.6|libgcc_s\.so\.1|libpthread\.so\.0|libdl\.so\.2|librt\.so\.1|ld-linux-x86-64\.so\.2|ld-linux-aarch64\.so\.1)$'

status=0
needed="$(readelf -d "$binary" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p')"
echo "Shared libraries needed:"
echo "$needed" | sed 's/^/  /'
unexpected="$(echo "$needed" | grep -Ev "$allowed" || true)"
if [ -n "$unexpected" ]; then
  echo "error: binary links libraries that aren't part of glibc:" >&2
  echo "$unexpected" | sed 's/^/  /' >&2
  status=1
fi

newest="$(objdump -T "$binary" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n1)"
echo "Newest glibc symbol version: $newest"
if [ "$(printf '%s\n%s\n' "$newest" "$MAX_GLIBC" | sort -V | tail -n1)" != "$MAX_GLIBC" ]; then
  echo "error: binary needs glibc $newest, newer than the $MAX_GLIBC baseline" >&2
  status=1
fi

exit "$status"
