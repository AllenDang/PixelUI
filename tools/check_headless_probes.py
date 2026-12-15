"""Compile private Rust panel probes and run only the window-free probes."""

import os
import subprocess

import gallery_source
from example_probes import PROBE_MANIFEST, ROOT

TARGET_DIR = os.environ.get("CARGO_TARGET_DIR", ROOT / "target")
SERVICE_PANELS = {"text_editing", "desktop_text_forms", "desktop_services"}


def cargo(command, *arguments):
    subprocess.run(
        ["cargo", command, "--locked", "--manifest-path", PROBE_MANIFEST,
         "--target-dir", TARGET_DIR, *arguments], cwd=ROOT, check=True,
    )


def main():
    subprocess.run(
        ["cargo", "check", "--locked", "--bin", "pixelui", "--example", "minimal",
         "--target-dir", TARGET_DIR], cwd=ROOT, check=True,
    )
    service_args = [arg for name in sorted(SERVICE_PANELS) for arg in ("--bin", name)]
    cargo("check", "--features", "text-widgets,desktop-services", *service_args)
    widget_args = [
        arg for name in gallery_source.panel_examples() if name not in SERVICE_PANELS
        for arg in ("--bin", name)
    ]
    cargo("check", "--features", "widgets", "--bin", "widget_controls", *widget_args)
    cargo("run", "--features", "text-edit", "--bin", "text_editor")
    for name in (
        "retained_scene", "software_raster", "damage_tracking", "input_routing",
        "retained_layout", "nine_slice", "control_model",
    ):
        cargo("run", "--bin", name)


if __name__ == "__main__":
    main()
