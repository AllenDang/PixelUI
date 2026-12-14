"""Conservative named-symbol attribution from an Apple ld, ELF lld or COFF lld map.

This is a diagnostic. Inlined and pooled data have no reliable crate owner;
subtracting a bucket is not a prediction of the bytes a replacement saves.
"""

import argparse
import json
import re
from collections import Counter
from pathlib import Path

MACH_ROW = re.compile(r"^(0x[\da-fA-F]+)\s+(0x[\da-fA-F]+)\s+\[\s*\d+\]\s+(\S+)")
ELF_ROW = re.compile(
    r"^\s*([\da-f]+)\s+[\da-f]+\s+([\da-f]+)\s+\d+\s+.*:\(\.text\.(.+)\)$"
)
ELF_SYMBOL = re.compile(r"^\s*([\da-f]+)\s+[\da-f]+\s+[\da-f]+\s+\d+ {17}(\S.*)$")
COFF_HEADER = re.compile(
    r"^Address\s+Size\s+Align\s+Out\s+In\s+Symbol\s*$", re.MULTILINE
)
COFF_ROW = re.compile(r"^([\da-fA-F]+) +([\da-fA-F]+) +\d+( +)(\S.*)$")
DIRECT_RUST = re.compile(r"^([A-Za-z_][A-Za-z_0-9]*)::")
INHERENT_RUST = re.compile(r"^<([A-Za-z_][A-Za-z_0-9]*)::")
LEGACY_RUST = re.compile(r"^__?ZN(\d+)([A-Za-z_][A-Za-z_0-9]*)")


def crate_name(symbol):
    symbol = symbol.removeprefix("unlikely.").removeprefix("hot.")
    if match := DIRECT_RUST.match(symbol):
        return match[1]
    # lld can print already demangled v0 symbols. Accept an inherent method's
    # outer type, but never guess the owner of a trait impl/generic argument.
    if " as " not in symbol and (match := INHERENT_RUST.match(symbol)):
        return match[1]
    match = LEGACY_RUST.match(symbol)
    if not match:
        return None
    name = match[2][: int(match[1])]
    # Legacy Rust generic/trait instances often begin with an escaped type,
    # not a crate. Do not attribute them to an invented crate named '_'.
    return name if len(name) > 1 else None


def coff_text(source):
    sections = set()
    owners = {}
    in_text = False
    for line in source.splitlines():
        if not (match := COFF_ROW.fullmatch(line)):
            continue
        address, length = int(match[1], 16), int(match[2], 16)
        space, value = len(match[3]), match[4]
        if space == 1:
            in_text = value == ".text"
        elif in_text and space == 9 and length > 0:
            sections.add((address, length))
        elif in_text and space == 17 and length == 0:
            if name := crate_name(value):
                owners.setdefault(address, set()).add(name)

    if not sections:
        raise ValueError("no live COFF .text contributions found")
    counts, unclassified = Counter(), 0
    for address, length in sections:
        names = owners.get(address, ())
        if len(names) == 1:
            counts[next(iter(names))] += length
        else:
            unclassified += length
    return "coff-lld-text-sections", counts, unclassified


def attribute(source):
    if "# Symbols:\n" in source:
        fmt = "apple-ld-live-symbols"
        source = source.split("# Symbols:\n", 1)[1].split(
            "# Dead Stripped Symbols:", 1
        )[0]
        row = MACH_ROW
    elif re.search(r"\bVMA\s+LMA\s+Size\s+Align", source):
        fmt = "elf-lld-text-sections"
        row = ELF_ROW
    elif COFF_HEADER.search(source):
        return coff_text(source)
    else:
        raise ValueError(
            "unrecognized link map (expected Apple ld, ELF lld or COFF lld)"
        )
    owners = {}
    section = None
    for line in source.splitlines():
        match = row.match(line)
        if match:
            address, length = int(match[1], 16), int(match[2], 16)
            section = (address, length) if length else None
            if section:
                names = owners.setdefault(section, set())
                if name := crate_name(match[3]):
                    names.add(name)
        elif section and row is ELF_ROW and (symbol := ELF_SYMBOL.match(line)):
            # A demangled alias can name a v0 contribution without claiming
            # interior symbols or counting the alias as additional bytes.
            if int(symbol[1], 16) == section[0] and (name := crate_name(symbol[2])):
                owners[section].add(name)
        else:
            section = None
    if not owners:
        raise ValueError("no live nonzero entries found")
    counts, unclassified = Counter(), 0
    for (_, length), names in owners.items():
        if len(names) == 1:
            counts[next(iter(names))] += length
        else:
            unclassified += length
    return fmt, counts, unclassified


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("map", type=Path)
    parser.add_argument(
        "--forbid",
        action="append",
        default=[],
        help="fail if this named crate survives",
    )
    args = parser.parse_args()
    flavor, named, unclassified = attribute(
        args.map.read_text(encoding="utf-8", errors="replace")
    )
    present = sorted(set(args.forbid).intersection(named))
    print(
        json.dumps(
            {
                "format": flavor,
                "unclassified_scanned_bytes": unclassified,
                "named_bytes": dict(
                    sorted(named.items(), key=lambda item: (-item[1], item[0]))
                ),
                "forbidden_crates_seen": present,
            },
            indent=2,
        )
    )
    return int(bool(present))


if __name__ == "__main__":
    raise SystemExit(main())
