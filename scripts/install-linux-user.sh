#!/bin/sh
# Adds openSTL to the menu of the desktop for the current user, or takes it out again.
# It is shipped in the Linux tarball as install.sh and works from the folder it is in:
# nothing is copied but the desktop entry and the icons, and nothing is system-wide
# (everything goes under $XDG_DATA_HOME, ~/.local/share by default).
#
#   ./install.sh            add the entry (Exec points into this folder: do not move it)
#   ./install.sh --remove   remove the entry and the icons

set -eu

here=$(cd "$(dirname "$0")" && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
entry="$data/applications/openstl.desktop"

refresh() {
    # Both are optional: the desktops notice the files by themselves, a little later.
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$data/applications" 2>/dev/null || true
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$data/icons/hicolor" 2>/dev/null || true
}

if [ "${1:-}" = "--remove" ]; then
    rm -f "$entry"
    find "$data/icons/hicolor" -name 'openstl.png' -o -name 'openstl.svg' 2>/dev/null | while read -r icon; do rm -f "$icon"; done
    refresh
    echo "openSTL removed from the menu."
    exit 0
fi

[ -x "$here/bin/openstl-gui" ] || { echo "install.sh: bin/openstl-gui is not next to this script" >&2; exit 1; }
mkdir -p "$data/applications" "$data/icons/hicolor"
# The program is not in the PATH: the entry names it with its whole path.
sed "s|^Exec=.*|Exec=\"$here/bin/openstl-gui\" %f|" "$here/share/applications/openstl.desktop" > "$entry"
cp -R "$here/share/icons/hicolor/." "$data/icons/hicolor/"
refresh
echo "openSTL added to the menu ($entry). Keep this folder where it is."
