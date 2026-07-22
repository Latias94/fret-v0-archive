#!/usr/bin/env python3

from __future__ import annotations

from contextlib import redirect_stderr
import importlib.util
import io
from pathlib import Path
import sys
import tempfile
from types import ModuleType
import unittest
from unittest import mock


def load_execution_surface_module() -> ModuleType:
    path = Path(__file__).with_name("check_execution_surface.py")
    spec = importlib.util.spec_from_file_location("check_execution_surface", path)
    assert spec is not None
    module = importlib.util.module_from_spec(spec)
    assert spec.loader is not None
    sys.modules[spec.name] = module
    spec.loader.exec_module(module)
    return module


CHECKER = load_execution_surface_module()


def write(root: Path, relative: str, source: str) -> None:
    path = root / relative
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(source, encoding="utf-8")


class ExecutionSurfaceTests(unittest.TestCase):
    def check(self, root: Path) -> tuple[int, str]:
        stderr = io.StringIO()
        with (
            mock.patch.object(CHECKER, "_repo_root", return_value=root),
            redirect_stderr(stderr),
        ):
            return CHECKER.main([]), stderr.getvalue()

    def test_core_test_threads_are_outside_the_authoring_execution_surface(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            write(
                root,
                "crates/fret-runtime/tests/thread_probe.rs",
                "fn probe() { std::thread::spawn(|| {}); }\n",
            )

            result, stderr = self.check(root)

        self.assertEqual(0, result, stderr)

    def test_ecosystem_threads_remain_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            write(
                root,
                "ecosystem/example/src/lib.rs",
                "fn probe() { std::thread::spawn(|| {}); }\n",
            )

            result, stderr = self.check(root)

        self.assertEqual(1, result)
        self.assertIn("no-raw-thread-spawn", stderr)
        self.assertIn("ecosystem/example/src/lib.rs", stderr)

    def test_ecosystem_test_threads_are_outside_the_authoring_execution_surface(
        self,
    ) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            write(
                root,
                "ecosystem/example/tests/thread_probe.rs",
                "fn probe() { std::thread::spawn(|| {}); }\n",
            )

            result, stderr = self.check(root)

        self.assertEqual(0, result, stderr)


if __name__ == "__main__":
    unittest.main()
