#!/bin/sh
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

# Adds Solidify to the menu of the desktop for the current user, or takes it out again.
# It is shipped in the Linux tarball as install.sh and works from the folder it is in:
# nothing is copied but the desktop entry and the icons, and nothing is system-wide
# (everything goes under $XDG_DATA_HOME, ~/.local/share by default).
#
#   ./install.sh            add the entry (Exec points into this folder: do not move it)
#   ./install.sh --remove   remove the entry and the icons

set -eu

here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
entry="$data/applications/solidify.desktop"

refresh() {
    # Both are optional: the desktops notice the files by themselves, a little later.
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
}

if [ "${1:-}" = "--remove" ]; then
    rm -f "$entry"
    find "$data/icons/hicolor" -name 'solidify.png' -o -name 'solidify.svg' 2>/dev/null | while read -r icon; do rm -f "$icon"; done
    refresh
    echo "Solidify removed from the menu."
    exit 0
fi

[ -x "$here/bin/solidify-gui" ] || { echo "install.sh: bin/solidify-gui is not next to this script" >&2; exit 1; }
# The entry names the program with its whole path inside double quotes, and a desktop entry cannot
# hold some characters there without a layer of escapes that nobody wants to get wrong: refuse them.
case $here in
    *'"'* | *'`'* | *'$'* | *'\'*)
        echo "install.sh: the folder name has a quote, a backtick, a dollar sign or a backslash, which a desktop entry cannot hold safely: move the folder." >&2
        exit 1 ;;
esac
mkdir -p "$data/applications" "$data/icons/hicolor"
# The program is not in the PATH: the entry names it with its whole path (a percent sign is written
# twice: it starts a field code). The line goes in through the environment: it is not a pattern
# or a replacement, so an ampersand or a bar in the folder name cannot change it (sed took them for its own).
exec_path=$(printf '%s' "$here/bin/solidify-gui" | sed 's/%/%%/g')
EXEC_LINE="Exec=\"$exec_path\" %F" awk '/^Exec=/ { print ENVIRON["EXEC_LINE"]; next } { print }' \
    "$here/share/applications/solidify.desktop" > "$entry"
cp -R "$here/share/icons/hicolor/." "$data/icons/hicolor/"
refresh
echo "Solidify added to the menu ($entry). Keep this folder where it is."
