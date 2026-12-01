#!/bin/bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
# Builds `last-rev` as ONE commit on top of the current sw-dev tip (rebase, never merge): kit/ (from KITDIR) + KIT.md + every report*/ folder found on origin/last-rev.
# Does NOT push: prints the push command (with the full hash of origin/last-rev as the lease). usage: assemble-kit9.sh KITDIR KITMD MSGFILE   (the three paths are made absolute first)
# No recursive deletion: `git reset --hard sw-dev` drops the tracked kit of the previous commit by itself. env: REVIEW (default $KIT9_ROOT/review, the worktree of the branch last-rev;
# a detached one does for a rehearsal that must not touch it), KIT9_ROOT (default /tmp/solidify-work; its swdev/ is the worktree of sw-dev).
set -eu
R=${KIT9_ROOT:-/tmp/solidify_work}
KD=$(realpath "${1:?usage: assemble-kit9.sh KITDIR KITMD MSGFILE}"); KM=$(realpath "${2:?}"); MSG=$(realpath "${3:?}")
[ -d "$KD" ] && [ -s "$KM" ] && [ -s "$MSG" ] || { echo "kit dir, KIT.md or message file missing"; exit 1; }
cd "${REVIEW:-$R/review}"
git fetch -q origin
OLD=$(git rev-parse origin/last-rev)
SWDEV=$(git -C $R/swdev rev-parse sw-dev)
git reset -q --hard $SWDEV
for d in $(git ls-tree --name-only $OLD | grep -E '^report[0-9a-z-]*$'); do git checkout -q $OLD -- $d; done
mkdir -p kit; cp -r "$KD"/* kit/; cp "$KM" KIT.md
git add -f KIT.md kit report*
git commit -q -F "$MSG"
echo "last-rev = $(git rev-parse HEAD) on sw-dev $SWDEV; files in the commit: $(git show --stat --format= HEAD | tail -1)"
echo "reports kept: $(git ls-tree --name-only HEAD | grep -E '^report' | tr '\n' ' ')"
echo "PUSH:  git push --force-with-lease=last-rev:$OLD origin last-rev"
