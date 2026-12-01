#!/usr/bin/env bash
# Installs the Lipogram Editor desktop entry, icon and binary.
# Pass a prefix as the first argument, e.g. ./install.sh /usr/local
set -euo pipefail

prefix="${1:-$HOME/.local}"
app_id="io.github.matey0.LipogramEditor"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

cargo build --release --manifest-path "$root/Cargo.toml"

install -Dm755 "$root/target/release/lipogram_editor" "$prefix/bin/lipogram_editor"
install -Dm644 "$root/data/$app_id.desktop" "$prefix/share/applications/$app_id.desktop"
install -Dm644 "$root/data/$app_id.svg" \
    "$prefix/share/icons/hicolor/scalable/apps/$app_id.svg"

if command -v update-desktop-database >/dev/null; then
    update-desktop-database "$prefix/share/applications" 2>/dev/null || true
fi
if command -v gtk4-update-icon-cache >/dev/null; then
    gtk4-update-icon-cache -qtf "$prefix/share/icons/hicolor" 2>/dev/null || true
fi

echo "Installed Lipogram Editor to $prefix"
