#!/bin/sh
set -eu

prefix="${PREFIX:-$HOME/.local}"
here="$(cd "$(dirname "$0")" && pwd)"
root="$here"
[ -d "$root/assets" ] || root="$(dirname "$here")"

binary="$root/hardware-specs-os"
[ -x "$binary" ] || binary="$root/target/release/hardware-specs-os"
if [ ! -x "$binary" ]; then
    echo "hardware-specs-os binary not found; run 'cargo build --release' first" >&2
    exit 1
fi

install -Dm755 "$binary" "$prefix/bin/hardware-specs-os"
desktop="$root/packaging/hardware-specs-os.desktop"
[ -f "$desktop" ] || desktop="$root/hardware-specs-os.desktop"
install -Dm644 "$desktop" "$prefix/share/applications/hardware-specs-os.desktop"
install -Dm644 "$root/assets/icons/hardware-specs-os.svg" "$prefix/share/icons/hicolor/scalable/apps/hardware-specs-os.svg"
install -Dm644 "$root/assets/icons/hardware-specs-os-symbolic.svg" "$prefix/share/icons/hicolor/symbolic/apps/hardware-specs-os-symbolic.svg"
for size in 16 24 32 48 64 128 256 512; do
    install -Dm644 "$root/assets/icons/png/$size.png" "$prefix/share/icons/hicolor/${size}x${size}/apps/hardware-specs-os.png"
done
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" || true
command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || true
echo "Installed to $prefix"
