#!/usr/bin/env python3
"""Focused tests for live-code latency environment qualification."""

from __future__ import annotations

import unittest

from vnext_live_code_latency import environment


class LiveCodeLatencyEnvironmentTests(unittest.TestCase):
    def test_asleep_display_is_an_explicit_campaign_blocker(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": "Displays:\n  Main:\n    Online: Yes\n    Display Asleep: Yes",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertIn("display-asleep", blockers)

    def test_offline_display_is_an_explicit_campaign_blocker(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": "Displays:\n  Main:\n    Online: No\n    Display Asleep: No",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertIn("display-not-online", blockers)

    def test_unknown_awake_state_is_an_explicit_campaign_blocker(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": "Displays:\n  Main:\n    Online: Yes",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertIn("display-awake-state-unavailable", blockers)

    def test_user_active_assertion_qualifies_missing_sleep_field(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": "Displays:\n  Main:\n    Online: Yes",
                "display_assertions": "Assertion status system-wide:\n  UserIsActive 1",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertEqual([], blockers)

    def test_explicit_asleep_overrides_user_active_assertion(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": (
                    "Displays:\n  Main:\n    Online: Yes\n    Display Asleep: Yes"
                ),
                "display_assertions": "Assertion status system-wide:\n  UserIsActive 1",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertIn("display-asleep", blockers)

    def test_awake_online_display_qualifies_native_environment(self) -> None:
        blockers = environment.environment_blockers(
            {
                "target_triple": "aarch64-apple-darwin",
                "display_state": "Displays:\n  Main:\n    Online: Yes\n    Display Asleep: No",
                "power_mode": "Now drawing from 'AC Power'",
            }
        )

        self.assertEqual([], blockers)


if __name__ == "__main__":
    unittest.main()
