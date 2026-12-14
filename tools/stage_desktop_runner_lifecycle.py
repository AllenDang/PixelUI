"""Stage the ordinary runner's lifecycle scenario as an independent Cargo consumer."""

import argparse
import json
import subprocess
from pathlib import Path

from consumer_lock import check_pins as check_consumer_pins

ROOT = Path(__file__).resolve().parents[1]
NAME = "pixelui-desktop-lifecycle-fixture"
PRIVATE_RUNNER = (
    "use pixelui_linux_native_shell_probe::gallery_linux::run_desktop_windows;"
)
PUBLIC_RUNNER = "use pixelui::desktop::run_desktop_windows;"


def check_pins(before, after):
    check_consumer_pins(before, after, NAME)


def resolve(manifest):
    version = subprocess.check_output(["rustc", "-vV"], text=True, cwd=ROOT)
    host = next(
        line.split()[1] for line in version.splitlines() if line.startswith("host: ")
    )
    subprocess.run(
        [
            "cargo",
            "metadata",
            "--offline",
            "--format-version",
            "1",
            "--filter-platform",
            host,
            "--manifest-path",
            manifest,
        ],
        cwd=ROOT,
        stdout=subprocess.DEVNULL,
        check=True,
    )


def stage(output: Path) -> None:
    scenario = ROOT / "tools/linux_native_shell/src/runner_lifecycle.rs"
    source = scenario.read_text(encoding="utf-8")
    if source.count(PRIVATE_RUNNER) != 1:
        raise SystemExit(
            "the shared scenario must select its runner in exactly one import"
        )
    output.mkdir()
    (output / "src").mkdir()
    (output / "src/main.rs").write_text(
        source.replace(PRIVATE_RUNNER, PUBLIC_RUNNER), encoding="utf-8"
    )
    root_manifest = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    release = root_manifest.split("\n[profile.release]\n", 1)[1].split("\n[", 1)[0]
    (output / "Cargo.toml").write_text(
        f'[package]\nname = "{NAME}"\nversion = "0.0.0"\nedition = "2024"\n'
        "\n[workspace]\n\n[dependencies]\n"
        f"pixelui = {{ path = {json.dumps(str(ROOT), ensure_ascii=False)}, default-features = false, "
        'features = ["text-widgets", "desktop-services", "accessibility"] }\n'
        f"\n[profile.release]\n{release}\n",
        encoding="utf-8",
    )
    # A consumer prunes unused optional dependencies from the workspace lock.
    # Seed it with the workspace's pins and verify that only that pruning and
    # the addition of our local package occurred.
    lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
    destination = output / "Cargo.lock"
    destination.write_text(lock, encoding="utf-8")
    resolve((output / "Cargo.toml").resolve())
    check_pins(lock, destination.read_text(encoding="utf-8"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "output", type=Path, help="new directory for the standalone fixture"
    )
    stage(parser.parse_args().output)
