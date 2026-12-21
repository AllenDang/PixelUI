"""Validate the one PixelUI GBNF and lock-check every accepted Rust program."""

import argparse
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import pixelui_grammar
from consumer_lock import check_pins
from emit_pixelui_app import expand
from example_probes import ROOT

TARGET_DIR = os.environ.get("CARGO_TARGET_DIR", ROOT / "target")
TEXT_FEATURES = ("text-widgets",)
DESKTOP_FEATURES = ("desktop-services",)
VALID = "Input string is valid according to the grammar."
INVALID = "Input string is invalid according to the grammar."

COMPOSITIONS = {
    "compose_asset_picker": TEXT_FEATURES,
    "compose_catalog": ("widgets",),
    "compose_civil_entry": TEXT_FEATURES,
    "compose_color_hex": TEXT_FEATURES,
    "compose_color_studio": TEXT_FEATURES,
    "compose_command_palette": TEXT_FEATURES,
    "compose_custom": ("widgets",),
    "compose_file_dialogs": DESKTOP_FEATURES,
    "compose_font_picker": TEXT_FEATURES,
    "compose_gradient_picker": ("widgets",),
    "compose_icons": ("widgets",),
    "compose_number_input": TEXT_FEATURES,
    "compose_palette": ("widgets",),
    "compose_pickers": ("widgets",),
    "compose_range_slider": ("widgets",),
    "compose_retained_components": ("widgets",),
    "compose_screen_color": ("screen-color",),
    "compose_select": TEXT_FEATURES,
    "compose_shortcut_recorder": ("widgets",),
    "compose_symbol_picker": TEXT_FEATURES,
    "compose_surface": (),
    "compose_time_zone": ("time-zones",),
    "compose_tree_picker": TEXT_FEATURES,
    "compose_ui_sender": ("widgets",),
}

class Validator:
    def __init__(self, binary):
        self.binary = binary
        self.accepted = {}

    def check(self, path, *, accepted, name, features=(), compile=True):
        result = subprocess.run(
            [self.binary, pixelui_grammar.PATH, path],
            check=False, capture_output=True, text=True, encoding="utf-8",
            errors="replace", timeout=10,
        )
        # The reference CLI returns 0 on mismatches as well as on matches.
        expected = VALID if accepted else INVALID
        if result.returncode != 0 or result.stdout.splitlines()[:1] != [expected]:
            raise SystemExit(
                f"{name} ({path}): expected {expected}\n"
                f"status={result.returncode}\n{result.stdout}{result.stderr}"
            )
        if accepted and compile:
            examples = self.accepted.setdefault(features, {})
            if name in examples:
                raise SystemExit(f"duplicate grammar case: {name}")
            examples[name] = path.read_bytes()

    def compile_accepted(self, target=None):
        lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        host = next(line.split()[1] for line in subprocess.check_output(
            ["rustc", "-vV"], cwd=ROOT, text=True,
        ).splitlines() if line.startswith("host: "))
        target_args = ["--target", target] if target else []
        with TemporaryDirectory(prefix="pixelui-gbnf-consumers-") as temp:
            for index, (features, examples) in enumerate(self.accepted.items()):
                folder = Path(temp) / str(index)
                manifest = folder / "Cargo.toml"
                bins = folder / "src/bin"
                bins.mkdir(parents=True)
                for name, source in examples.items():
                    (bins / f"{name}.rs").write_bytes(source)
                package = f"pixelui-grammar-consumers-{index}"
                manifest.write_text(
                    f'[package]\nname = "{package}"\nversion = "0.0.0"\nedition = "2024"\n'
                    '[workspace]\n\n[dependencies]\npixelui = { path = '
                    + json.dumps(str(ROOT), ensure_ascii=False)
                    + ', default-features = false, features = '
                    + json.dumps(features) + ' }\n[lints.rust]\nwarnings = "deny"\n', encoding="utf-8",
                )
                destination = folder / "Cargo.lock"
                destination.write_text(lock, encoding="utf-8")
                # Add the consumer package and prune the lock before requiring
                # the original dependency pins and a locked compilation.
                subprocess.run([
                    "cargo", "metadata", "--format-version", "1", "--filter-platform", target or host,
                    "--manifest-path", manifest,
                ], cwd=ROOT, stdout=subprocess.DEVNULL, check=True)
                check_pins(lock, destination.read_text(encoding="utf-8"), package)
                subprocess.run([
                    "cargo", "check", "--locked", "--bins", "--manifest-path", manifest,
                    "--target-dir", TARGET_DIR, *target_args,
                ], cwd=ROOT, check=True)
                compositions = examples.keys() & COMPOSITIONS.keys()
                if not target and compositions:
                    subprocess.run([
                        "cargo", "test", "--locked", "--manifest-path", manifest, "--target-dir", TARGET_DIR,
                        *(arg for name in sorted(compositions) for arg in ("--bin", name)),
                    ], cwd=ROOT, check=True)
                if "compose_surface" in compositions:
                    self.check_rust_rejects_unknown_call(bins, manifest, target_args)
        print(f"{sum(map(len, self.accepted.values()))} accepted programs compiled with locked pins", flush=True)

    @staticmethod
    def check_rust_rejects_unknown_call(bins, manifest, target_args):
        source = (bins / "compose_surface.rs").read_text(encoding="utf-8")
        (bins / "rejected_call.rs").write_text(invent_call(source), encoding="utf-8")
        result = subprocess.run([
            "cargo", "check", "--locked", "--bin", "rejected_call", "--manifest-path", manifest,
            "--target-dir", TARGET_DIR, *target_args,
        ], cwd=ROOT, capture_output=True, text=True)
        if result.returncode == 0 or "error[E0599]" not in result.stderr or "invented_confirm" not in result.stderr:
            raise SystemExit(f"expected Rust to reject an invented method:\n{result.stderr}")
        print("composed body passes structural validation but Rust rejects its invented API call", flush=True)


def replace_once(source, old, new):
    # A drifting fixture must not silently exercise a different rejection.
    if source.count(old) != 1 or old == new:
        raise ValueError(f"expected exactly one replacement of {old!r}")
    return source.replace(old, new, 1)


def invent_call(source):
    return replace_once(source, "retry.confirm();", "retry.invented_confirm();")


def seed_cases(rules):
    seed = expand(rules, fill={"window-title": ['"像素 — Starter"'], "logical-size": ["480", "320"]})
    edges = expand(rules, fill={"window-title": ['"' + "界" * 80 + '"'], "logical-size": ["200", "1599"]})
    positives = {"seed": seed, "seed-dimension-and-title-edges": edges}
    negatives = {
        "markdown": "```rust\n" + seed + "```\n",
        "prose": "Here is the Rust application:\n" + seed,
        "test-only-switch": replace_once(seed, "width: 480,", "width: 480, close_after_first_frame: true,"),
        "no-fake-unit": replace_once(seed, "width: 480", "width: 480.logical()"),
        "unknown-runner": replace_once(seed, "pixelui::run_blank_window", "pixelui::run_window"),
        "zero-width": replace_once(seed, "width: 480", "width: 0"),
        "below-minimum-width": replace_once(edges, "width: 200", "width: 199"),
        "above-maximum-height": replace_once(edges, "height: 1599", "height: 1600"),
        "raw-newline-title": replace_once(seed, "像素", "像\n素"),
        "bidi-title": replace_once(seed, "像素", "像素\u202e"),
        "empty-title": replace_once(seed, '"像素 — Starter"', '""'),
        "overlong-title": replace_once(edges, "界" * 80, "界" * 81),
        "truncated-program": seed[:-2],
    }
    return positives, negatives


def widget_cases(rules):
    guided = expand(
        rules,
        choose={
            "root": ["guided-app"], "guided-layout": ["flow-layout"],
            "guided-part": [
                "part-label", "part-search", "part-password", "part-editor", "part-check",
                "part-toggle", "part-slider", "part-stepper", "part-button",
            ],
            "text-mode": ["multi-line"], "button-style": ['"Destructive"'],
        },
        fill={
            "window-title": ['"Archive drawer"'], "logical-size": ["650", "400"],
            "widget-label": [
                '"Workspace"', '"Find"', '"Passphrase"', '"Notes"', '"Favorite"',
                '"Archive"', '"Zoom"', '"Copies"', '"Clear"',
            ],
            "initial-text": ['"橋"', '""'], "percent": ["0", "100"],
        },
        repeat={"guided-part": [9]},
    )
    row = expand(rules, choose={"root": ["guided-app"], "guided-layout": ["row-layout"]})
    column = expand(
        rules, choose={"root": ["guided-app"], "guided-part": ["part-search", "part-editor"]},
        fill={"widget-label": [r'"A \"quoted\" name \\"', '"Draft"'], "initial-text": ['"' + '😀' * 128 + '"', '""']},
        repeat={"guided-part": [2]},
    )
    max_parts = expand(rules, choose={"root": ["guided-app"]}, repeat={"guided-part": [24]})
    positives = {
        "guided-flow": guided, "guided-row": row,
        "guided-column-escaped-and-max-text": column,
        "guided-max-parts": max_parts,
    }
    negatives = {
        "unsupported-widget": replace_once(guided, "TextField::search(512,", "TextField::web_view(512,"),
        "out-of-range-stepper": replace_once(guided, "step: 1, value: 100", "step: 1, value: 101"),
        "out-of-range-slider": replace_once(guided, "step: 1, value: 0", "step: 1, value: -1"),
        "overlong-initial-text": replace_once(column, "😀" * 128, "😀" * 129),
        "too-many-parts": replace_once(max_parts, "    let layout = LayoutNode::Column", '    add(label("Extra"), None, 28)?;\n    let layout = LayoutNode::Column'),
        "fake-ime": replace_once(guided, "TextField::search(512,", "TextField::send_ime(512,"),
        "untyped-mode": replace_once(guided, "let mode = pixelui::text::TextMode::MultiLine;", "let mode = 0;"),
        "foreign-module": 'include!("part.rs");\n' + guided,
        "trailing-fence": guided + "```\n",
    }
    return positives, negatives


def notes_cases(rules):
    notes = expand(
        rules, choose={"root": ["notes-app"]},
        fill={"window-title": ['"빠른 메모"'], "draft-label": ['"新笔记"'], "add-label": ['"添加"']},
    )
    return {"notes": notes}, {
        "unguarded-submit": replace_once(notes, "editor.is_composing() || ", ""),
        "invented-row-api": replace_once(notes, "widgets.replace_list_rows(", "widgets.reset_list("),
    }


def chooser_cases(rules):
    open_path = expand(
        rules, choose={"root": ["chooser-app"], "chooser-kind": ["open-path"]},
        fill={"chooser-title": ['"选择文件"'], "chooser-label": ['"打开"']},
    )
    save_path = expand(
        rules, choose={"root": ["chooser-app"], "chooser-kind": ["save-path"]},
        fill={"save-name": ['"笔记-1.txt"'], "chooser-label": ['"另存为"']},
    )
    return {"choose-open": open_path, "choose-save": save_path}, {
        "out-of-directory-save": replace_once(save_path, '"笔记-1.txt"', '"../笔记-1.txt"'),
        "cancel-is-not-path": replace_once(open_path, "FileChoice::NoSelection", 'FileChoice::Selected("cancel")'),
        "foreign-backend": replace_once(open_path, "run_desktop_windows(vec![window]", "run_appkit_windows(vec![window]"),
    }


def features_for_source(source, composed_features=None):
    # Only fixed prefixes identify starter routes; user text can contain API names.
    if source.startswith(pixelui_grammar.SEED.partition("@TITLE@")[0]):
        return ()
    if source.startswith(pixelui_grammar.RETAINED + pixelui_grammar.CHOOSER_IMPORT):
        return DESKTOP_FEATURES
    if source.startswith(pixelui_grammar.RETAINED):
        return TEXT_FEATURES
    if composed_features is None:
        raise SystemExit("pass --consumer-features for composed Rust consumers (empty string for none)")
    return composed_features


def check_canonical(validator, generated, composed_features):
    rules = pixelui_grammar.PATH.read_text(encoding="utf-8")
    if rules != pixelui_grammar.grammar():
        raise SystemExit("Regenerate docs/api/pixelui.gbnf with tools/pixelui_grammar.py --write")
    accepted_count = rejected_count = 0
    with TemporaryDirectory(prefix="pixelui-gbnf-") as temp:
        for cases, features in [
            (seed_cases, ()), (widget_cases, TEXT_FEATURES),
            (notes_cases, TEXT_FEATURES), (chooser_cases, DESKTOP_FEATURES),
        ]:
            positives, negatives = cases(rules)
            accepted_count += len(positives)
            rejected_count += len(negatives)
            for expected, programs in [(True, positives), (False, negatives)]:
                for name, source in programs.items():
                    path = Path(temp) / f"{name}.rs"
                    path.write_bytes(source.encode("utf-8"))
                    validator.check(path, accepted=expected, name=name, features=features)
        fixtures = ROOT / "tools/fixtures/gbnf"
        for name, features in COMPOSITIONS.items():
            validator.check(fixtures / (name + ".rs"), accepted=True, name=name, features=features)
        accepted_count += len(COMPOSITIONS)
        surface = (fixtures / "compose_surface.rs").read_text(encoding="utf-8")
        for name, source, accepted in (
            ("invented-first-import", replace_once(surface, "DamageJournal,", "InventedJournal,"), False),
            ("unmatched-delimiter", replace_once(surface, "[0; 16]", "[0; 16)"), False),
            ("invalid-string-escape", replace_once(surface, "let extent", r'let _x = "\q"; let extent'), False),
            ("unchecked-call", invent_call(surface), True),
        ):
            path = Path(temp) / f"{name}.rs"
            path.write_text(source, encoding="utf-8")
            validator.check(path, accepted=accepted, name=name, compile=False)
            rejected_count += not accepted
    for index, source in enumerate(generated):
        features = features_for_source(source.read_text(encoding="utf-8"), composed_features)
        validator.check(source, accepted=True, name=f"external-{index}", features=features)
    print(f"pixelui.gbnf: {accepted_count} accepted, {rejected_count} rejected, "
          f"{len(generated)} external consumers", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("validator", type=Path, help="pinned llama.cpp test-gbnf-validator")
    parser.add_argument("--consumer", type=Path, action="append", default=[], help="a fresh Rust source generated from pixelui.gbnf")
    parser.add_argument("--consumer-features", help="comma-separated features for non-starter --consumer sources; '' for none")
    parser.add_argument("--target", help="cross-check only, with no execution of offscreen compositions")
    args = parser.parse_args()
    validator = Validator(args.validator.resolve(strict=True))
    features = None if args.consumer_features is None else tuple(filter(None, args.consumer_features.split(",")))
    check_canonical(validator, args.consumer, features)
    validator.compile_accepted(args.target)


if __name__ == "__main__":
    main()
