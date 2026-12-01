#!/bin/bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
# The kit 10 (the short kit of the tangent chains) from the program BIN_DEFAULT: see build_chains.py. usage: build_chains.sh BIN_DEFAULT [TAG]   -> $KIT10_ROOT/scratch/chaindiag/kit-TAG/
set -eu
H=$(cd "$(dirname "$0")" && pwd); R=${KIT10_ROOT:-/tmp/solidify_work}; PY=${KIT10_PY:-$R/venv/bin/python}
BD=$(realpath "${1:?usage: build_chains.sh BIN_DEFAULT [TAG]}"); TAG=${2:-chains}
exec $PY $H/build_chains.py build "$R/scratch/chaindiag/kit-$TAG" "$BD"
