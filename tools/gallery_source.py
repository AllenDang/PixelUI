"""Render the staged Gallery consumer as one ordinary standalone Rust source file."""

import argparse
import re
from pathlib import Path
from textwrap import indent

from example_probes import PROBE_APPS, ROOT

PANEL_PATH = re.compile(
    r'^#\[path = "((?:\.\./\.\./\.\./examples/)?panels/[a-z0-9_]+\.rs)"\]\npub mod (\w+);$',
    re.MULTILINE,
)
MODULE_PATH = re.compile(
    r'^#\[path = "((?:\.\./\.\./\.\./examples/)?(?:panels|gallery)/[a-z0-9_]+\.rs)"\]\npub mod (\w+);$',
    re.MULTILINE,
)


def panel_examples():
    hub = (ROOT / "examples/gallery.rs").read_text(encoding="utf-8")
    return [
        Path(path).stem
        for path, name in PANEL_PATH.findall(hub)
        if name not in {"panel_support", "layout_lab"}
    ]


def module(path, name):
    body = flatten(path.read_text(encoding="utf-8"), path.parent)
    return f"pub mod {name} {{\n{indent(body.rstrip(), '    ')}\n}}"


def flatten(entry, directory):
    def expand_module(match):
        filename, name = match.groups()
        return module(directory / filename, name)

    return MODULE_PATH.sub(expand_module, entry)


def source(example="gallery"):
    directory = ROOT / "examples" if example == "gallery" else PROBE_APPS
    entry = (directory / f"{example}.rs").read_text(encoding="utf-8")

    # The standalone fixture exercises the same normal Rust modules as the example.
    return flatten(entry, directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args()
    print(source(), end="")


if __name__ == "__main__":
    main()
