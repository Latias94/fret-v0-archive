#!/usr/bin/env python3
"""Validate the vNext behavior and performance mechanism baseline."""

from __future__ import annotations

import sys

from vnext_mechanism_baseline.checker import main


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
