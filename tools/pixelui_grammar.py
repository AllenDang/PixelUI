"""Render the self-contained public consumer grammar from its canonical templates."""

import argparse
import json
import re
from textwrap import indent

from gallery_source import PANEL_PATH, ROOT

PATH = ROOT / "docs/api/pixelui.gbnf"

HEADER = """\
# PixelUI canonical Rust consumer grammar, API 0.1.0 (local source until release).
# Output exactly one complete UTF-8 src/main.rs using a root alternative; no fences or prose.
# Start a Rust 2024 binary package with Rust 1.95. Example Cargo.toml (replace the path):
# [package]
# name = "my_pixel_app"
# version = "0.1.0"
# edition = "2024"
# [dependencies]
# pixelui = { version = "=0.1.0", path = "/absolute/path/to/pixelui", default-features = false, features = ["text-widgets", "desktop-services", "accessibility"] }
# When the dependency has actually been published, omit `path` to use that pinned version.
# For seed-window alone use features = []; the other branches use the three features above.
# Optional pixel-font-zh-hans adds the OFL Simplified Chinese pixel face for labels only.
# In the new package run cargo generate-lockfile once, then cargo check --locked and cargo run --locked --release.
# Neither this file nor any grammar/model runtime is needed by the Rust application.
#
# ROUTES: seed-window is the smallest non-interactive native window. guided-app composes independent
# rows of controls/labels/text into one everyday application. catalog-app puts related panels together
# in one native window using category tabs and responsive panels. Choose all-panels for the complete Gallery,
# including a Layout tab with all seven containers, or selected-panels for a smaller
# workbench. Each component panel has an editable section heading:
#   panel-indicators: progress/spinner/status, toggles/radios, numeric controls and options.
#   panel-commands: commands/links, toolbar overflow, menus, tooltip, popup and modal outcomes.
#   panel-calendar: civil month/date/time. panel-color: swatches, RGBA draft, commit/cancel.
#   panel-text-editing: native single-line/multiline and explicit editor operations.
#   panel-text-forms: search, suggestions, secure text and submission.
#   panel-navigation: forms/disclosure, lists and selections, tabs, pages and adaptive flow.
#   panel-table: keyed table, sortable/resizable columns.
#   panel-outline: tree, sidebar, inspector and adjustable split.
#   panel-scroll-grid: scroll area, tracks and virtualized tiles.
#   panel-pixel-canvas: image/label, clipped pixel canvas, integer zoom and texel hit.
#   panel-services: OS clipboard, typed dialog completion and file drop.
# guided-app's local Part enum is a Rust application helper, never a PixelUI DSL or runtime.
# The literal rules bound the generation subset, not the limits of the full Rust API.
# Pick a viewport large enough for a row/column, or use flow-layout so controls can wrap.
# Text-widget labels name fields for accessibility; add a visible part-label when needed.
#
# OWNERSHIP: run the application once on the main thread. Each window owns its Scene, Widgets,
# LayoutNode leaves, focus, input state and retained data. Insert a NodeSpec, then bind a typed
# Widget to the returned NodeId; use stable application ControlId, RowKey and ColumnKey values.
# Set visible/focusable/hit_testable according to purpose, not just position; a decorative label
# must not trap keyboard focus. Use the matching node only with its original window/Scene.
# WindowOptions and measured layout sizes/spacing are logical; Scene RectPx is physical,
# half-open and clipped by ancestors. Raster colors for windows use Rgb; widget fills use Rgba.
# Use a MeasuredLayout with inserts already validated; child layout/clip follows the parent.
# The in-app pixel canvas uses integer physical zoom and reports source texels, not logical points.
# Handle typed WidgetMessage and ControlChange on the desktop callback; use typed actions and
# setter methods for updates/invalidation. Never fabricate NodeId or forge normalized OS events.
# Opening a second window uses DesktopAccess::open_window and its own callback, not a second loop.
#
# TEXT: TextField wraps the ordinary retained editor. OS IME owns preedit, candidate UI and commits;
# never synthesize an IME event or consume composition keys a second time. TextChanged is committed
# editing, SearchSubmitted is an action. Use Edit for explicit app edits. Pending composition can
# reject an app replacement. Ranges into Rust text are UTF-8 byte boundaries; editor motion is
# grapheme-aware. Treat password text as sensitive: do not mirror it into labels or logs.
#
# DESKTOP: This is the normal winit / CPU retained path, not an experimental backend. Target
# macOS >= 13 (arm64/x86_64), x86_64 Windows 10 22H2 or 11, x86_64 Linux glibc >= 2.35.
# On Linux use native X11 or native Wayland with a display/session, installed fonts and applicable
# portal/clipboard support. OS IME, file chooser and external accessibility behavior depend on the
# actual desktop session; API availability is not proof of physical T1–T4 qualification.
# Check DesktopAccess::capabilities at runtime; errors can still occur after the check.
# Clipboard input is bounded Unicode, not arbitrary MIME/files. File requests use FileDialog
# and DialogId; process the matching DialogComplete, including FileChoice::NoSelection.
# FileEvent::Dropped delivers PathBuf, not file contents; keep paths as paths, without lossy
# UTF-8 conversion for filesystem work. Only an explicit app action should write a file or open a URL.
# Propagate build/runner errors with Result, handle unsupported/cancelled operations without
# panicking, and surface ordinary status in the app. No privileged/test/debug options.
"""

GUIDED = '''use std::error::Error;

use panel_support::PanelNode;
use pixelui::controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec, SteppedValue};
use pixelui::desktop::{DesktopEvent, WidgetWindow, run_desktop_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba};
use pixelui::text::{TextMode, TextOptions};
use pixelui::widgets::{TextField, Theme, Widget, WidgetMessage};

pub enum Part {
    Label(&'static str),
    Button(&'static str, ButtonStyle, bool),
    Check(&'static str, bool),
    Toggle(&'static str, bool),
    Slider(&'static str, i32),
    Stepper(&'static str, i32),
    Editor(&'static str, &'static str, TextMode),
    Search(&'static str, &'static str),
    Password(&'static str),
}

fn control(index: usize, label: &str, kind: ControlKind, enabled: bool) -> Widget {
    Widget::Control {
        id: ControlId(index as u32 + 1),
        label: label.into(),
        skin: None,
        spec: ControlSpec { kind, enabled },
    }
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf { node, preferred: LogicalSize { width, height } }
}

fn main() -> Result<(), Box<dyn Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = panel_support::setup(theme)?;
    let bounds = RectPx { left: 0, top: 0, right: 0, bottom: 0 };
    let clear = Rgba { red: 0, green: 0, blue: 0, alpha: 0 };
    let status = scene.panel_node(None, bounds, [true, false, false], clear)?;
    widgets.bind(&scene, status, Widget::Label { text: "Ready".into() })?;
    let mut children = vec![leaf(status, 224, 28)];
    let parts = [
@PARTS@    ];
    for (index, part) in parts.into_iter().enumerate() {
        let number = |value| SteppedValue { min: 0, max: 100, step: 1, value };
        let (widget, accessible_name, height) = match part {
            Part::Label(value) => (Widget::Label { text: value.into() }, None, 28),
            Part::Button(label, style, enabled) => (control(index, label, ControlKind::Button(style), enabled), None, 32),
            Part::Check(label, checked) => (control(index, label, ControlKind::Check { checked }, true), None, 32),
            Part::Toggle(label, checked) => (control(index, label, ControlKind::Toggle { checked }, true), None, 32),
            Part::Slider(label, value) => (control(index, label, ControlKind::Slider(number(value)), true), None, 32),
            Part::Stepper(label, value) => (control(index, label, ControlKind::Stepper(number(value)), true), None, 32),
            Part::Editor(name, value, mode) => {
                let field = TextField::new(TextOptions { mode, ..TextOptions::default() }, value.into())?;
                let height = if mode == TextMode::MultiLine { 84 } else { 35 };
                (Widget::TextField(Box::new(field)), Some(name), height)
            }
            Part::Search(name, value) => (Widget::TextField(Box::new(TextField::search(512, value.into())?)), Some(name), 35),
            Part::Password(name) => (Widget::TextField(Box::new(TextField::password(128, String::new())?)), Some(name), 35),
        };
        let interactive = !matches!(&widget, Widget::Label { .. });
        let node = scene.panel_node(None, bounds, [true, interactive, interactive], clear)?;
        widgets.bind(&scene, node, widget)?;
        if let Some(name) = accessible_name {
            widgets.set_accessible_name(&mut scene, node, name.into())?;
        }
        children.push(leaf(node, 224, height));
    }
    let layout = MeasuredLayout::measure(&@LAYOUT@)?;
    let window = WidgetWindow {
        view: panel_support::view(@TITLE@, [@WIDTH@, @HEIGHT@], scene, layout, theme.workspace),
        widgets,
    };
    let mut activations = 0_u64;
    run_desktop_windows(vec![window], move |event, scene, widgets, _desktop| {
        let text = match event {
            DesktopEvent::Widget(WidgetMessage::Control(event)) => match event.change {
                ControlChange::Activated => {
                    activations = activations.saturating_add(1);
                    format!("Actions: {activations}")
                }
                ControlChange::Checked(value) => format!("Checked: {value}"),
                ControlChange::Value(value) => format!("Value: {value}"),
                _ => return Ok(()),
            },
            DesktopEvent::Widget(WidgetMessage::TextChanged { .. }) => "Text edited".into(),
            DesktopEvent::Widget(WidgetMessage::SearchSubmitted { .. }) => "Search submitted".into(),
            _ => return Ok(()),
        };
        widgets.set_label(scene, status, text)?;
        Ok(())
    })?;
    Ok(())
}
'''

SEED = '''fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui::run_blank_window(pixelui::WindowOptions {
        title: @TITLE@.into(),
        width: @WIDTH@,
        height: @HEIGHT@,
    })
}
'''

MAIN = '''fn main() -> Result<(), Box<dyn Error>> {
    let entries = vec![
@ENTRIES@    ];
    let (hub, handler) = build(entries)?;
    run_desktop_windows(vec![hub], handler)?;
    Ok(())
}

'''


def literal(text):
    return json.dumps(text, ensure_ascii=False)


def sections(text, slots=None):
    """Literal Rust fragments separated by typed grammar holes."""
    parts = []
    for item in re.split(r"(@[A-Z]+@)", text):
        if item.startswith("@") and item.endswith("@"):
            parts.append((slots or {})[item])
        else:
            parts.extend(literal(line) for line in item.splitlines(keepends=True) if line)
    return parts


def rule(name, *alternatives):
    return f"{name} ::= (\n" + "\n  |\n".join(
        "\n".join(f"    {item}" for item in alternative) for alternative in alternatives
    ) + "\n)\n"


def catalog():
    path = ROOT / "examples/gallery.rs"
    source = path.read_text(encoding="utf-8")
    panel_files = {name: path.parent / file for file, name in PANEL_PATH.findall(source)}
    known = re.findall(
        r'key: "([a-z_]+)",\s+category: Category::(\w+),\s+label: "[^"]+",\s+panel: Panel::(Widget|Desktop)\(\1::mount\)',
        source,
    )
    assert len(known) == 12, "catalog membership changed"
    before = source[source.index("use panel_support::PanelNode;"):source.index("const ENTRIES:")]
    after = source[source.index("pub fn main()"):]
    after = after.replace('"PixelUI — Gallery"', "@TITLE@")
    after = after.replace('"CINDER DESK / COMPONENT GALLERY"', "@HEADING@")
    lab_body = panel_files["layout_lab"].read_text(encoding="utf-8")
    lab_module = f"pub mod layout_lab {{\n{indent(lab_body.rstrip(), '    ')}\n}}\n\n"
    tokens = ["panel-support", "layout-lab"] + sections(
        before + "const ENTRIES: &[Entry] = &[\n@ENTRIES@\n" + after,
        {"@ENTRIES@": "catalog-entries", "@TITLE@": "window-title", "@HEADING@": "heading"},
    )
    rules = [rule("catalog-app", tokens), rule("layout-lab", sections(lab_module))]
    kinds = []
    for name, category, kind in known:
        part = "panel-" + name.replace("_", "-")
        kinds.append(part)
        body = panel_files[name].read_text(encoding="utf-8")
        for function in ("main", "build"):
            body, removed = re.subn(rf"^pub fn {function}\(\).*?^\}}\n\n", "", body, flags=re.MULTILINE | re.DOTALL)
            assert removed == 1, f"expected a standalone {function} in {name}"
        body = re.sub(r"^use pixelui::desktop::\{WidgetWindow, run_\w+\};\n", "", body, flags=re.MULTILINE)
        body = body.replace(", WidgetWindow, run_desktop_windows", "")
        if "Theme::" not in body:
            body = re.sub(r"\bTheme,\s*", "", body)
        block = f"    {{\n        mod {name} {{\n{indent(body.rstrip(), '            ')}\n        }}\n"
        block += f'        Entry {{ key: "{name}", category: Category::{category}, label: @LABEL@, panel: Panel::{kind}({name}::mount) }}\n    }},\n'
        rules.append(rule(part, sections(block, {"@LABEL@": "panel-label"})))
    rules += [
        rule("catalog-entries", ["all-panels"], ["selected-panels"]),
        rule("all-panels", kinds + sections("];\nconst ADD_LAYOUT_LAB: bool = true;\n")),
        rule("selected-panels", ["panel-entry{1,11}"] + sections("];\nconst ADD_LAYOUT_LAB: bool = false;\n")),
        rule("panel-entry", *([name] for name in kinds)),
    ]
    return rules


def grammar():
    support = (ROOT / "examples/panels/panel_support.rs").read_text(encoding="utf-8")
    parts = [
        'Part::Label(@LABEL@)',
        'Part::Button(@LABEL@, ButtonStyle::@STYLE@, @BOOL@)',
        'Part::Check(@LABEL@, @BOOL@)',
        'Part::Toggle(@LABEL@, @BOOL@)',
        'Part::Slider(@LABEL@, @AMOUNT@)',
        'Part::Stepper(@LABEL@, @AMOUNT@)',
        'Part::Editor(@LABEL@, @VALUE@, TextMode::@MODE@)',
        'Part::Search(@LABEL@, @VALUE@)',
        'Part::Password(@LABEL@)',
    ]
    part_names = [f"part-{part[6:].split('(', 1)[0].lower()}" for part in parts]
    layouts = {
        "column-layout": "LayoutNode::Column { children: &children, gap: 6 }",
        "row-layout": "LayoutNode::Row { children: &children, gap: 6 }",
        "flow-layout": "LayoutNode::Flow { children: &children, column_gap: 6, row_gap: 6 }",
    }
    slots = {
        "@LABEL@": "widget-label", "@STYLE@": "button-style", "@BOOL@": "enabled-or-checked",
        "@AMOUNT@": "percent", "@VALUE@": "initial-text", "@MODE@": "text-mode",
    }
    root_slots = {"@TITLE@": "window-title", "@WIDTH@": "logical-size", "@HEIGHT@": "logical-size"}
    rules = [
        rule("root", ["seed-window"], ["guided-app"], ["catalog-app"]),
        rule("seed-window", sections(SEED, root_slots)),
        rule("guided-app", ["panel-support"] + sections(GUIDED, {
            **root_slots, "@PARTS@": "guided-parts", "@LAYOUT@": "guided-layout",
        })),
        rule("guided-parts", ["guided-part{1,24}"]),
        rule("guided-part", *([name] for name in part_names)),
        *[rule(name, sections(f"        {part},\n", slots)) for name, part in zip(part_names, parts, strict=True)],
        rule("guided-layout", *([name] for name in layouts)),
        *[rule(name, [literal(value)]) for name, value in layouts.items()],
        rule("enabled-or-checked", [literal("true")], [literal("false")]),
        rule("button-style", *([literal(style)] for style in ("Primary", "Secondary", "Destructive"))),
        rule("text-mode", ["single-line"], ["multi-line"]),
        rule("single-line", [literal("SingleLine")]),
        rule("multi-line", [literal("MultiLine")]),
        rule("panel-support", sections(f"pub mod panel_support {{\n{indent(support.rstrip(), '    ')}\n}}\n\n")),
        *catalog(),
        rule("window-title", ["short-string"]),
        rule("heading", ["short-string"]),
        rule("widget-label", ["short-string"]),
        rule("panel-label", ["short-string"]),
        rule("short-string", [literal('"'), "text-char{1,80}", literal('"')]),
        # A scalar is at most four UTF-8 bytes; keep Search's 512-byte cap
        # even when every input scalar takes four bytes.
        rule("initial-text", [literal('"'), "text-char{0,128}", literal('"')]),
        rule("text-char", [r'[^"\\\x00-\x1F\x7F\u061C\u200E\u200F\u2028-\u202E\u2066-\u2069\uFEFF]'], [literal("\\"), r'["\\]']),
        rule("logical-size", ["[2-9]", "[0-9]", "[0-9]"], [literal("1"), "[0-5]", "[0-9]", "[0-9]"]),
        rule("percent", [literal("0")], ["[1-9]", "[0-9]?"], [literal("100")]),
    ]
    return HEADER + "\n".join(rules)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help=f"regenerate {PATH.relative_to(ROOT)}")
    args = parser.parse_args()
    text = grammar()
    if args.write:
        PATH.write_text(text, encoding="utf-8")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
