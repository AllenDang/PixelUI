"""Small synthetic fixtures for the live linker attribution diagnostic."""

import unittest

from gallery_link_map import attribute


class LinkMapTests(unittest.TestCase):
    def test_coff_does_not_double_charge_aliases_or_data(self):
        source = """Address  Size     Align Out     In      Symbol
00001000 00000070  4096 .text
00001000 00000010    16         C:/path with spaces/a.o:(.text)
00001000 00000000     0                 pixelui::raster::draw
00001000 00000000     0                 pixelui::raster::alias
00001010 00000008     4         C:/a.o:(.text$aa)
00001010 00000000     0                 pixelui::same_implementation
00001010 00000000     0                 winit::same_implementation
00001020 00000020     4         C:/a.o:(.text)
00001020 00000000     0                 ?UnknownCxxSymbol
00002000 00000064  4096 .rdata
00002000 00000064     4         C:/a.o:(.rdata)
00002000 00000000     0                 pixelui::table
"""
        fmt, named, unclassified = attribute(source)
        self.assertEqual(fmt, "coff-lld-text-sections")
        self.assertEqual(dict(named), {"pixelui": 16})
        self.assertEqual(unclassified, 8 + 32)

    def test_apple_and_elf_still_attribute_named_rust_symbols(self):
        cases = {
            "apple-ld-live-symbols": "# Symbols:\n0x1000 0x10 [ 1] __ZN7pixelui4drawE\n"
            "# Dead Stripped Symbols:\n0x1200 0x80 [ 1] __ZN7pixelui4deadE\n",
            "elf-lld-text-sections": "VMA LMA Size Align Out In Symbol\n"
            "1000 1000 10 4 foo.o:(.text._ZN7pixelui4drawE)\n",
        }
        for fmt, source in cases.items():
            with self.subTest(fmt=fmt):
                actual, named, unknown = attribute(source)
                self.assertEqual(
                    (actual, dict(named), unknown), (fmt, {"pixelui": 16}, 0)
                )

    def test_elf_demangled_names_with_spaces_and_folded_owners(self):
        source = """VMA LMA Size Align Out In Symbol
1000 1000 10 4 C:/path with spaces/a.o:(.text.<std::Cache>::lookup::<std::Path, core::Option>)
1010 1010 08 4 a.o:(.text.unlikely.alloc::check)
1018 1018 08 4 a.o:(.text.<std::Path as core::Trait>::check)
1020 1020 10 4 a.o:(.text.pixelui::check)
1020 1020 10 4 a.o:(.text.winit::check)
1030 1030 08 4 a.o:(.rodata.alloc::check)
"""
        _, named, unknown = attribute(source)
        self.assertEqual(dict(named), {"std": 16, "alloc": 8})
        self.assertEqual(unknown, 8 + 16)

    def test_elf_demangled_row_can_name_a_v0_contribution(self):
        source = """VMA LMA Size Align Out In Symbol
1000 1000 10 4         a.o:(.text._Rv0_name)
1000 1000 10 1                 <std::Cache>::lookup
1008 1008 08 1                 alloc::interior
1010 1010 08 4         a.o:(.text._Rv0_folded)
1010 1010 08 1                 pixelui::visible
1010 1010 08 1                 winit::alias
1020 1020 08 4         a.o:(.rodata._Rv0_unrelated)
1020 1020 08 1                 pixelui::table
"""
        _, named, unknown = attribute(source)
        self.assertEqual(dict(named), {"std": 16})
        self.assertEqual(unknown, 8)

    def test_missing_coff_text_is_not_a_successful_empty_report(self):
        with self.assertRaisesRegex(ValueError, "no live COFF"):
            attribute(
                "Address  Size     Align Out     In      Symbol\n00002000 00000064  4096 .rdata\n"
            )


if __name__ == "__main__":
    unittest.main()
