#!/bin/bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
# Stage 1 of the kit 9: the medium mesh of every truth part converted by the three programs, one `light` job each, into a cache keyed by the program's own bytes (the same binary
# twice is converted once: a final run that changes only one binary redoes only that mode). Never deletes: a finished file is kept. The fine mesh of the part of FINE (build_kit9.py)
# is `PART-fine`, from PART/fine.stl. usage: convert9.sh BIN_DEFAULT BIN_NURBS BIN_BLENDS   -> $KIT9_WORK/cache/conv/<sha12 of the binary>/<mode>/<part>.step (+ .log)
set -u
R=${KIT9_ROOT:-/tmp/solidify_work}; K=${KIT9_WORK:-$R/scratch/kit9}; W=$R/scratch/truth/work
BD=${1:?usage: convert9.sh BIN_DEFAULT BIN_NURBS BIN_BLENDS}; BN=${2:?}; BB=${3:?}
for b in "$BD" "$BN" "$BB"; do [ -x "$b" ] || { echo "no such program: $b" >&2; exit 1; }; done
# the labels and the flags of the two slots of variants: `--nurbs` and `--blends`, or ANOTHER PROGRAM under a label of its own (KIT9_SIDE2=v3x KIT9_FLAG2= : its normal conversion); KIT9_NO_SIDE2=1, KIT9_NO_SIDE3=1 (KIT9_NO_BLENDS=1) leave a slot out
S2=${KIT9_SIDE2:-nurbs}; F2=${KIT9_FLAG2---nurbs}; S3=${KIT9_SIDE3:-blends}; F3=${KIT9_FLAG3---blends}
specs="ours:$BD:"
[ "${KIT9_NO_SIDE2:-0}" = 1 ] || specs="$specs $S2:$BN:$F2"
[ "${KIT9_NO_SIDE3:-0}" = 1 ] || [ "${KIT9_NO_BLENDS:-0}" = 1 ] || specs="$specs $S3:$BB:$F3"
for spec in $specs; do
  mode=${spec%%:*}; rest=${spec#*:}; bin=${rest%%:*}; flag=${rest#*:}
  d=$K/cache/conv/$(sha1sum "$bin" | cut -c1-12)/$mode; mkdir -p "$d"
  for p in $(ls $W) part_21-fine; do
    [ -s "$d/$p.step" ] && continue
    case $p in *-fine) mesh=$W/${p%-fine}/fine.stl;; *) mesh=$W/$p/medium.stl;; esac
    $R/bin/light "$bin" convert $flag $mesh -o "$d/$p.tmp.step" --overwrite > "$d/$p.log" 2>&1 && mv "$d/$p.tmp.step" "$d/$p.step" || echo "FAILED $mode $p (see $d/$p.log)" >&2
  done
  echo "$mode $d"
done
