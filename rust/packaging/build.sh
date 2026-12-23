#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
sysroot=${OVPN3_SYSROOT:-}
if [ -z "$sysroot" ]; then
 for candidate in "$root/build-sysroot" "$HOME/.cache/ovpn3-gui-build/sysroot" "$HOME/.cache/quota-widget-build/sysroot"; do
  if [ -d "$candidate/usr" ]; then sysroot=$candidate; break; fi
 done
fi
link=""
cleanup() { if [ -n "$link" ]; then rm -f "$link/usr"; rmdir "$link"; fi; }
trap cleanup EXIT HUP INT TERM
if [ -n "$sysroot" ]; then
 [ -d "$sysroot/usr" ] || { echo "Sysroot không hợp lệ" >&2; exit 1; }
 sysroot=$(CDPATH= cd -- "$sysroot" && pwd)
 link=$(mktemp -d /tmp/ovpn3-sysroot.XXXXXX)
 ln -s "$sysroot/usr" "$link/usr"
 export PKG_CONFIG_PATH="$link/usr/lib/x86_64-linux-gnu/pkgconfig:$link/usr/share/pkgconfig"
 export PKG_CONFIG_SYSROOT_DIR="$link"
fi
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~ --remap-path-prefix=$root=."
cargo build --locked --offline -j 2 "$@"
