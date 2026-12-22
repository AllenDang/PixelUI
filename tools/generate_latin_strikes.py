#!/usr/bin/env python3
"""Extract PixelUI Latin UI subsets from the upstream proportional Latin BDFs."""
import argparse
import re
from pathlib import Path

ASSETS = Path(__file__).resolve().parents[1] / "src/widgets/fonts"


def selected(code):
    return (0x20 <= code <= 0x7e or 0xa0 <= code <= 0x24f
            or 0x2000 <= code <= 0x206f or 0x2190 <= code <= 0x21af
            or code in (0x2212, 0x2318))


def strike(source, size):
    bdf = source.read_text(encoding="utf-8")
    assert f"PIXEL_SIZE {size}\n" in bdf
    ascent = int(re.search(r"^FONT_ASCENT (\d+)$", bdf, re.M)[1])
    assert ascent == size + 1
    assert "FONT_DESCENT 3\n" in bdf
    glyphs = {}
    for block in re.findall(r"^STARTCHAR [^\n]+\n(.*?)^ENDCHAR$", bdf, re.M | re.S):
        code = int(re.search(r"^ENCODING (-?\d+)$", block, re.M)[1])
        if not selected(code):
            continue
        advance = int(re.search(r"^DWIDTH (\d+) 0$", block, re.M)[1])
        w, h, left, bottom = map(int, re.search(r"^BBX ([^\n]+)$", block, re.M)[1].split())
        top = ascent - bottom - h
        rows = block.split("BITMAP\n", 1)[1].splitlines()
        assert len(rows) == h <= 14 and 0 <= w <= 16
        assert 0 <= left <= left + w <= advance and -1 <= top <= top + h <= size + 4
        # Leftmost pixel in bit 15. BDF pads its rows to whole bytes.
        masks = b"".join((int(row, 16) << (16 - 4 * len(row))).to_bytes(2, "big")
                         for row in rows)
        assert code not in glyphs
        glyphs[code] = (code.to_bytes(2, "big") + bytes((advance, left, top & 0xff, h))
                        + masks.ljust(28, b"\0"))
    assert set(range(32, 127)) <= glyphs.keys()
    return b"".join(glyphs[code] for code in sorted(glyphs))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bdf10", type=Path)
    parser.add_argument("bdf12", type=Path)
    args = parser.parse_args()
    for size, source in [(10, args.bdf10), (12, args.bdf12)]:
        (ASSETS / f"pixelui-latin-{size}.bin").write_bytes(strike(source, size))
