#!/usr/bin/env bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

# Packs Solidify for Linux into a tarball:
#
#   solidify-<version>-linux-<arch>.tar.gz
#     solidify-<version>-linux-<arch>/
#       bin/solidify            the command line
#       bin/solidify-gui        the window
#       share/applications/solidify.desktop
#       share/icons/hicolor/{scalable,64x64,128x128,256x256}/apps/solidify.{svg,png}
#       install.sh             puts the window in the menu of the desktop (~/.local/share)
#       README.txt  LICENSE  NOTICE  THIRD-PARTY-NOTICES.txt
#
# The program needs the glibc of the machine that BUILT it (and any newer one), so the
# tarball is only as portable as its build host. Build on an old one: this script
# refuses a binary that needs a glibc newer than --max-glibc (default 2.28: RHEL 8 and
# its clones, Debian 10, Ubuntu 20.04 and later), and one that links to a library other
# than glibc's (the window opens X11, Wayland, OpenGL and D-Bus at run time and must not
# link to them). A host with glibc 2.28 or older is the thing to use (an AlmaLinux 8 or
# Rocky 8 machine or container, a manylinux_2_28 image); `cargo zigbuild --target
# x86_64-unknown-linux-gnu.2.28` is the other way and has not been tried.
#
# Nothing is published. The tarball goes to --out (default dist/linux, which git ignores).
#
# Usage:
#   scripts/package-linux.sh [--out DIR] [--no-build] [--max-glibc X.Y] [--allow-newer-glibc]
#   scripts/package-linux.sh --check-only BINARY...     only the two checks, on files
#
# Needs: bash, cargo, objdump and readelf (binutils), tar, gzip, sha256sum, python3 (to
# write THIRD-PARTY-NOTICES.txt: it reads the licence files of the crates of all targets,
# so `cargo fetch` runs first, and the first time that needs the network; also to cut the
# PNG icons out of solidify.ico: without it the icon is the SVG only).

set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
out="$root/dist/linux"
build=yes
max_glibc=2.28
strict=yes
cargo_home=${CARGO_HOME:-$HOME/.cargo}

die() { echo "package-linux: $*" >&2; exit 1; }

# The comment at the top, after the licence header and up to the next empty line.
usage() { sed '1,/^$/d' "$0" | sed '/^$/,$d' | sed 's/^# \{0,1\}//'; }

# Prints the highest GLIBC_x.y that the binary needs ("0" if none).
needed_glibc() {
    local v
    v=$(objdump -T "$1" 2>/dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)
    echo "${v:-0}"
}

# version_le A B: A <= B as versions.
version_le() { [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n 1)" = "$1" ]; }

# Checks one binary: glibc version and the libraries it links to. Returns 1 on failure.
check_binary() {
    local bin=$1 glibc lib bad=0
    # A file that is not there, or is no program, has no glibc to be too new and no libraries
    # to link to: it must not pass for that (a mistyped name, or an option after --check-only).
    [ -f "$bin" ] || { echo "$bin: no such file" >&2; return 1; }
    readelf -h "$bin" >/dev/null 2>&1 || { echo "$bin: not a program (not an ELF file)" >&2; return 1; }
    glibc=$(needed_glibc "$bin")
    echo "$(basename "$bin"): needs glibc $glibc at most"
    if ! version_le "$glibc" "$max_glibc"; then
        echo "  too new: more than $max_glibc. Build on an older machine (see the top of this script)." >&2
        [ "$strict" = yes ] && bad=1
    fi
    while read -r lib; do
        case "$lib" in
            libc.so.6 | libm.so.6 | libdl.so.2 | libpthread.so.0 | librt.so.1 | libgcc_s.so.1 | ld-linux-*.so.* ) ;;
            *) echo "  links to $lib: only glibc and libgcc_s are allowed" >&2; bad=1 ;;
        esac
    done < <(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')
    # The folders of the machine that built it must not be inside (the build below maps them away).
    for dir in "$root" "$cargo_home"; do
        if grep -a -q -F -- "$dir" "$bin"; then
            echo "  holds the folder $dir of the machine that built it: build with this script, without --no-build" >&2
            bad=1
        fi
    done
    return $bad
}

# Writes the PNG icons that solidify.ico holds (64, 128 and 256 pixels) under $1.
png_icons() {
    command -v python3 >/dev/null 2>&1 || { echo "no python3: the icon is the SVG only"; return 0; }
    python3 - "$root/crates/solidify-gui/assets/icons/solidify.ico" "$1" <<'PY'
import os, struct, sys
ico, out = sys.argv[1], sys.argv[2]
data = open(ico, "rb").read()
count = struct.unpack("<H", data[4:6])[0]
for i in range(count):
    width, _, _, _, _, _, size, offset = struct.unpack("<BBBBHHII", data[6 + 16 * i : 22 + 16 * i])
    blob = data[offset : offset + size]
    if blob[:8] == b"\x89PNG\r\n\x1a\n":
        width = width or 256
        folder = os.path.join(out, f"{width}x{width}", "apps")
        os.makedirs(folder, exist_ok=True)
        open(os.path.join(folder, "solidify.png"), "wb").write(blob)
PY
}

while [ $# -gt 0 ]; do
    case "$1" in
        --out) out=$2; shift 2 ;;
        --no-build) build=no; shift ;;
        --max-glibc) max_glibc=$2; shift 2 ;;
        --allow-newer-glibc) strict=no; shift ;;
        --check-only) shift; [ $# -gt 0 ] || die "--check-only needs files"
            status=0; for f in "$@"; do check_binary "$f" || status=1; done; exit $status ;;
        -h | --help) usage; exit 0 ;;
        *) die "unknown argument: $1 (try --help)" ;;
    esac
done

[ "$(uname -s)" = Linux ] || die "run this on Linux"
cd "$root"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || die "cannot read the version from Cargo.toml"
repository=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$repository" ] || die "cannot read the repository from Cargo.toml"
arch=$(uname -m)
name="solidify-$version-linux-$arch"
target="${CARGO_TARGET_DIR:-$root/target}/release"

# Keep the folders of this machine out of the programs (rustc writes them into panic messages and debug
# information): the sources, the cargo home and the home of the person who builds. The last mapping that
# matches wins, so the narrowest comes last. The flags go through CARGO_ENCODED_RUSTFLAGS (separated by the
# character 0x1f) so that a folder name with spaces stays in one piece; the RUSTFLAGS already set are kept.
sep=$'\037'
rf=${RUSTFLAGS:-}
flags=${CARGO_ENCODED_RUSTFLAGS:-${rf// /$sep}}
export CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$sep}--remap-path-prefix=$HOME=~${sep}--remap-path-prefix=$cargo_home=~/.cargo${sep}--remap-path-prefix=$root=."

if [ "$build" = yes ]; then
    cargo build --release --locked -p solidify-cli -p solidify-gui
fi
for bin in solidify solidify-gui; do
    [ -x "$target/$bin" ] || die "$target/$bin is missing (build with cargo build --release -p solidify-cli -p solidify-gui)"
done

echo "Checking the binaries:"
check_binary "$target/solidify"
check_binary "$target/solidify-gui"

stage="$out/$name"
mkdir -p "$out"
[ ! -e "$stage" ] || die "$stage exists already: remove it first"
# A run that stops half way (the notices cannot be written, a tool is missing) takes away the
# folder it was making, so that the next try is not refused for it: only that folder, only
# when this run made it.
finished=no
cleanup() { [ "$finished" = yes ] || rm -rf "$stage"; }
trap cleanup EXIT
mkdir -p "$stage/bin" "$stage/share/applications" "$stage/share/icons/hicolor/scalable/apps"
install -m 755 "$target/solidify" "$target/solidify-gui" "$stage/bin/"
install -m 644 crates/solidify-gui/assets/linux/solidify.desktop "$stage/share/applications/"
install -m 644 brand/solidify-mark.svg "$stage/share/icons/hicolor/scalable/apps/solidify.svg"
png_icons "$stage/share/icons/hicolor"
install -m 755 scripts/install-linux-user.sh "$stage/install.sh"
install -m 644 LICENSE "$stage/LICENSE"
install -m 644 NOTICE "$stage/NOTICE"
# The licence texts that the binaries need to travel with them (the same file for every system).
cargo fetch --locked
python3 scripts/make_third_party_notices.py --out "$stage/THIRD-PARTY-NOTICES.txt" ||
    die "cannot write THIRD-PARTY-NOTICES.txt (see above); the binaries are built, so --no-build tries again"
chmod 644 "$stage/THIRD-PARTY-NOTICES.txt"
cat > "$stage/README.txt" <<EOF
Solidify $version for Linux ($arch)

  bin/solidify-gui    the window: drop an STL on it, press Convert
  bin/solidify        the command line (solidify --help)
  ./install.sh       optional: adds Solidify to the menu of your desktop for your user
                     (nothing is installed system-wide; ./install.sh --remove undoes it)

Nothing else has to be installed to run it, but the desktop has to provide:
  - glibc $max_glibc or newer (any distribution from 2019 on);
  - a graphics driver with OpenGL 3.3 (Mesa, NVIDIA, ...) for the 3D preview;
  - an X11 or a Wayland session (the window opens through XWayland when it can,
    because only X11 windows receive dropped files);
  - for the file dialogs: xdg-desktop-portal with the GTK, GNOME or KDE back end,
    or zenity (also needed for the question of "Reset settings");
  - xdg-utils (Show in folder).

If the window does not open: SOLIDIFY_GL=1 (no antialiasing) or SOLIDIFY_GL=2 (also
software rendering) in front of the command; on Wayland SOLIDIFY_BACKEND=x11 or
SOLIDIFY_BACKEND=wayland chooses the window system. The settings are in
~/.config/solidify/settings.txt.

Solidify is free software: you can redistribute it and modify it under the terms of the
GNU General Public License, version 3 or (at your option) any later version. It comes
WITHOUT ANY WARRANTY. See LICENSE and NOTICE; THIRD-PARTY-NOTICES.txt has the licences of
the code and the fonts of other people that are inside the program.

Copyright (c) 2026 Edoardo Guerra. The source code of this version is at
$repository
EOF

tarball="$out/$name.tar.gz"
epoch=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct 2>/dev/null || date +%s)}
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" \
    -C "$out" -czf "$tarball" "$name"
(cd "$out" && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
finished=yes
echo "Wrote $tarball"
cat "$tarball.sha256"
