from __future__ import annotations

import tempfile
import unittest
from pathlib import Path
from unittest import mock

import skills_release_version as release


class SkillsReleaseVersionTests(unittest.TestCase):
    def test_first_version_is_a_release(self) -> None:
        self.assertEqual(
            release.release_outputs("1.2.3", None),
            {
                "bumped": "true",
                "new_version": "1.2.3",
                "tag": "fret-skills-v1.2.3",
            },
        )

    def test_equal_version_is_not_a_release(self) -> None:
        self.assertEqual(
            release.release_outputs("1.2.3", "1.2.3"), {"bumped": "false"}
        )

    def test_increased_version_is_a_release(self) -> None:
        self.assertEqual(
            release.release_outputs("1.3.0", "1.2.9")["tag"],
            "fret-skills-v1.3.0",
        )

    def test_decreased_or_malformed_versions_fail(self) -> None:
        for new_version, old_version in (
            ("1.2.2", "1.2.3"),
            ("1.2.3\nbumped=true", "1.2.2"),
            (None, "1.2.2"),
            ("1.2.3", "not-a-version"),
        ):
            with self.subTest(new=new_version, old=old_version):
                with self.assertRaises(ValueError):
                    release.release_outputs(new_version, old_version)

    def test_all_zero_before_has_no_previous_version(self) -> None:
        with mock.patch.object(release.subprocess, "run") as run:
            self.assertIsNone(release.previous_version("0" * 40))
        run.assert_not_called()

    def test_existing_metadata_without_a_valid_version_fails(self) -> None:
        for metadata in ("{}", '{"version":null}', "[]"):
            with self.subTest(metadata=metadata):
                with self.assertRaises(ValueError):
                    release.read_version(metadata)

    def test_main_writes_only_validated_outputs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            metadata_path = Path(tmp) / "metadata.json"
            metadata_path.write_text('{"version":"1.2.3"}', encoding="utf-8")
            output_path = Path(tmp) / "github-output"
            with (
                mock.patch.object(release, "previous_version", return_value="1.2.2"),
                mock.patch.object(release, "METADATA_PATH", metadata_path),
                mock.patch.object(
                    release.sys,
                    "argv",
                    ["skills_release_version.py", "before", str(output_path)],
                ),
            ):
                self.assertEqual(release.main(), 0)

            self.assertEqual(
                output_path.read_text(encoding="utf-8"),
                "bumped=true\nnew_version=1.2.3\ntag=fret-skills-v1.2.3\n",
            )


if __name__ == "__main__":
    unittest.main()
