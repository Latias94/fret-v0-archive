from __future__ import annotations

import json
from pathlib import Path

from _gate_lib import run_regex_gate


def _framework_skill_roots() -> list[Path]:
    metadata = json.loads(Path(".agents/skills/metadata.json").read_text(encoding="utf-8"))
    names = metadata["profiles"]["framework-dev"]
    roots = [Path(".agents/skills") / name for name in names]
    missing = [str(root) for root in roots if not root.is_dir()]
    if missing:
        raise SystemExit(f"framework-dev profile references missing skill roots: {', '.join(missing)}")
    return roots


def main() -> None:
    framework_skill_roots = _framework_skill_roots()
    legacy_owner_exceptions = {
        "fret-material-source-alignment",
        "fret-shadcn-source-alignment",
    }
    general_skill_roots = [
        root for root in framework_skill_roots if root.name not in legacy_owner_exceptions
    ]

    run_regex_gate(
        "frozen cookbook probes avoid explicit notify escape hatches",
        roots=[
            Path("apps/fret-cookbook/examples/hello.rs"),
            Path("apps/fret-cookbook/examples/simple_todo.rs"),
            Path("apps/fret-cookbook/examples/hello_counter.rs"),
            Path("apps/fret-cookbook/examples/overlay_basics.rs"),
            Path("apps/fret-cookbook/examples/text_input_basics.rs"),
            Path("apps/fret-cookbook/examples/commands_keymap_basics.rs"),
            Path("apps/fret-cookbook/examples/virtual_list_basics.rs"),
            Path("apps/fret-cookbook/examples/effects_layer_basics.rs"),
            Path("apps/fret-cookbook/examples/theme_switching_basics.rs"),
            Path("apps/fret-cookbook/examples/form_basics.rs"),
            Path("apps/fret-cookbook/examples/drag_basics.rs"),
        ],
        patterns=[
            r"\bcx\.notify\(",
            r"\bhost\.notify\(",
        ],
        include_glob="*.rs",
    )
    run_regex_gate(
        "active teaching surfaces do not invoke removed scaffolds",
        roots=[
            Path("README.md"),
            Path("apps/README.md"),
            Path("docs/README.md"),
            Path("docs/crate-usage-guide.md"),
            Path("docs/examples/README.md"),
            Path("docs/setup.md"),
            *framework_skill_roots,
        ],
        patterns=[
            r"\bcargo\s+run\s+-p\s+fretboard(?:-dev)?\s+--\s+(?:init|new)\b",
            r"^\s*(?:-|\d+\.)?\s*`?fretboard(?:-dev)?\s+(?:init|new)\b",
        ],
        include_glob="*.md",
    )
    run_regex_gate(
        "framework-dev skills do not teach frozen authoring APIs",
        roots=framework_skill_roots,
        patterns=[
            r"\bAppUi\b",
            r"\bElementContext\b",
            r"\bFretApp\b",
            r"\bIntoUiElement\b",
            r"\bIntoUiElementInExt\b",
            r"\bLocalState\b",
            r"\bModel\s*<",
            r"\bUiAppDriver\b",
            r"\bUiBuilder\b",
            r"\bUiHost\b",
            r"\bUiIntoElement\b",
            r"\bUiPatchTarget\b",
        ],
        include_glob="*.md",
    )
    run_regex_gate(
        "general framework-dev skills do not teach the frozen component aggregate",
        roots=general_skill_roots,
        patterns=[r"\bfret[-_]ui[-_]kit\b"],
        include_glob="*.md",
    )


if __name__ == "__main__":
    main()
