#!/usr/bin/env python3

from __future__ import annotations

import contextlib
import importlib.util
import io
import sys
import tempfile
import unittest
from copy import deepcopy
from pathlib import Path
from types import ModuleType
from typing import Any
from unittest.mock import patch

from vnext_topology import ledger, service
from test_vnext_topology_support import metadata_for, valid_config


def load_cli_module() -> ModuleType:
    path = Path(__file__).with_name("check_vnext_topology.py")
    spec = importlib.util.spec_from_file_location("check_vnext_topology", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CLI = load_cli_module()


class VnextTopologyIntegrationTests(unittest.TestCase):
    def check(
        self,
        root: Path,
        config: dict[str, Any],
        metadata: dict[str, Any] | None = None,
    ) -> list[ledger.Violation]:
        frozen_config = valid_config()
        frozen_package_digest = ledger.package_final_contract_digest(
            frozen_config["packages"],
            future_target_packages=ledger.FROZEN_FUTURE_TARGET_PACKAGES,
        )
        frozen_target_roles = {
            name: entry["role"]
            for name, entry in frozen_config["target_packages"].items()
        }
        with (
            patch.object(
                ledger,
                "FROZEN_PACKAGE_FINAL_CONTRACT_DIGEST",
                frozen_package_digest,
            ),
            patch.object(ledger, "FROZEN_TARGET_PACKAGE_ROLES", frozen_target_roles),
            patch.object(
                ledger,
                "FROZEN_TARGET_PROFILES",
                deepcopy(frozen_config["target_profiles"]),
            ),
            patch.object(
                ledger,
                "FROZEN_PRESENT_TARGET_PACKAGES",
                frozenset(
                    name
                    for name, entry in frozen_config["target_packages"].items()
                    if entry["presence_state"] == "present"
                ),
            ),
        ):
            return service.check_topology(
                config,
                metadata or metadata_for(root, config),
                root=root,
            )

    def test_complete_valid_ledger_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)

            self.assertEqual([], self.check(root, valid_config()))


class VnextTopologyCliTests(unittest.TestCase):
    def test_success_preserves_cli_output_and_relative_manifest_resolution(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            config = valid_config()
            metadata = metadata_for(root, config)
            stdout = io.StringIO()
            with (
                patch.object(CLI.ledger, "load_disposition", return_value=config) as load,
                patch.object(CLI.workspace, "cargo_metadata", return_value=metadata) as cargo,
                patch.object(CLI.service, "check_topology", return_value=[]) as check,
                contextlib.redirect_stdout(stdout),
            ):
                exit_code = CLI.main(
                    [
                        "--root",
                        str(root),
                        "--manifest",
                        "tools/vnext/package_disposition.toml",
                    ]
                )

            self.assertEqual(0, exit_code)
            load.assert_called_once_with(root / "tools/vnext/package_disposition.toml")
            cargo.assert_called_once_with(root)
            check.assert_called_once_with(config, metadata, root=root)
            self.assertEqual(
                "[vnext-topology] ok: 7 packages classified; "
                "1 app-only packages have explicit CI profiles\n",
                stdout.getvalue(),
            )

    def test_violation_preserves_cli_error_output_and_exit_code(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp).resolve()
            config = valid_config()
            metadata = metadata_for(root, config)
            violation = ledger.Violation(
                "removed-package-reference",
                "removed package 'fret-old' remains referenced",
                path=root / "docs/current.md",
                line_no=3,
            )
            stderr = io.StringIO()
            with (
                patch.object(CLI.ledger, "load_disposition", return_value=config),
                patch.object(CLI.workspace, "cargo_metadata", return_value=metadata),
                patch.object(CLI.service, "check_topology", return_value=[violation]),
                contextlib.redirect_stderr(stderr),
            ):
                exit_code = CLI.main(["--root", str(root)])

            self.assertEqual(1, exit_code)
            self.assertEqual(
                "[vnext-topology] FAIL: 1 violation(s)\n"
                "  - docs/current.md:3: removed-package-reference: "
                "removed package 'fret-old' remains referenced\n",
                stderr.getvalue(),
            )

    def test_input_error_preserves_cli_error_output_and_exit_code(self) -> None:
        stderr = io.StringIO()
        with (
            patch.object(CLI.ledger, "load_disposition", side_effect=OSError("missing ledger")),
            patch.object(CLI.workspace, "cargo_metadata") as cargo,
            contextlib.redirect_stderr(stderr),
        ):
            exit_code = CLI.main([])

        self.assertEqual(2, exit_code)
        cargo.assert_not_called()
        self.assertEqual("error: missing ledger\n", stderr.getvalue())


if __name__ == "__main__":
    unittest.main()
