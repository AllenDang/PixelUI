"""Keep the demonstration surface small without losing internal reproducers."""

import tomllib
import unittest

import gallery_source
from consumer_lock import check_pins
from example_probes import PROBE_DIR, PROBE_MANIFEST, ROOT


class ExampleProbeTests(unittest.TestCase):
    def test_public_examples_cover_blank_notes_and_gallery(self):
        root = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        examples = {e["name"]: e["path"] for e in root["example"]}
        self.assertFalse(root["package"]["autoexamples"])
        self.assertEqual(examples, {
            "minimal": "examples/minimal.rs",
            "gallery": "examples/gallery.rs",
            "quick_notes": "examples/quick_notes.rs",
        })
        self.assertTrue({"/.github/", "/crates/", "/tests/", "/tools/"} <= set(root["package"]["exclude"]))
        self.assertEqual({p.name for p in (ROOT / "examples").glob("*.rs")}, {
            "minimal.rs", "gallery.rs", "quick_notes.rs",
        })

    def test_probe_targets_are_private_and_keep_the_existing_pins(self):
        probe = tomllib.loads(PROBE_MANIFEST.read_text(encoding="utf-8"))
        root = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        self.assertFalse(probe["package"]["publish"])
        self.assertEqual(probe["profile"], root["profile"])
        targets = {entry["name"]: entry["path"] for entry in probe["bin"]}
        self.assertTrue(set(gallery_source.panel_examples()) <= set(targets))
        self.assertTrue({"native_ime_probe", "appkit_text_client", "pan_v1", "gallery_appkit_experiment"} <= set(targets))
        for path in targets.values():
            self.assertTrue((PROBE_DIR / path).is_file(), path)
        check_pins(
            (ROOT / "Cargo.lock").read_text(encoding="utf-8"),
            (PROBE_DIR / "Cargo.lock").read_text(encoding="utf-8"),
            probe["package"]["name"],
        )
