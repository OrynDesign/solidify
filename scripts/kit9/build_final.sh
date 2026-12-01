#!/bin/bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
# The kit 9, from the sources (the medium meshes of the truth parts and the CAD originals) to the commit of `last-rev` prepared and NOT pushed. Every output is in a new folder
# $KIT9_WORK/final-<TAG>/ (kit/, KIT.md, msg.txt, INFO.txt, info.json, check-edges.out). The conversions and the slow readings of the files are cached by the bytes of the files
# (cache/conv, cache/rows): a run with the same binaries and the same files redoes nothing, one with a new binary redoes only what its files change. Each step is a `validate` job (1 core).
# usage: build_final.sh BIN_DEFAULT BIN_NURBS BIN_BLENDS [TAG]       (BIN_NURBS is run with --nurbs, BIN_BLENDS with --blends; at the end of a day the same binary three times,
#   bin-base/solidify-sw-dev-<tip>-FINAL; on 30/11 before that: bin-base/solidify-sw-dev-1c7364b-FINAL twice and scratch/tubes/bin/solidify-tubes)
# env: ASSEMBLE=0 stops before the commit; REVIEW=DIR the worktree where the commit of last-rev is made (default: $KIT9_ROOT/review); KIT9_ROOT (default /tmp/solidify-work, the build
#   server's layout) and KIT9_WORK (default $KIT9_ROOT/scratch/kit9, the cache and the outputs). Afterwards: compare_runs.py OLD_RUN NEW_RUN says whether the layout is the same.
set -eu
H=$(cd "$(dirname "$0")" && pwd); R=${KIT9_ROOT:-/tmp/solidify_work}; K=${KIT9_WORK:-$R/scratch/kit9}; PY=${KIT9_PY:-$R/venv/bin/python}
BD=$(realpath "${1:?usage: build_final.sh BIN_DEFAULT BIN_NURBS BIN_BLENDS [TAG]}"); BN=$(realpath "${2:?}"); BB=$(realpath "${3:?}"); TAG=${4:-$(date +%H%M)}; OUT=$K/final-$TAG
[ ! -e "$OUT" ] || { echo "$OUT exists: pick another TAG"; exit 1; }
$H/convert9.sh "$BD" "$BN" "$BB"
KIT9_ROOT=$R KIT9_WORK=$K $PY $H/build_kit9.py build "$OUT" "$BD" "$BN" "$BB"
KIT9_ROOT=$R KIT9_WORK=$K $PY $H/finish_kit9.py "$OUT"
[ "${ASSEMBLE:-1}" = 0 ] || $H/assemble-kit9.sh "$OUT/kit" "$OUT/KIT.md" "$OUT/msg.txt"
echo "kit ready in $OUT (INFO.txt); the commit is prepared, nothing is pushed"
