import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import stage_desktop_runner_lifecycle as fixture
import tomllib

FIXTURE_PIN = f'\n[[package]]\nname = "{fixture.NAME}"\nversion = "0.0.0"\n'


def mock_resolve(manifest):
    with manifest.with_name("Cargo.lock").open("a", encoding="utf-8") as lock:
        lock.write(FIXTURE_PIN)


class StageDesktopRunnerLifecycleTests(unittest.TestCase):
    def test_keeps_the_scenario_and_all_existing_pins(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "fixture"
            with patch.object(fixture, "resolve", mock_resolve):
                fixture.stage(output)
            original = fixture.ROOT / "tools/linux_native_shell/src/runner_lifecycle.rs"
            scenario = (output / "src/main.rs").read_text(encoding="utf-8")
            self.assertEqual(
                scenario.replace(fixture.PUBLIC_RUNNER, fixture.PRIVATE_RUNNER),
                original.read_text(encoding="utf-8"),
            )
            before = tomllib.loads((fixture.ROOT / "Cargo.lock").read_text())
            after = tomllib.loads((output / "Cargo.lock").read_text())
            self.assertEqual(after["package"].pop()["name"], fixture.NAME)
            self.assertEqual(after, before)
            root_profile = tomllib.loads((fixture.ROOT / "Cargo.toml").read_text())[
                "profile"
            ]["release"]
            staged_profile = tomllib.loads((output / "Cargo.toml").read_text())[
                "profile"
            ]
            self.assertEqual(staged_profile, {"release": root_profile})
            with self.assertRaises(FileExistsError):
                fixture.stage(output)
            self.assertEqual(
                (output / "src/main.rs").read_text(encoding="utf-8"), scenario
            )

    def test_rejects_a_different_registry_checksum(self):
        control = (
            '[[package]]\nname = "dependency"\nversion = "1.0.0"\nchecksum = "old"\n'
        )
        with self.assertRaisesRegex(SystemExit, "changed a locked dependency"):
            fixture.check_pins(control, control.replace('"old"', '"new"') + FIXTURE_PIN)
