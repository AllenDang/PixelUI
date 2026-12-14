"""Create a private, public-API IME trace fixture using the canonical GBNF."""

import argparse
import json
from pathlib import Path
from shutil import copyfile

from emit_pixelui_app import expand

ROOT = Path(__file__).resolve().parents[2]


def stage(folder, experiment=None, seed_hangul=False):
    project = ROOT if experiment is None else experiment / "project"
    folder.mkdir(parents=True, exist_ok=False)
    (folder / "src").mkdir()
    copyfile(ROOT / "Cargo.lock", folder / "Cargo.lock")
    source = expand(
        (ROOT / "docs/api/pixelui.gbnf").read_text(encoding="utf-8"),
        choose={"root": ["guided-app"], "guided-part": ["part-editor", "part-editor"]},
        fill={
            "window-title": ['"PixelUI IME boundary"'],
            "logical-size": ["430", "260"],
            "widget-label": ['"Field A"', '"Field B"'],
            "initial-text": ['"前|한자|後"', '""'] if seed_hangul else [],
        },
        repeat={"guided-part": [2]},
    )
    old = 'DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => "Text edited".into(),'
    if source.count(old) != 1:
        raise ValueError("cannot find the canonical form's committed-text handler")
    # This fixture contains only synthetic text. Do not use it with
    # real user input. No application flag or instrumentation in pixelui.
    source = source.replace(old, '''DesktopEvent::Widget(WidgetMessage::TextChanged { node, .. }) => {
                if let Some(editor) = widgets.text_editor(node) {
                    eprintln!("committed {node:?} {:?}", editor.text());
                }
                "Text edited".into()
            },''')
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
