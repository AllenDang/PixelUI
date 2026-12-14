import unittest
from textwrap import indent

import gallery_source


class GallerySourceTests(unittest.TestCase):
    def test_one_factory_per_panel_in_both_consumers(self):
        names = gallery_source.panel_examples()
        gallery = gallery_source.source()
        self.assertEqual(len(names), 12)
        self.assertEqual(len(set(names)), len(names))
        self.assertEqual(gallery.count("pub mod panel_support {"), 1)
        self.assertNotIn("#[path", gallery)
        for name in names:
            with self.subTest(panel=name):
                standalone = gallery_source.source(name)
                self.assertEqual(standalone.count("pub mod panel_support {"), 1)
                self.assertNotIn("#[path", standalone)
                panel = gallery_source.ROOT / "examples/panels" / f"{name}.rs"
                body = indent(panel.read_text(encoding="utf-8").rstrip(), "    ")
                self.assertEqual(standalone.count(body), 1)
                self.assertEqual(gallery.count(body), 1)
                self.assertIn("pub use panel::{build, main};", standalone)

    def test_generated_grammar_is_current(self):
        grammar = gallery_source.ROOT / "docs/api/gallery.gbnf"
        self.assertEqual(
            grammar.read_text(encoding="utf-8"),
            gallery_source.grammar(gallery_source.source()),
        )
