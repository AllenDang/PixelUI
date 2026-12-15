"""Stage the private public-API IME trace fixture independently of the usage grammar."""

import argparse
import json
from pathlib import Path
from shutil import copyfile

ROOT = Path(__file__).resolve().parents[2]


def stage(folder, experiment=None, seed_hangul=False):
    project = ROOT if experiment is None else experiment / "project"
    folder.mkdir(parents=True, exist_ok=False)
    (folder / "src").mkdir()
    copyfile(ROOT / "Cargo.lock", folder / "Cargo.lock")
    source = Path(__file__).with_name("fixture.rs").read_text(encoding="utf-8")
    if seed_hangul:
        empty = 'const FIRST_TEXT: &str = "";'
        if source.count(empty) != 1:
            raise ValueError("expected one seed text slot in the IME fixture")
        source = source.replace(empty, 'const FIRST_TEXT: &str = "前|한자|後";')
    (folder / "src/main.rs").write_text(source, encoding="utf-8")
    package = "pixelui-ime-hangul" if seed_hangul else "pixelui-ime-boundary"
    manifest = f'''[package]
name = "{package}"
version = "0.0.0"
edition = "2024"
[workspace]
[dependencies]
pixelui = {{ path = {json.dumps(str(project), ensure_ascii=False)}, default-features = false, features = ["text-widgets", "desktop-services", "accessibility"] }}
[lints.rust]
warnings = "deny"
'''
    if experiment is not None:
        if not (experiment / ".pixelui-ime-experiment").is_file():
            raise ValueError("expected an isolated experiment directory")
        manifest += "\n[patch.crates-io]\nwinit = { path = " + json.dumps(str(experiment / "winit")) + " }\n"
    (folder / "Cargo.toml").write_text(manifest, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path, help="new consumer directory (must not exist)")
    parser.add_argument("--experiment", type=Path, help="use the isolated project and winit copies")
    parser.add_argument("--seed-hangul", action="store_true", help="seed field A with the committed Hanja-conversion fixture")
    args = parser.parse_args()
    stage(args.folder, args.experiment.resolve() if args.experiment else None, args.seed_hangul)
