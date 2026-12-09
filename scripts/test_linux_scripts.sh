#!/usr/bin/env bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

# Tests of the two Linux scripts, `package-linux.sh` (its checks) and `install-linux-user.sh`, on
# dummy files in a temporary folder: nothing outside it is touched (the installer is pointed at it
# through XDG_DATA_HOME). It builds nothing.
#
#   scripts/test_linux_scripts.sh
#
# SOLIDIFY_TEST_KEEP=1 keeps the temporary folder (its name is printed).

set -u

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/solidify-linux-scripts.XXXXXX") || exit 2
if [ -n "${SOLIDIFY_TEST_KEEP:-}" ]; then
    echo "temporary folder kept: $tmp"
else
    trap 'rm -rf "$tmp"' EXIT
fi

failures=0
check() {
    local what=$1
    shift
    if "$@" >/dev/null 2>&1; then
        echo "ok    $what"
    else
        echo "FAIL  $what"
        failures=$((failures + 1))
    fi
}
fails() { ! "$@"; }

# --- package-linux.sh --check-only: a file that is not there or not a program is not accepted.
package="$root/scripts/package-linux.sh"
check "a missing file is refused" fails "$package" --check-only "$tmp/missing"
echo "not a program" > "$tmp/text"
check "a text file is refused" fails "$package" --check-only "$tmp/text"
# A program of this machine that links to nothing but glibc is accepted (when there is one).
prog=$(type -P true)
if [ -n "$prog" ] && ! readelf -d "$prog" 2>/dev/null | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | grep -qv '^libc\.so\.6$'; then
    check "a program that needs only glibc is accepted" "$package" --max-glibc 99 --check-only "$prog"
    check "and refused when the limit is below what it needs" fails "$package" --max-glibc 1.0 --check-only "$prog"
    check "an option after --check-only is no file to accept" fails "$package" --max-glibc 99 --check-only "$prog" --max-glibc 1.0
    # A program that holds the folder of the sources of the machine that built it is refused.
    cp "$prog" "$tmp/prog-path" && printf '%s' "$root/crates" >> "$tmp/prog-path"
    check "a program that holds the folder of the machine is refused" fails "$package" --max-glibc 99 --check-only "$tmp/prog-path"

    # The whole script without a build, on copies of that program: THIRD-PARTY-NOTICES.txt is in the
    # tarball and the README names it. A stand-in `cargo` has the answer of a project with no crates
    # to `cargo metadata` (which make_third_party_notices.py runs), or fails when STUB_NO_METADATA is set.
    stubs="$tmp/stubs"
    mkdir -p "$stubs" "$tmp/target/release"
    cat > "$stubs/cargo" <<'STUB'
#!/bin/sh
if [ "$1" = metadata ]; then
    [ -z "$STUB_NO_METADATA" ] || exit 1
    echo '{"packages": [], "workspace_members": [], "resolve": {"nodes": []}}'
fi
STUB
    chmod +x "$stubs/cargo"
    cp "$prog" "$tmp/target/release/solidify"
    cp "$prog" "$tmp/target/release/solidify-gui"
    pack() { PATH="$stubs:$PATH" CARGO_TARGET_DIR="$tmp/target" "$package" --no-build --max-glibc 99 --out "$1"; }
    check "a package is made" pack "$tmp/out"
    tarball=$(echo "$tmp"/out/solidify-*.tar.gz)
    check "THIRD-PARTY-NOTICES.txt is in the tarball" tar -tzf "$tarball" --wildcards '*/THIRD-PARTY-NOTICES.txt'
    check "and starts as the script writes it" grep -qx 'THIRD-PARTY NOTICES OF Solidify' <(tar -xzOf "$tarball" --wildcards '*/THIRD-PARTY-NOTICES.txt')
    check "and the README names it" grep -q 'THIRD-PARTY-NOTICES.txt' <(tar -xzOf "$tarball" --wildcards '*/README.txt')
    no_notices() { STUB_NO_METADATA=1 pack "$tmp/out-without"; }
    check "no package is made when the notices cannot be written" fails no_notices
    check "and nothing of it is left in the way of the next try" test -z "$(ls "$tmp/out-without")"
    check "which makes it" pack "$tmp/out-without"
fi

# --- install-linux-user.sh in a folder whose name has a space, an ampersand, a bar and a percent sign.
here="$tmp/solidify 0.1 & co | 100%"
mkdir -p "$here/bin" "$here/share/applications" "$here/share/icons/hicolor/scalable/apps"
printf '#!/bin/sh\n' > "$here/bin/solidify-gui"
chmod +x "$here/bin/solidify-gui"
cp "$root/crates/solidify-gui/assets/linux/solidify.desktop" "$here/share/applications/"
cp "$root/brand/solidify-mark.svg" "$here/share/icons/hicolor/scalable/apps/solidify.svg"
cp "$root/scripts/install-linux-user.sh" "$here/install.sh"
data="$tmp/data"
mkdir -p "$data"
export XDG_DATA_HOME="$data"

check "install.sh runs" "$here/install.sh"
entry="$data/applications/solidify.desktop"
# The program is named by its whole path, a percent sign written twice (it starts a field code).
escaped=$(printf '%s' "$here" | sed 's/%/%%/g')
check "the entry names the program by its whole path" grep -qxF "Exec=\"$escaped/bin/solidify-gui\" %F" "$entry"
check "the rest of the entry is as shipped" grep -qxF "StartupWMClass=solidify" "$entry"
if command -v desktop-file-validate >/dev/null 2>&1; then
    check "the entry is a valid desktop file" desktop-file-validate "$entry"
fi
check "the icon is there" test -f "$data/icons/hicolor/scalable/apps/solidify.svg"
check "a second run changes nothing" "$here/install.sh"
check "--remove runs" "$here/install.sh" --remove
check "--remove takes the entry away" fails test -e "$entry"
check "--remove takes the icon away" fails test -e "$data/icons/hicolor/scalable/apps/solidify.svg"

# A folder name that a desktop entry cannot hold safely is refused, not written wrong.
bad="$tmp/with \"quote\""
mkdir -p "$bad/bin" "$bad/share/applications"
cp "$here/bin/solidify-gui" "$bad/bin/"
cp "$here/share/applications/solidify.desktop" "$bad/share/applications/"
cp "$here/install.sh" "$bad/install.sh"
check "a double quote in the folder name is refused" fails "$bad/install.sh"
check "and nothing is written for it" fails test -e "$entry"

if [ "$failures" -ne 0 ]; then
    echo "$failures check(s) failed"
    exit 1
fi
echo "all checks passed"
