#!/usr/bin/env python3
"""Measure the public native watch loop from atomic save to committed frame.

The U2 corpus uses application-tip source-shape proxies. U11 must rerun the same
corpus IDs against the final public vNext APIs before comparing Subsecond.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path
from typing import Sequence

from vnext_live_code_latency import protocol, runner


REPOSITORY_ROOT = Path(__file__).resolve().parent.parent


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--samples", type=int, default=30)
    parser.add_argument("--warmups", type=int, default=3)
    parser.add_argument("--poll-ms", type=int, default=800)
    parser.add_argument("--timeout-ms", type=int, default=240_000)
    parser.add_argument("--startup-timeout-ms", type=int, default=240_000)
    parser.add_argument("--profile", default="dev-fast")
    parser.add_argument("--initial-ready-wait-ms", type=int, default=3_000)
    parser.add_argument(
        "--corpus",
        dest="corpora",
        action="append",
        choices=protocol.CORPUS_IDS,
        help="Measure only the named corpus; repeat to select more than one.",
    )
    parser.add_argument("--artifact-dir", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument(
        "--allow-unqualified-environment",
        action="store_true",
        help="Run a diagnostic smoke even when immutable-source or display preflight fails.",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    try:
        result = runner.run_measurement(args, root=REPOSITORY_ROOT)
    except (OSError, RuntimeError, TimeoutError, ValueError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    for corpus_id, summary in result["corpora"].items():
        if summary["status"] == "valid":
            print(
                f"{corpus_id}: {summary['valid_samples']} samples "
                f"p50={summary['p50_ms']:.3f} ms "
                f"p95={summary['p95_ms']:.3f} ms"
            )
    if result["campaign_status"] != "valid":
        print(
            f"error: campaign invalid: {result['validation_errors']}",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
