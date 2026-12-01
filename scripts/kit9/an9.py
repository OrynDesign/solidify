#!/usr/bin/env python3
# Copyright (c) 2026 Edoardo Guerra
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional terms (GPLv3 section 7): see the file NOTICE.

"""an9.py REPORT.json [--targets KIT/targets] [--only pairs|survey|battery|slow]: the analyser of the report of the kit 9 (the code is ../fusion_pairs.py)."""
import os
import runpy
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
runpy.run_module("fusion_pairs", run_name="__main__")
