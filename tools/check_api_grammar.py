"""Check model-output grammars against real Rust consumer snippets."""

import argparse
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import gallery_source
import pixelui_grammar
from consumer_lock import check_pins
from emit_pixelui_app import expand
from example_probes import PROBE_APPS, PROBE_MANIFEST, ROOT

GRAMMARS = ROOT / "docs/api"
TARGET_DIR = os.environ.get("CARGO_TARGET_DIR", ROOT / "target")
VALID = "Input string is valid according to the grammar."
INVALID = "Input string is invalid according to the grammar."

WIDGET_GRAMMARS = {
    "s3-widgets", "s3-composite", "desktop-indicators", "desktop-color",
    "desktop-calendar", "desktop-commands", "desktop-navigation", "desktop-outline",
    "desktop-scroll-grid", "desktop-table",
}
GRAMMAR_FEATURES = {
    **{name: ("widgets",) for name in WIDGET_GRAMMARS},
    "s4-text": ("text-edit",),
    "s4-text-widgets": ("text-widgets", "desktop-services"),
    "desktop-text-forms": ("text-widgets", "desktop-services"),
    "s5-desktop": ("desktop-services",),
    "gallery": ("text-widgets", "desktop-services", "accessibility"),
}


class Validator:
    def __init__(self, binary):
        self.binary = binary
        self.accepted = {}

    def compile_accepted(self):
        lock = (ROOT / "Cargo.lock").read_text(encoding="utf-8")
        host = next(line.split()[1] for line in subprocess.check_output(
            ["rustc", "-vV"], cwd=ROOT, text=True,
        ).splitlines() if line.startswith("host: "))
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
                    '[workspace]\n[dependencies]\npixelui = { path = '
                    + json.dumps(str(ROOT), ensure_ascii=False)
                    + ', default-features = false, features = '
                    + json.dumps(features) + ' }\n[lints.rust]\nwarnings = "deny"\n', encoding="utf-8",
                )
                destination = folder / "Cargo.lock"
                destination.write_text(lock, encoding="utf-8")
                subprocess.run([
                    "cargo", "metadata", "--format-version", "1", "--filter-platform", host,
                    "--manifest-path", manifest,
                ], cwd=ROOT, stdout=subprocess.DEVNULL, check=True)
                check_pins(lock, destination.read_text(encoding="utf-8"), package)
                subprocess.run([
                    "cargo", "check", "--locked", "--bins", "--manifest-path", manifest,
                    "--target-dir", TARGET_DIR,
                ], cwd=ROOT, check=True)
        print(f"{sum(map(len, self.accepted.values()))} accepted sources compile-checked with locked pins")


def check(validator, grammar, path, accepted, *, features=None):
    result = subprocess.run(
        [validator.binary, grammar, path],
        check=False,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=10,
    )
    # The upstream test CLI returns 0 for mismatches, so check the verdict too.
    expected = VALID if accepted else INVALID
    if result.returncode != 0 or result.stdout.splitlines()[:1] != [expected]:
        raise SystemExit(
            f"{path.name}: expected {expected}\n"
            f"status={result.returncode}\n{result.stdout}{result.stderr}"
        )
    if accepted:
        if features is None:
            features = GRAMMAR_FEATURES.get(grammar.stem, ())
        name = f"{grammar.stem}_{path.stem}".replace("-", "_")
        examples = validator.accepted.setdefault(features, {})
        if name in examples:
            raise SystemExit(f"duplicate grammar fixture: {name}")
        examples[name] = path.read_bytes()


def check_probes(validator, grammar, probes, *, features=None):
    with TemporaryDirectory(prefix="pixelui-gbnf-") as temp:
        for name, (accepted, source) in probes.items():
            path = Path(temp) / f"{name}.rs"
            path.write_bytes(source.encode("utf-8"))
            check(validator, grammar, path, accepted, features=features)


def check_s0(validator, examples):
    grammar = GRAMMARS / "s0.gbnf"
    default = ROOT / "examples/minimal.rs"
    explicit = examples / "s0_explicit.rs"
    for path in (default, explicit):
        check(validator, grammar, path, accepted=True)

    text = explicit.read_text(encoding="utf-8")
    assert "width: 640" in text and "height: 400" in text
    probes = {
        "dimension-edges": (
            True,
            text.replace("width: 640", "width: 1").replace(
                "height: 400", "height: 4096"
            ),
        ),
        "debug-option": (
            False,
            text.replace(
                "height: 400,", "height: 400,\n        close_after_first_frame: true,"
            ),
        ),
        "zero-width": (False, text.replace("width: 640", "width: 0")),
        "oversized-width": (False, text.replace("width: 640", "width: 4097")),
        "unknown-field": (False, text.replace("width: 640", "columns: 640")),
        "unknown-operation": (False, text.replace("run_blank_window", "run_window")),
        "raw-newline-title": (False, text.replace("像素", "像\n素")),
        "bidi-control-title": (False, text.replace("像素", "像\u202e素")),
        "missing-program-end": (False, text[:-2]),
        "markdown-wrapper": (False, "```rust\n" + text + "```\n"),
    }
    check_probes(validator, grammar, probes)
    print(f"S0 GBNF: 2 accepted consumers; {len(probes)} grammar probes passed")


def check_scene(validator, examples):
    grammar = GRAMMARS / "s2-scene.gbnf"
    fixture = examples / "s2_scene.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "valid-boundaries": (
            True,
            text.replace("red: 30", "red: 0").replace("blue: 240", "blue: 255"),
        ),
        "backward-focus": (
            True,
            text.replace("FocusDirection::Forward", "FocusDirection::Backward"),
        ),
        "out-of-range-alpha": (False, text.replace("alpha: 255", "alpha: 256")),
        "forged-id": (
            False,
            text.replace("parent: Some(root)", "parent: Some(NodeId(1))"),
        ),
        "unknown-mutation": (
            False,
            text.replace("scene.set_bounds", "scene.move_node"),
        ),
        "unsupported-unit": (False, text.replace("PointPx", "LogicalPoint")),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 scene GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_raster(validator, examples):
    grammar = GRAMMARS / "s2-raster.gbnf"
    fixture = examples / "s2_raster.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "quarter-alpha": (True, text.replace("let alpha = 128", "let alpha = 64")),
        "out-of-range-alpha": (
            False,
            text.replace("let alpha = 128", "let alpha = 256"),
        ),
        "wrong-stride": (False, text.replace("extent, 2)?", "extent, 8)?")),
        "wrong-format": (False, text.replace("write_xrgb", "write_rgba")),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 raster GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_damage(validator, examples):
    grammar = GRAMMARS / "s2-damage.gbnf"
    fixture = examples / "s2_damage.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "larger-change": (True, text.replace("bottom: 3", "bottom: 6")),
        "unconfirmed-submit": (False, text.replace("next.confirm();\n", "")),
        "unsupported-age-call": (
            False,
            text.replace(
                "journal.plan(extent, 2, None)", "journal.plan(extent, -1, None)"
            ),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 damage GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_native(validator, examples):
    grammar = GRAMMARS / "s2-native.gbnf"
    fixture = examples / "s2_native.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "alternate-accent": (True, text.replace("red: 70", "red: 180")),
        "foreign-launcher": (
            False,
            text.replace("run_scene_windows(windows)", "run_blank_window(windows)"),
        ),
        "launcher-not-debug": (
            False,
            text.replace(
                "run_scene_windows(windows)", "run_scene_windows(windows, true)"
            ),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 native GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_input(validator, examples):
    grammar = GRAMMARS / "s2-input.gbnf"
    fixture = examples / "s2_input.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "backward-tab": (
            True,
            text.replace("FocusDirection::Forward", "FocusDirection::Backward"),
        ),
        "synthetic-ime": (
            False,
            text.replace("Input::PointerLeft", "Input::ImeCommit(text)"),
        ),
        "invalid-button": (
            False,
            text.replace("PointerButton::Primary", "PointerButton::Touch"),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 input GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_layout(validator, examples):
    grammar = GRAMMARS / "s2-layout.gbnf"
    fixture = examples / "s2_layout.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "retina-scale": (True, text.replace("Scale::new(1.25)", "Scale::new(2.0)")),
        "negative-scale": (
            False,
            text.replace("Scale::new(1.25)", "Scale::new(-1.25)"),
        ),
        "physical-logical-confusion": (False, text.replace("LogicalRect", "RectPx")),
    }
    check_probes(validator, grammar, probes)
    print(f"S2 layout GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_nine_slice(validator, examples):
    grammar = GRAMMARS / "s3-nine-slice.gbnf"
    fixture = examples / "s3_nine_slice.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "alternate-skin": (True, text.replace("[20, 100, 220]", "[20, 150, 220]")),
        "invalid-insets": (False, text.replace("left: 1,", "left: 20,")),
        "bad-blit": (False, text.replace(".blit_nine_slice(", ".blit_bilinear(")),
    }
    check_probes(validator, grammar, probes)
    print(
        f"S3 nine-slice GBNF: 1 accepted consumer; {len(probes)} grammar probes passed"
    )


def check_controls(validator, examples):
    grammar = GRAMMARS / "s3-controls.gbnf"
    fixture = examples / "s3_controls.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "other-group": (True, text.replace("RadioGroup(1)", "RadioGroup(2)")),
        "off-step-value": (False, text.replace("SetValue(70)", "SetValue(71)")),
        "wrong-command": (
            False,
            text.replace("ControlAction::Activate", "ControlAction::Click"),
        ),
        "nontyped-id": (False, text.replace("ControlId(1)", "1")),
    }
    check_probes(validator, grammar, probes)
    print(f"S3 controls GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_widgets(validator, examples):
    grammar = GRAMMARS / "s3-widgets.gbnf"
    fixture = examples / "s3_widgets.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "wide-window": (True, text.replace("width: 344,", "width: 390,")),
        "system-font-labels": (
            True,
            text.replace(
                "let theme = Theme::default();",
                "let theme = Theme { pixel_text: false, ..Theme::default() };",
            ),
        ),
        "bad-launcher": (
            False,
            text.replace("run_widget_windows(", "run_scene_windows("),
        ),
        "bad-node-binding": (
            False,
            text.replace("widgets.bind(&scene", "widgets.bind(NativeWindow"),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S3 widgets GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_panel(validator, grammar, example):
    text = gallery_source.source(example)
    check_probes(validator, grammar, {example: (True, text)})
    return text


def check_indicators(validator):
    grammar = GRAMMARS / "desktop-indicators.gbnf"
    text = check_panel(validator, grammar, "desktop_indicators")
    probes = {
        "alternate-title": (True, text.replace("PixelUI — Indicators", "PixelUI — Numeric controls")),
        "wrong-update": (False, text.replace("set_progress(", "edit_text(")),
    }
    check_probes(validator, grammar, probes)
    print(f"Desktop indicators GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_color(validator):
    grammar = GRAMMARS / "desktop-color.gbnf"
    text = check_panel(validator, grammar, "desktop_color")
    probes = {
        "alternate-title": (True, text.replace("PixelUI — Color picker", "PixelUI — Palette")),
        "invalid-channel-bound": (False, text.replace("max: 255,", "max: 256,")),
    }
    check_probes(validator, grammar, probes)
    print(f"Desktop color GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_calendar(validator):
    grammar = GRAMMARS / "desktop-calendar.gbnf"
    text = check_panel(validator, grammar, "desktop_calendar")
    probes = {
        "alternate-title": (True, text.replace("PixelUI — Calendar", "PixelUI — Date and time")),
        "year-zero-not-permitted": (False, text.replace("CivilMonth::new(2026, 12)", "CivilMonth::new(0, 12)")),
    }
    check_probes(validator, grammar, probes)
    print(f"Desktop calendar GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_containers(validator):
    for family, title in (
        ("navigation", "PixelUI — Navigation"),
        ("table", "PixelUI — Table"),
        ("outline", "PixelUI — Outline"),
        ("scroll-grid", "PixelUI Scroll and Grid"),
        ("commands", "PixelUI — Commands"),
    ):
        grammar = GRAMMARS / f"desktop-{family}.gbnf"
        text = check_panel(validator, grammar, f"desktop_{family.replace('-', '_')}")
        assert title in text, family
        check_probes(validator, grammar, {
            "alternate-title": (True, text.replace(title, "Pixel UI")),
            "empty-title": (False, text.replace(title, "")),
        })
    print("Desktop container and command GBNFs: 5 accepted consumers; 10 grammar probes passed")


def check_composite(validator):
    grammar = GRAMMARS / "s3-composite.gbnf"
    text = check_panel(validator, grammar, "s3_composite")
    probes = {
        "zoom-32": (
            True,
            text.replace("centered(lantern()?, 16)", "centered(lantern()?, 32)"),
        ),
        "fractional-zoom": (
            False,
            text.replace("centered(lantern()?, 16)", "centered(lantern()?, 1.25)"),
        ),
        "unknown-stretch-track": (
            False,
            text.replace("stretch_child: 1,", "stretch_child: 99,", 1),
        ),
        "raw-overlay": (
            False,
            text.replace("Widget::Overlay(OverlayKind::Menu)", "Widget::Overlay(0)"),
        ),
    }
    check_probes(validator, grammar, probes)
    print(
        f"S3 composite GBNF: 1 accepted consumer; {len(probes)} grammar probes passed"
    )


def check_text(validator, examples):
    grammar = GRAMMARS / "s4-text.gbnf"
    fixture = examples / "s4_text.rs"
    check(validator, grammar, fixture, accepted=True)
    text = fixture.read_text(encoding="utf-8")
    probes = {
        "alternative-kanji": (
            True,
            text.replace('let word = "箸";', 'let word = "端";'),
        ),
        "invalid-selection": (False, text.replace("anchor: 3,", "anchor: 1,")),
        "synthetic-commit": (
            False,
            text.replace("editor.apply(Edit::Insert(word))?;", "editor.commit_ime(session, word, None)?;"),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S4 text GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_text_widgets(validator):
    grammar = GRAMMARS / "s4-text-widgets.gbnf"
    text = check_panel(validator, grammar, "s4_text_widgets")
    probes = {
        "alternative-initial-text": (True, text.replace('"PixelUI 中文"', '"像素界面"')),
        "alternative-title": (True, text.replace('"PixelUI — Text fields"', '"PixelUI — Notes"')),
        "untyped-mode": (False, text.replace("TextMode::SingleLine", "0")),
        "raw-native-event": (False, text.replace("|_, _, _, _| Ok(())", "|_, _, _, _| native_commit()")),
    }
    check_probes(validator, grammar, probes)
    print(f"S4 text widgets GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_text_forms(validator):
    grammar = GRAMMARS / "desktop-text-forms.gbnf"
    text = check_panel(validator, grammar, "desktop_text_forms")
    probes = {
        "alternate-title": (True, text.replace("PixelUI — Text forms", "PixelUI — Search and password")),
        "undesired-native-launch": (False, text.replace("ControlChange::LinkRequested", "open_url()")),
        "not-a-password-field": (False, text.replace("TextField::password(", "TextField::new(")),
    }
    check_probes(validator, grammar, probes)
    print(f"Desktop text forms GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_desktop(validator):
    grammar = GRAMMARS / "s5-desktop.gbnf"
    text = check_panel(validator, grammar, "s5_desktop")
    probes = {
        "unicode-save-name": (True, text.replace('"前橋後.txt"', '"東京😀.txt"')),
        "path-injected": (False, text.replace('"前橋後.txt"', '"../前橋後.txt"')),
        "cancel-is-not-path": (
            False,
            text.replace("FileChoice::NoSelection", 'FileChoice::Selected("cancel")'),
        ),
    }
    check_probes(validator, grammar, probes)
    print(f"S5 desktop GBNF: 1 accepted consumer; {len(probes)} grammar probes passed")


def check_gallery(validator):
    grammar = GRAMMARS / "gallery.gbnf"
    source = gallery_source.source()
    if grammar.read_text(encoding="utf-8") != gallery_source.grammar(source):
        raise SystemExit("Regenerate docs/api/gallery.gbnf with tools/gallery_source.py --grammar")
    check_probes(validator, grammar, {
        "complete-standalone-gallery": (True, source),
        "alternate-title": (True, source.replace("PixelUI — Gallery", "PixelUI — Catalog")),
        "empty-title": (False, source.replace("PixelUI — Gallery", "")),
        "engine-bypass": (False, source.replace("PageDeck::new", "open_fake_panel")),
    })
    print("Gallery GBNF: complete standalone fixture and 3 additional grammar probes passed")


def check_canonical(validator, generated=()):
    path = pixelui_grammar.PATH
    rules = path.read_text(encoding="utf-8")
    if rules != pixelui_grammar.grammar():
        raise SystemExit("Regenerate docs/api/pixelui.gbnf with tools/pixelui_grammar.py --write")
    seed = expand(rules, fill={"window-title": ['"像素 — Starter"'], "logical-size": ["480", "320"]})
    guided = expand(
        rules,
        choose={
            "root": ["guided-app"], "guided-layout": ["flow-layout"],
            "guided-part": ["part-label", "part-search", "part-password", "part-editor", "part-check", "part-toggle", "part-slider", "part-stepper", "part-button"],
            "text-mode": ["multi-line"], "button-style": ['"Destructive"'],
        },
        fill={
            "window-title": ['"Archive drawer"'], "logical-size": ["650", "400"],
            "widget-label": ['"Workspace"', '"Find"', '"Passphrase"', '"Notes"', '"Favorite"', '"Archive"', '"Zoom"', '"Copies"', '"Clear"'],
            "initial-text": ['"橋"', '""'], "percent": ["0", "100"],
        },
        repeat={"guided-part": [9]},
    )
    catalog = expand(rules, choose={"root": ["catalog-app"]})
    selected = expand(
        rules,
        choose={"root": ["catalog-app"], "catalog-entries": ["selected-panels"], "panel-entry": ["panel-table", "panel-services"]},
        fill={"panel-label": ['"Recent documents"', '"Open and copy"'], "window-title": ['"Archive desk"']},
        repeat={"panel-entry": [2]},
    )
    assert "const ADD_LAYOUT_LAB: bool = true;" in catalog
    assert "const ADD_LAYOUT_LAB: bool = false;" in selected
    singleton_row = expand(rules, choose={"root": ["guided-app"], "guided-layout": ["row-layout"]})
    escaped_column = expand(
        rules,
        choose={"root": ["guided-app"], "guided-part": ["part-search"]},
        fill={"widget-label": [r'"A \"quoted\" name \\"'], "initial-text": ['"' + '😀' * 128 + '"']},
    )
    check_probes(validator, path, {
        "seed": (True, seed),
        "markdown": (False, "```rust\n" + seed + "```\n"),
        "test-only-switch": (False, seed.replace("width: 480,", "width: 480, close_after_first_frame: true,")),
        "no-fake-unit": (False, seed.replace("width: 480", "width: 480.logical()")),
        "bidi-title": (False, seed.replace("像素", "像素\u202e")),
    }, features=())
    check_probes(validator, path, {
        "guided": (True, guided),
        "whole-gallery": (True, catalog),
        "row": (True, singleton_row),
        "column-escaped-and-max-text": (True, escaped_column),
        "selected-panels": (True, selected),
        "unsupported-widget": (False, guided.replace("Part::Search", "Part::WebView")),
        "out-of-range-slider": (False, guided.replace('Part::Stepper("Copies", 100)', 'Part::Stepper("Copies", 101)')),
        "overlong-initial-text": (False, escaped_column.replace("😀" * 128, "😀" * 129)),
        "fake-ime": (False, guided.replace('TextField::search(512, value.into())?', 'TextField::send_ime("test")?')),
        "foreign-backend": (False, catalog.replace("run_desktop_windows(vec![window], handler)?", "run_appkit_windows(vec![window], handler)?")),
        "foreign-module": (False, selected.replace("mod table {", 'include!("table.rs"); mod table {')),
        "trailing-fence": (False, selected + "```\n"),
    }, features=GRAMMAR_FEATURES["gallery"])
    for source in generated:
        # The cold generator is independent; seed output must not depend on
        # widget features simply because the full Gallery checks them.
        features = () if "pixelui::run_blank_window(" in source.read_text(encoding="utf-8") else GRAMMAR_FEATURES["gallery"]
        check(validator, path, source, True, features=features)
    print(f"Canonical GBNF: 6 expansions, 10 negative cases and {len(generated)} external consumers")


def run_probe(command, *arguments):
    subprocess.run(
        ["cargo", command, "--locked", "--manifest-path", PROBE_MANIFEST,
         "--target-dir", TARGET_DIR, *arguments], cwd=ROOT, check=True,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "validator", type=Path, help="pinned llama.cpp test-gbnf-validator"
    )
    parser.add_argument("--canonical-only", action="store_true", help="skip internal staged grammars and legacy example checks")
    parser.add_argument("--consumer", type=Path, action="append", default=[], help="a fresh Rust source generated from the canonical file")
    args = parser.parse_args()
    validator = Validator(args.validator.resolve(strict=True))
    check_canonical(validator, args.consumer)
    if args.canonical_only:
        validator.compile_accepted()
        return
    examples = PROBE_APPS
    check_s0(validator, examples)
    check_scene(validator, examples)
    check_raster(validator, examples)
    check_damage(validator, examples)
    check_native(validator, examples)
    check_input(validator, examples)
    check_layout(validator, examples)
    check_nine_slice(validator, examples)
    check_controls(validator, examples)
    check_widgets(validator, examples)
    check_indicators(validator)
    check_color(validator)
    check_calendar(validator)
    check_containers(validator)
    check_composite(validator)
    check_text(validator, examples)
    check_text_widgets(validator)
    check_text_forms(validator)
    check_desktop(validator)
    check_gallery(validator)
    validator.compile_accepted()
    run_probe("check", "--features", "text-widgets,desktop-services",
              "--bin", "s4_text_widgets", "--bin", "desktop_text_forms", "--bin", "s5_desktop")
    run_probe("run", "--features", "text-edit", "--bin", "s4_text")
    subprocess.run(
        ["cargo", "check", "--locked", "--bin", "pixelui", "--example", "minimal"],
        cwd=ROOT, check=True,
    )
    panel_args = [
        value for panel in gallery_source.panel_examples()
        if panel not in {"s4_text_widgets", "desktop_text_forms", "s5_desktop"}
        for value in ("--bin", panel)
    ]
    run_probe("check", "--features", "widgets", "--bin", "s3_widgets", *panel_args)
    for example in (
        "s2_scene",
        "s2_raster",
        "s2_damage",
        "s2_input",
        "s2_layout",
        "s3_nine_slice",
        "s3_controls",
    ):
        run_probe("run", "--bin", example)


if __name__ == "__main__":
    main()
