#!/usr/bin/env python3
"""Convert the CC BY 4.0 Aseprite UI font sheets to PixelUI records.

Pass the upstream data/fonts directory (also found in an Aseprite installation).
Pillow is required only for regenerating the checked-in files.
"""

from pathlib import Path
import sys

from PIL import Image


# Only symbols needed by the studio UI and not available in both source sheets.
EXTRAS = {
    '…': ['.....', '.....', '.....', '.....', '#.#.#'],
    '−': ['.....', '.....', '#####', '.....', '.....'],
    '→': ['...#.', '....#', '#####', '....#', '...#.'],
    '⌘': ['##.##', '##.##', '.###.', '##.##', '##.##'],
    '✓': ['....#', '....#', '#..#.', '#.#..', '.#...'],
    '▸': ['#..', '##.', '###', '##.', '#..'],
}


def cells(sheet):
    x, y, row_height = 0, 0, 1
    key = sheet.getpixel((0, 0))
    while y < sheet.height:
        if sheet.getpixel((x, y)) == key:
            x += 1
        else:
            w, h = 1, 1
            while x + w < sheet.width and sheet.getpixel((x + w, y)) != key:
                w += 1
            while y + h < sheet.height and sheet.getpixel((x, y + h)) != key:
                h += 1
            yield sheet.crop((x, y, x + w, y + h))
            x += w
            row_height = max(h, row_height)
        if x == sheet.width:
            x, y, row_height = 0, y + row_height, 1


def glyph_record(code, width, rows):
    assert 0 <= width <= 16 and len(rows) <= 14
    return (code.to_bytes(2, 'big') + bytes([width, 0, 0, len(rows)])
            + b''.join(row.to_bytes(2, 'big') for row in rows + [0] * (14 - len(rows))))


def strike(source, height):
    sheet = Image.open(source).convert('RGBA')
    atlas = list(cells(sheet))
    output = bytearray()
    codes = set(range(32, 127)) | {ord('·'), ord('×')} | set(map(ord, EXTRAS))
    for code in sorted(codes):
        if chr(code) in EXTRAS:
            pattern = EXTRAS[chr(code)]
            rows = [0] * (height - len(pattern)) + [int(''.join('1' if c == '#' else '0' for c in r), 2) << (16 - len(r)) for r in pattern]
            output.extend(glyph_record(code, len(pattern[0]) + 1, rows))
        else:
            glyph = atlas[code - 32]
            assert glyph.height == height
            rows = [sum(0x8000 >> x for x in range(glyph.width)
                        if glyph.getpixel((x, y)) == (0, 0, 0, 255)) for y in range(height)]
            width = glyph.width
            if not any(rows) and code != 32:
                if code == ord('×'):
                    rows, width = [0xa000, 0x4000, 0xa000, 0, 0], 4
                elif code == ord('·'):
                    rows, width = [0, 0, 0x8000, 0, 0], 2
                else:
                    width = 0  # Let unsupported glyphs fall back to shaping.
            output.extend(glyph_record(code, width, rows))
    return output


def main():
    upstream = Path(sys.argv[1])
    target = Path(__file__).resolve().parents[1] / 'src/widgets/fonts'
    for name, height in [('aseprite_font', 7), ('aseprite_mini', 5)]:
        (target / f'{name}.bin').write_bytes(strike(upstream / f'{name}.png', height))


if __name__ == '__main__':
    main()
