#!/usr/bin/env python3
"""Lock-check and test independent public API consumers without starting a window."""

from pathlib import Path
import argparse
import json
import os
import shutil
import subprocess
import tempfile

from consumer_lock import check_pins

ROOT = Path(__file__).resolve().parent.parent
FIXTURES = ROOT / "tools/api-consumers"
PROBES = ROOT / "tools/example-probes/apps"
CASES = (
    ("blank-window-consumer", ROOT / "examples/minimal.rs", []),
    ("scene-window-consumer", PROBES / "native_scene.rs", []),
    ("text-editor-consumer", PROBES / "text_editor.rs", ["text-edit"]),
    ("appkit-text-consumer", FIXTURES / "appkit_client.rs", ["appkit-client"]),
    ("quick-notes-consumer", ROOT / "examples/quick_notes.rs", ["text-widgets"]),
    ("workspace-consumer", FIXTURES / "workspace.rs", ["widgets"]),
    ("catalog-consumer", FIXTURES / "catalog.rs", ["widgets"]),
    ("custom-primitive-consumer", ROOT / "tools/fixtures/gbnf/compose_custom.rs", ["widgets"]),
    ("styled-controls-consumer", PROBES / "widget_controls.rs", ["widgets"]),
    ("two-window-files-consumer", FIXTURES / "files.rs", ["text-widgets", "desktop-services"]),
    ("surface-consumer", FIXTURES / "surface.rs", []),
)


def run(out: Path) -> None:
    out.mkdir(parents=True, exist_ok=True)
    lock = (ROOT / "Cargo.lock").read_text()
    env = os.environ | {"CARGO_NET_OFFLINE": "true"}
    env.setdefault("CARGO_TARGET_DIR", str(out / "build"))
    with tempfile.TemporaryDirectory(prefix="public-consumers-", dir=out) as tmp:
        for name, source, features in CASES:
            stage = Path(tmp) / name
            (stage / "src").mkdir(parents=True)
            (stage / "Cargo.toml").write_text(
                f'[package]\nname = "{name}"\nversion = "0.0.0"\nedition = "2024"\n\n'
                '[workspace]\n\n[dependencies]\n'
                f'pixelui = {{ path = {json.dumps(ROOT.as_posix())}, default-features = false, features = {json.dumps(features)} }}\n'
            )
            (stage / "Cargo.lock").write_text(lock)
            shutil.copyfile(source, stage / "src/main.rs")
            if source.parent == FIXTURES:
                shutil.copyfile(FIXTURES / "ui.rs", stage / "src/ui.rs")
            print(f"\n{name}: {', '.join(features) or 'no features'}", flush=True)

            def cargo(*args: str) -> None:
                subprocess.run(["cargo", *args], cwd=stage, env=env, check=True)

            # Prune unused entries and add the consumer package, then require
            # the resolved dependency pins to be a subset of the repo lock.
            cargo("check", "--offline")
            check_pins(lock, (stage / "Cargo.lock").read_text(), name)
            print("Registry and path pins match the root lock", flush=True)
            cargo("check", "--locked")
            cargo("test", "--locked")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/api-design")
    run(parser.parse_args().out.resolve())
