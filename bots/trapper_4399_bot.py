#!/usr/bin/env python3
"""Trapper — Pure 4399 v4.0 stealth mine & choke-control bot (thin entry for shared _engine_4399)."""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from _engine_4399 import Master4399Bot, run_bot  # noqa: E402,F401

if __name__ == "__main__":
    run_bot("trapper")
