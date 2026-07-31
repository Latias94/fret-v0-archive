#!/usr/bin/env python3
"""Keep the known U9 LegacyTypedValue debt from spreading."""

from __future__ import annotations

import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parent.parent
UI_SOURCE_ROOT = ROOT / "crates/fret-ui/src"
OWNER = UI_SOURCE_ROOT / "elements/runtime.rs"
MAX_OWNER_OCCURRENCES = 9


def main() -> int:
    try:
        owner_source = OWNER.read_text(encoding="utf-8")
    except OSError as error:
        print(f"[u9-retained-state-debt] FAIL: {error}", file=sys.stderr)
        return 2

    violations: list[str] = []
    owner_occurrences = owner_source.count("LegacyTypedValue")
    if owner_occurrences == 0:
        violations.append(
            "LegacyTypedValue reached zero; delete this temporary gate and its references"
        )
    elif owner_occurrences > MAX_OWNER_OCCURRENCES:
        violations.append(
            "LegacyTypedValue occurrence budget grew in runtime.rs: "
            f"observed {owner_occurrences}, maximum {MAX_OWNER_OCCURRENCES}"
        )

    for path in sorted(UI_SOURCE_ROOT.rglob("*.rs")):
        if path == OWNER:
            continue
        try:
            source = path.read_text(encoding="utf-8")
        except OSError as error:
            violations.append(f"could not read {path.relative_to(ROOT)}: {error}")
            continue
        if "LegacyTypedValue" in source:
            violations.append(
                f"LegacyTypedValue appeared outside runtime.rs in {path.relative_to(ROOT)}"
            )

    if violations:
        print(
            f"[u9-retained-state-debt] FAIL: {len(violations)} violation(s)",
            file=sys.stderr,
        )
        for violation in violations:
            print(f"  - {violation}", file=sys.stderr)
        return 1

    print(
        f"[u9-retained-state-debt] ok: {owner_occurrences}/{MAX_OWNER_OCCURRENCES} "
        "LegacyTypedValue occurrences remain in runtime.rs and none occur in other "
        "fret-ui source files; this shrinking budget proves neither ownership nor code safety"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
