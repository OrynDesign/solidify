#!/usr/bin/env bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

# Builds Solidify for macOS and packs it:
#
#   solidify-<version>-macos-<arch>.zip, with its .sha256
#     solidify-<version>-macos-<arch>/
#       Solidify.app             the window, signed ad hoc (see --sign)
#       bin/solidify             the command line
#       README.txt  LICENSE  NOTICE  THIRD-PARTY-NOTICES.txt
#
# <arch> is `universal` (Apple silicon and Intel in one file, the default), `arm64` or
# `x86_64`. A Mac is needed: the macOS SDK, `lipo`, `codesign`, `ditto` and the linker of
# Apple come with Xcode or its Command Line Tools, and none of them runs anywhere else.
# A Mac on Apple silicon builds both architectures (the SDK has both).
# THIRD-PARTY-NOTICES.txt is written from the licence files of the crates of all targets, so
# `cargo fetch` runs first (the first time that needs the network).
#
# Nothing is published. The result goes to --out (default dist/macos, which git ignores).
#
# Usage:
#   scripts/package-macos.sh [--arch universal|arm64|x86_64] [--out DIR] [--no-build]
#                            [--sign IDENTITY] [--notarize PROFILE]
#   scripts/package-macos.sh --check-bundle Solidify.app   only the structure of a bundle
#
# The package is signed AD HOC (`codesign --sign -`): Solidify is free software and has no
# Apple Developer account, so it is not notarised and a copy that was downloaded needs
# the user to allow it once (the README.txt in the zip says how). The two switches below
# are for someone who has a certificate of their own; the project does not plan to use them.
#
#   --sign IDENTITY    a "Developer ID Application: Name (TEAMID)" certificate in the
#                      keychain, instead of the ad hoc signature.
#   --notarize PROFILE the name of a `notarytool store-credentials` profile: the zip is
#                      sent to Apple, the script waits for the answer and staples the ticket
#                      to the app (needs --sign with a Developer ID certificate).
#   --no-build         use the programs that `cargo build --release --target ...` made.
#
# Needs: bash, python3, cargo and the Rust targets (rustup target add aarch64-apple-darwin
# x86_64-apple-darwin), lipo, otool, codesign, ditto, shasum; xcrun (notarytool, stapler)
# for --notarize.

set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
out="$root/dist/macos"
arch=universal
build=yes
identity=-
profile=
# The oldest macOS the programs are built for: rfd uses UniformTypeIdentifiers (11.0).
export MACOSX_DEPLOYMENT_TARGET=11.0

die() { echo "package-macos: $*" >&2; exit 1; }

# The comment at the top, after the licence header and up to the next empty line. (BSD sed,
# the one of macOS, wants a ";" before a "}", which GNU sed does not: no braces here.)
usage() { sed '1,/^$/d' "$0" | sed '/^$/,$d' | sed 's/^# \{0,1\}//'; }

while [ $# -gt 0 ]; do
    case "$1" in
        --arch) arch=$2; shift 2 ;;
        --out) out=$2; shift 2 ;;
        --no-build) build=no; shift ;;
        --sign) identity=$2; shift 2 ;;
        --notarize) profile=$2; shift 2 ;;
        --check-bundle) shift; [ $# -eq 1 ] || die "--check-bundle takes one path"
            exec python3 "$root/scripts/make_macos_bundle.py" --check "$1" ;;
        -h | --help) usage; exit 0 ;;
        *) die "unknown argument: $1 (try --help)" ;;
    esac
done

case "$arch" in
    universal) targets="aarch64-apple-darwin x86_64-apple-darwin" ;;
    arm64) targets="aarch64-apple-darwin" ;;
    x86_64) targets="x86_64-apple-darwin" ;;
    *) die "--arch is universal, arm64 or x86_64" ;;
esac
[ "$(uname -s)" = Darwin ] || die "run this on a Mac (see the top of the script)"
[ -z "$profile" ] || [ "$identity" != - ] || die "--notarize needs --sign with a Developer ID certificate"
cd "$root"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$version" ] || die "cannot read the version from Cargo.toml"
repository=$(sed -n 's/^repository = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
[ -n "$repository" ] || die "cannot read the repository from Cargo.toml"
name="solidify-$version-macos-$arch"
target_dir="${CARGO_TARGET_DIR:-$root/target}"
cargo_home=${CARGO_HOME:-$HOME/.cargo}

# Keep the folders of this machine out of the programs (rustc writes them into panic messages and debug
# information): the sources, the cargo home and the home of the person who builds. The last mapping that
# matches wins, so the narrowest comes last. The flags go through CARGO_ENCODED_RUSTFLAGS (separated by the
# character 0x1f) so that a folder name with spaces stays in one piece; the RUSTFLAGS already set are kept.
sep=$'\037'
rf=${RUSTFLAGS:-}
flags=${CARGO_ENCODED_RUSTFLAGS:-${rf// /$sep}}
export CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$sep}--remap-path-prefix=$HOME=~${sep}--remap-path-prefix=$cargo_home=~/.cargo${sep}--remap-path-prefix=$root=."

if [ "$build" = yes ]; then
    for t in $targets; do
        cargo build --release --locked --target "$t" -p solidify-cli -p solidify-gui
    done
fi

stage="$out/$name"
[ ! -e "$stage" ] || die "$stage exists already: remove it first"
mkdir -p "$stage/bin" "$out/work"
# A run that stops half way (a tool that is missing, a library that is not the system's) takes
# away the folder it was making, so that the next try is not refused for it. Only that folder,
# and only when it was made by this run.
finished=no
cleanup() { [ "$finished" = yes ] || rm -rf "$stage"; }
trap cleanup EXIT

# One program per name: the universal one is the two joined by lipo.
for program in solidify solidify-gui; do
    inputs=()
    for t in $targets; do
        file="$target_dir/$t/release/$program"
        [ -x "$file" ] || die "$file is missing (build it, or drop --no-build)"
        inputs+=("$file")
    done
    if [ ${#inputs[@]} -gt 1 ]; then
        lipo -create -output "$out/work/$program" "${inputs[@]}"
    else
        cp "${inputs[0]}" "$out/work/$program"
    fi
done

# What a program may link to: the system's libraries and frameworks, nothing of ours.
check_program() {
    local file=$1 lib bad=0
    echo "$(basename "$file"): $(lipo -archs "$file")"
    while read -r lib; do
        case "$lib" in
            /usr/lib/* | /System/Library/*) ;;
            *) echo "  links to $lib: only the system's libraries are allowed" >&2; bad=1 ;;
        esac
    # The libraries are the lines that start with a tab. The others are headers: one
    # "file:" for a program of one architecture, and one "file (architecture arm64):"
    # for each architecture of a universal one.
    done < <(otool -L "$file" | awk '/^[ \t]/ {print $1}')
    # The deployment target of every slice (LC_BUILD_VERSION: minos): the one that was asked for, in both.
    while read -r minos; do
        echo "  minos $minos"
        [ "$minos" = "$MACOSX_DEPLOYMENT_TARGET" ] || { echo "  built for macOS $minos, not $MACOSX_DEPLOYMENT_TARGET" >&2; bad=1; }
    done < <(otool -l "$file" | awk '/LC_BUILD_VERSION/ {f=1} f && /minos/ {print $2; f=0}')
    return $bad
}
echo "Checking the programs:"
check_program "$out/work/solidify"
check_program "$out/work/solidify-gui"

python3 "$root/scripts/make_macos_bundle.py" --gui "$out/work/solidify-gui" --out "$stage"
install -m 755 "$out/work/solidify" "$stage/bin/solidify"
install -m 644 LICENSE "$stage/LICENSE"
install -m 644 NOTICE "$stage/NOTICE"
# The licence texts that the binaries need to travel with them (the same file for every system).
cargo fetch --locked
python3 scripts/make_third_party_notices.py --out "$stage/THIRD-PARTY-NOTICES.txt" ||
    die "cannot write THIRD-PARTY-NOTICES.txt (see above); the programs are built, so --no-build tries again"
chmod 644 "$stage/THIRD-PARTY-NOTICES.txt"
cat > "$stage/README.txt" <<EOF
Solidify $version for macOS ($arch, macOS 11 Big Sur or later)

  Solidify.app    the window: drop a model (STL, 3MF, OBJ or PLY) on it or on its icon,
                 press Convert
  bin/solidify    the command line (bin/solidify --help)

Drag Solidify.app into Applications to install it. Nothing else is needed.

FIRST START. Solidify is free software and is not signed with an Apple Developer ID (it
has only the ad hoc signature that Apple silicon requires), so a copy that you downloaded
(or got by AirDrop or Mail) is stopped once by macOS, which says it cannot check the
app for malicious software. That is expected. To allow it:

  1. Open Solidify.app once and close the message (Done or OK).
  2. Open System Settings > Privacy & Security and scroll down to the message that
     says "Solidify" was blocked. Press "Open Anyway" and enter your password (or use
     Touch ID); if macOS asks once more, press "Open".
     (On macOS 14 and earlier you can instead Control-click Solidify.app and choose Open.)

Or do it in Terminal, for the app and for the command line, once:

  xattr -dr com.apple.quarantine /Applications/Solidify.app
  xattr -dr com.apple.quarantine bin/solidify

A copy that you built yourself on your own Mac is not stopped at all.

The settings are in ~/Library/Application Support/Solidify/settings.txt.
If the window does not open: SOLIDIFY_NO_OPEN_EVENTS=1 in front of
Solidify.app/Contents/MacOS/Solidify starts it without the hook for documents that
Finder hands over.

Solidify is free software: you can redistribute it and modify it under the terms of the
GNU General Public License, version 3 or (at your option) any later version. It comes
WITHOUT ANY WARRANTY. See LICENSE and NOTICE; THIRD-PARTY-NOTICES.txt has the licences of
the code and the fonts of other people that are inside the program.

Copyright (c) 2026 Edoardo Guerra. The source code of this version is at
$repository
EOF

sign() {
    if [ "$identity" = - ]; then
        codesign --force --sign - "$@"
    else
        codesign --force --options runtime --timestamp --sign "$identity" "$@"
    fi
}
sign "$stage/bin/solidify"
sign "$stage/Solidify.app"
codesign --verify --deep --strict --verbose=2 "$stage/Solidify.app"

archive() { # makes $out/$name.zip from the folder $stage
    rm -f "$out/$name.zip"
    ditto -c -k --sequesterRsrc --keepParent "$stage" "$out/$name.zip"
}
archive

if [ -n "$profile" ]; then
    xcrun notarytool submit "$out/$name.zip" --keychain-profile "$profile" --wait
    xcrun stapler staple "$stage/Solidify.app"
    xcrun stapler validate "$stage/Solidify.app"
    archive # again: the ticket is in the app now
fi

(cd "$out" && shasum -a 256 "$name.zip" > "$name.zip.sha256")
rm -f "$out/work/solidify" "$out/work/solidify-gui"
rmdir "$out/work" 2>/dev/null || true
finished=yes
echo "Wrote:"
ls -l "$out/$name".zip*
