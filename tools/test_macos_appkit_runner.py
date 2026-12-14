import tempfile
import unittest
from pathlib import Path

from macos_appkit_runner.stage import APPKIT, APPKIT_PATH, check, stage

PIN = """
[[package]]
name = "example-pin"
version = "1.2.3"
source = "registry+https://example.invalid/index"
checksum = "abc"
"""
PROBE = """
[[package]]
name = "pixelui-appkit-runner-probe"
version = "0.0.0"
"""
PROFILE = (
    "\n[profile.release]\nstrip = 'symbols'\n\n[profile.release-z]\nopt-level = 'z'\n"
)


class AppKitStagingTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.core, self.consumer = root / "core", root / "consumer"
        shell = self.core / APPKIT_PATH
        shell.mkdir(parents=True)
        for module in APPKIT:
            (shell / f"{module}.rs").write_text(f"// {module}\n")
        (self.core / "examples").mkdir()
        (self.core / "examples/gallery.rs").write_text("fn main() {}\n")
        (self.core / "Cargo.toml").write_text(PROFILE)
        (self.core / "Cargo.lock").write_text(PIN)
        stage(self.core, self.consumer)
        (self.consumer / "Cargo.lock").write_text(PIN + PROBE)

    def test_copy_keeps_original_pins_profile_and_sources(self):
        check(self.core, self.consumer)
        self.assertEqual((self.core / "Cargo.lock").read_text(), PIN)

    def test_changed_registry_checksum_is_rejected(self):
        (self.consumer / "Cargo.lock").write_text(PIN.replace('"abc"', '"bad"') + PROBE)
        with self.assertRaisesRegex(SystemExit, "registry pin changed"):
            check(self.core, self.consumer)

    def test_profile_override_is_rejected(self):
        manifest = self.consumer / "Cargo.toml"
        manifest.write_text(manifest.read_text() + "opt-level = 'z'\n")
        with self.assertRaisesRegex(SystemExit, "ordinary release profile"):
            check(self.core, self.consumer)

    def test_changes_to_gallery_or_shell_are_rejected(self):
        for relative, message in [
            ("examples/gallery.rs", "consumer source differs"),
            ("src/view.rs", "consumer shell differs"),
        ]:
            with self.subTest(relative=relative):
                path = self.consumer / relative
                before = path.read_text()
                path.write_text("// changed\n")
                with self.assertRaisesRegex(SystemExit, message):
                    check(self.core, self.consumer)
                path.write_text(before)


if __name__ == "__main__":
    unittest.main()
