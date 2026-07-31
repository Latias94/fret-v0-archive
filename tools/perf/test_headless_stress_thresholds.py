from __future__ import annotations

import importlib.util
import json
import pathlib
import sys
import tempfile
import unittest
from unittest import mock


TOOLS_PERF = pathlib.Path(__file__).resolve().parent
WORKSPACE_ROOT = TOOLS_PERF.parents[1]


def _load_gate(name: str):
    path = TOOLS_PERF / f"{name}.py"
    spec = importlib.util.spec_from_file_location(name, path)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"unable to load {path}")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class HeadlessStressThresholdTests(unittest.TestCase):
    def test_missing_metrics_and_invalid_threshold_types_fail_closed(self) -> None:
        for gate_name in (
            "headless_quad_material_stress_gate",
            "headless_svg_atlas_stress_gate",
        ):
            for invalid_value in ("not-an-integer", True):
                with self.subTest(gate=gate_name, invalid_value=invalid_value):
                    self._assert_gate_fails_closed(gate_name, invalid_value)

    def _assert_gate_fails_closed(self, gate_name: str, invalid_value: object) -> None:
        gate = _load_gate(gate_name)
        target_dir = WORKSPACE_ROOT / "target"
        target_dir.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=target_dir) as tmp:
            root = pathlib.Path(tmp)
            baseline = root / "baseline.json"
            baseline.write_text(
                json.dumps(
                    {
                        "schema_version": 1,
                        "thresholds": {
                            "metric_that_was_not_emitted": 1,
                            "frames": invalid_value,
                        },
                    }
                ),
                encoding="utf-8",
            )

            def fake_run(_cmd, _cwd, _env, stdout_path, stderr_path):
                stdout_path.write_text("", encoding="utf-8")
                stderr_path.write_text("", encoding="utf-8")
                return 0

            def fake_extract(_text, regex):
                if regex is gate._PERF_RE:
                    return {"frames": "1"}
                return {}

            argv = [
                str(TOOLS_PERF / f"{gate_name}.py"),
                "--baseline",
                str(baseline),
                "--out-dir",
                str(root / "out"),
                "--frames",
                "1",
                "--attempts",
                "1",
                "--no-release",
            ]
            if gate_name == "headless_quad_material_stress_gate":
                argv.extend(("--group-n", "1"))
            with (
                mock.patch.object(gate, "_run", fake_run),
                mock.patch.object(gate, "_extract_last_match", fake_extract),
                mock.patch.object(sys, "argv", argv),
            ):
                self.assertEqual(gate.main(), 1)

            summary = json.loads(
                (root / "out" / "attempt-1" / "summary.json").read_text(
                    encoding="utf-8"
                )
            )
            failures = summary["failures"]
            self.assertTrue(
                any("metric_that_was_not_emitted" in item for item in failures)
            )
            self.assertIn(
                f"threshold:frames:invalid_type:{type(invalid_value).__name__}",
                failures,
            )


if __name__ == "__main__":
    unittest.main()
