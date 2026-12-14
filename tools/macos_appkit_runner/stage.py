"""Prepare a disposable consumer with unchanged Gallery sources and registry pins."""

import shutil
import sys
from pathlib import Path

import tomllib

HERE = Path(__file__).resolve().parent
PROBE = ("pixelui-appkit-runner-probe", "0.0.0")
APPKIT = ("ax", "chooser", "clipboard", "drops", "quartz", "shell", "view")
APPKIT_PATH = Path("tools/example-probes/apps/gallery_appkit")


def stage(core, consumer):
    if (
        core.resolve().parent != consumer.resolve().parent
        or not (core / "Cargo.lock").is_file()
    ):
        raise SystemExit("expected a copied core and a new sibling consumer")
    consumer.mkdir()
    source = consumer / "src"
    source.mkdir()
    shutil.copyfile(HERE / "lib.rs", source / "lib.rs")
    shutil.copyfile(HERE / "text_accessibility.rs", source / "text_accessibility.rs")
    shutil.copyfile(HERE / "text_geometry.rs", source / "text_geometry.rs")
    for module in APPKIT:
        shutil.copyfile(
            core / APPKIT_PATH / f"{module}.rs", source / f"{module}.rs"
        )
    shutil.copytree(
        core / "examples",
        consumer / "examples",
        ignore=shutil.ignore_patterns(".DS_Store"),
    )
    shutil.copyfile(HERE / "window_set.rs", consumer / "examples/window_set.rs")
    shutil.copyfile(
        HERE / "window_lifecycle.rs", consumer / "examples/window_lifecycle.rs"
    )
    tests = consumer / "tests"
    tests.mkdir()
    shutil.copyfile(HERE / "preflight.rs", tests / "preflight.rs")
    shutil.copyfile(core / "Cargo.lock", consumer / "Cargo.lock")
    manifest = (core / "Cargo.toml").read_text()
    # Keep the standard profile verbatim, not the s/z diagnostic profiles.
    section = manifest.split("\n[profile.release]\n", 1)[1].split("\n[", 1)[0]
    (consumer / "Cargo.toml").write_text(
        (HERE / "Cargo.toml.in").read_text() + "\n[profile.release]\n" + section
    )


def pins(path):
    return {
        (pkg["name"], pkg["version"]): (pkg.get("source"), pkg.get("checksum"))
        for pkg in tomllib.loads(path.read_text())["package"]
    }


def check(core, consumer):
    original = pins(core / "Cargo.lock")
    copied = pins(consumer / "Cargo.lock")
    if copied.pop(PROBE, None) != (None, None):
        raise SystemExit("missing disposable local consumer pin")
    for key, origin in copied.items():
        if original.get(key) != origin:
            raise SystemExit(f"registry pin changed: {key}")
    expected = tomllib.loads((core / "Cargo.toml").read_text())["profile"]["release"]
    if tomllib.loads((consumer / "Cargo.toml").read_text())["profile"] != {
        "release": expected
    }:
        raise SystemExit("the consumer must use the core's ordinary release profile")
    examples = core / "examples"
    for path in examples.rglob("*.rs"):
        relative = path.relative_to(examples)
        if path.read_bytes() != (consumer / "examples" / relative).read_bytes():
            raise SystemExit(f"consumer source differs from {relative}")
    for module in APPKIT:
        shell = core / APPKIT_PATH / f"{module}.rs"
        if shell.read_bytes() != (consumer / f"src/{module}.rs").read_bytes():
            raise SystemExit(f"consumer shell differs from {module}.rs")


if __name__ == "__main__":
    mode, core, consumer = sys.argv[1:]
    {"stage": stage, "check": check}[mode](Path(core), Path(consumer))
