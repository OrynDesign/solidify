#!/bin/bash
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.
# The kit 12 (the short kit of the chains and the shell, our file only) from the program BIN_DEFAULT: see build_kit12.py. usage: build_kit12.sh BIN_DEFAULT [TAG [OPTIONS of build_kit12.py]]   -> $KIT10_ROOT/scratch/kit12/kit-TAG/
set -eu
H=$(cd "$(dirname "$0")" && pwd); R=${KIT10_ROOT:-/tmp/solidify_work}; PY=${KIT10_PY:-$R/venv/bin/python}
BD=$(realpath "${1:?usage: build_kit12.sh BIN_DEFAULT [TAG]}"); TAG=${2:-$(date +%H%M)}
exec $PY $H/build_kit12.py "$R/scratch/kit12/kit-$TAG" "$BD" "${@:3}"
