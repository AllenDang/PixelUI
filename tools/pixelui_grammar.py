"""Render the compact PixelUI consumer grammar; no example source is inlined."""

import argparse
import json
import re
import tomllib
from pathlib import Path

from example_probes import ROOT
from gbnf_public_api import reference_in
from gbnf_rust import RECIPES, rust_rules

PATH = ROOT / "docs/api/pixelui.gbnf"
MAX_BYTES = 96 * 1024
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]

HEADER = """\
# PixelUI @VERSION@. Produce one UTF-8 Rust src/main.rs, without fences or prose.
# Use Rust 1.95, edition 2024. Use the grammar bundled with your exact dependency.
# For this checkout, use pixelui = { path = "/path/to/pixelui", default-features = false, features = [] }.
# From a published package's own grammar, use version = "=@VERSION@" instead of path.
# seed-window: no features. guided-app and notes-app: ["text-widgets"].
# chooser-app: ["desktop-services"]. Add "accessibility" for the native bridge.
# "pixel-font-zh-hans" is optional, UI labels only; editors keep system shaping.
# Generate a lockfile once, then cargo check --locked; cargo run --locked --release.
#
# Use a starter for matching tasks; otherwise use compose-app and the indexed
# public API below. These rules produce ordinary Rust, not a runtime DSL.
#
# Insert NodeSpec into Scene, bind the returned NodeId with Widgets::bind_managed,
# then measure leaves. Window/layout sizes are logical, RectPx is physical and
# half-open. NodeId belongs to its scene; ControlId belongs to its registry.
# Refresh List/Table/Outline/VirtualGrid by key; a visible index is not identity.
# Use WidgetMessage for user changes; perform/edit_text return synchronously.
# Use label_field to associate a visible label with its text field. Live IME owns
# its keys even with an empty mark; never synthesize IME or submit a mark as app input.
# Never echo password text. For native services use run_desktop_windows, match
# DialogId and FileChoice, keep PathBuf for I/O, and treat cancellation as normal.
# File selection/drop does not read or write. An available API is not an OS guarantee.
# Target macOS >= 13 (arm64/Intel), Windows 10 22H2 or 11 (x86_64), or Linux
# X11/Wayland (x86_64, glibc >= 2.35). Check DesktopAccess::capabilities for
# session-dependent services and handle errors even when a capability is present.
# Run one loop on the main thread; use DesktopAccess::open_window for child windows.
# Do not use diagnostic backends or test-only switches in ordinary applications.
""".replace("@VERSION@", VERSION)

SEED = '''fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui::run_blank_window(pixelui::WindowOptions {
        title: @TITLE@.into(),
        width: @WIDTH@,
        height: @HEIGHT@,
    })
}
'''

RETAINED = '''use std::error::Error;
use pixelui::{WindowOptions, desktop::{SceneWindow, WidgetWindow},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{Theme, Widget, WidgetError, Widgets}};

fn setup(options: &WindowOptions) -> Result<(Scene, Widgets, Theme), Box<dyn Error>> {
    let theme = Theme::default();
    let scene = Scene::new(RectPx { left: 0, top: 0, right: options.width as i32, bottom: options.height as i32 })?;
    Ok((scene, Widgets::new(theme)?, theme))
}

fn mount(scene: &mut Scene, widgets: &mut Widgets, widget: Widget) -> Result<NodeId, WidgetError> {
    let interactive = !matches!(&widget, Widget::Label { .. });
    let node = scene.insert(NodeSpec {
        parent: None, visible: true, hit_testable: interactive, focusable: interactive,
        bounds: RectPx { left: 0, top: 0, right: 0, bottom: 0 },
        fill: Rgba { red: 0, green: 0, blue: 0, alpha: 0 },
    })?;
    widgets.bind_managed(scene, node, widget)?;
    Ok(node)
}

fn label(text: &str) -> Widget { Widget::Label { text: text.into() } }

fn leaf(node: NodeId, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf { node, preferred: LogicalSize { width: 224, height } }
}

fn window(options: WindowOptions, scene: Scene, widgets: Widgets, theme: Theme, layout: &LayoutNode<'_>) -> Result<WidgetWindow, Box<dyn Error>> {
    let layout = MeasuredLayout::measure(layout)?;
    Ok(WidgetWindow { view: SceneWindow { options, scene, layout: Some(layout), background: theme.workspace }, widgets })
}

'''

OPTIONS = '''    let options = WindowOptions { title: @TITLE@.into(), width: @WIDTH@, height: @HEIGHT@ };
    let (mut scene, mut widgets, theme) = setup(&options)?;
'''

GUIDED = '''use pixelui::{controls::{ControlChange, ControlId}, desktop::run_interactive_windows, widgets::WidgetMessage};

fn main() -> Result<(), Box<dyn Error>> {
@OPTIONS@    let status = mount(&mut scene, &mut widgets, label("Ready"))?;
    let mut children = vec![leaf(status, 28)];
    let mut add = |mut widget: Widget, name: Option<&str>, height| -> Result<(), WidgetError> {
        if let Widget::Control { id, .. } = &mut widget { *id = ControlId(children.len() as u32); }
        let node = mount(&mut scene, &mut widgets, widget)?;
        if let Some(name) = name {
            let caption = mount(&mut scene, &mut widgets, label(name))?;
            widgets.label_field(&mut scene, node, Some(caption))?;
            children.push(leaf(caption, 24));
        }
        children.push(leaf(node, height));
        Ok(())
    };
@PARTS@    let layout = @LAYOUT@;
    let window = window(options, scene, widgets, theme, &layout)?;
    run_interactive_windows(vec![window], move |event, scene, widgets| {
        let text = match event {
            WidgetMessage::Control(event) => match event.change {
                ControlChange::Activated => "Activated".into(),
                ControlChange::Checked(value) => format!("Checked: {value}"),
                ControlChange::Value(value) => format!("Value: {value}"),
                _ => return Ok(()),
            },
            WidgetMessage::TextChanged { .. } => "Text edited".into(),
            WidgetMessage::SearchSubmitted { .. } => "Search submitted".into(),
            _ => return Ok(()),
        };
        widgets.set_label(scene, status, text)
    })?;
    Ok(())
}
'''

NOTES = '''use pixelui::{controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    desktop::run_interactive_windows, input::Shortcut, layout::StripAxis, text::{Edit, TextOptions},
    widgets::{List, ListRow, RowKey, TextField, WidgetMessage, MAX_LABEL_BYTES}};

const ADD: ControlId = ControlId(1);

fn main() -> Result<(), Box<dyn Error>> {
@OPTIONS@    let caption = mount(&mut scene, &mut widgets, label(@DRAFT@))?;
    let draft = mount(&mut scene, &mut widgets, Widget::TextField(Box::new(TextField::new(
        TextOptions { max_document_bytes: MAX_LABEL_BYTES, ..TextOptions::default() }, String::new(),
    )?)))?;
    let add = mount(&mut scene, &mut widgets, Widget::Control {
        id: ADD, label: @ADD@.into(), skin: None,
        spec: ControlSpec { kind: ControlKind::Button(ButtonStyle::Primary), enabled: true },
    })?;
    let list = mount(&mut scene, &mut widgets, Widget::List(List::from_rows(24, vec![])?))?;
    widgets.label_field(&mut scene, draft, Some(caption))?;
    widgets.bind_text_submit(&mut scene, draft, Some(ADD))?;
    if let Some(save) = Shortcut::new('s', false) { widgets.bind_shortcut(ADD, save)?; }
    let children = [leaf(caption, 24), leaf(draft, 34), leaf(add, 32), leaf(list, 48)];
    let layout = LayoutNode::Strip { children: &children, axis: StripAxis::Vertical, gap: 6, stretch_child: 3 };
    let window = window(options, scene, widgets, theme, &layout)?;
    let mut notes = Vec::new();
    run_interactive_windows(vec![window], move |event, scene, widgets| {
        if !matches!(event, WidgetMessage::Control(e) if e.control == ADD && e.change == ControlChange::Activated) { return Ok(()); }
        let editor = widgets.text_editor(draft).ok_or(WidgetError::NotTextField { node: draft })?;
        let text = editor.text().trim();
        if editor.is_composing() || text.is_empty() { return Ok(()); }
        notes.push(ListRow::item(RowKey(notes.len() as u64), text));
        if let Err(error) = widgets.replace_list_rows(scene, list, notes.clone()) {
            notes.pop();
            return Err(error);
        }
        widgets.edit_text(scene, draft, Edit::ReplaceAll(""))?;
        match widgets.focus_widget(scene, Some(draft)) {
            Ok(()) | Err(WidgetError::Scene(pixelui::scene::SceneError::NotFocusable { .. })) => Ok(()),
            Err(error) => Err(error),
        }
    })?;
    Ok(())
}
'''

CHOOSER_IMPORT = "use pixelui::desktop::{run_desktop_windows, DesktopEvent, DialogId, FileChoice, FileDialog};\n"
CHOOSER = CHOOSER_IMPORT + '''use pixelui::{controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec}, widgets::WidgetMessage};

fn main() -> Result<(), Box<dyn Error>> {
@OPTIONS@    let status = mount(&mut scene, &mut widgets, label("Ready"))?;
    let choose = mount(&mut scene, &mut widgets, Widget::Control {
        id: ControlId(1), label: @BUTTON@.into(), skin: None,
        spec: ControlSpec { kind: ControlKind::Button(ButtonStyle::Primary), enabled: true },
    })?;
    let children = [leaf(status, 28), leaf(choose, 32)];
    let layout = LayoutNode::Column { children: &children, gap: 6 };
    let window = window(options, scene, widgets, theme, &layout)?;
    let dialog = DialogId(1);
    run_desktop_windows(vec![window], move |event, scene, widgets, access| {
        let status_text = match event {
            DesktopEvent::Widget(WidgetMessage::Control(e)) if e.control == ControlId(1) && e.change == ControlChange::Activated => {
                let request = @REQUEST@;
                if access.request_file(dialog, request).is_ok() { "Choosing path…" } else { "Chooser unavailable" }
            }
            DesktopEvent::DialogComplete { id, choice } if id == dialog => match choice {
                FileChoice::NoSelection => "No path selected",
                _ => "Path selected", // Selection is not I/O.
            },
            _ => return Ok(()),
        };
        widgets.set_label(scene, status, status_text.into())?;
        Ok(())
    })?;
    Ok(())
}
'''


def literal(text):
    return json.dumps(text, ensure_ascii=False)


def sections(text, slots=None):
    """Quote Rust chunks, leaving named grammar holes unquoted."""
    return [
        (slots or {})[item] if item.startswith("@") and item.endswith("@") else literal(item)
        for item in re.split(r"(@[A-Z]+@)", text) if item
    ]


def rule(name, *alternatives):
    branches = [" ".join(alternative) for alternative in alternatives]
    return f"{name} ::= (\n" + "\n|".join(branches) + "\n)\n"


def grammar(reference=None):
    window_slots = {"@TITLE@": "window-title", "@WIDTH@": "logical-size", "@HEIGHT@": "logical-size"}
    slots = {**window_slots, "@OPTIONS@": "window-options", "@LABEL@": "widget-label", "@VALUE@": "initial-text", "@MODE@": "text-mode"}
    controls = {
        "button": 'Button(pixelui::controls::ButtonStyle::@STYLE@)',
        "check": 'Check { checked: @BOOL@ }',
        "toggle": 'Toggle { checked: @BOOL@ }',
        "slider": 'Slider(pixelui::controls::SteppedValue { min: 0, max: 100, step: 1, value: @AMOUNT@ })',
        "stepper": 'Stepper(pixelui::controls::SteppedValue { min: 0, max: 100, step: 1, value: @AMOUNT@ })',
    }
    rules = [
        rule("root", *([name] for name in ("seed-window", "guided-app", "notes-app", "chooser-app", "compose-app"))),
        rule("seed-window", sections(SEED, window_slots)),
        rule("retained-setup", sections(RETAINED)),
        rule("window-options", sections(OPTIONS, window_slots)),
        rule("guided-app", ["retained-setup"] + sections(GUIDED, {**slots, "@PARTS@": "guided-parts", "@LAYOUT@": "guided-layout"})),
        rule("notes-app", ["retained-setup"] + sections(NOTES, {**slots, "@DRAFT@": "draft-label", "@ADD@": "add-label"})),
        rule("chooser-app", ["retained-setup"] + sections(CHOOSER, {**slots, "@BUTTON@": "chooser-label", "@REQUEST@": "chooser-kind"})),
        rule("guided-parts", ["guided-part{1,24}"]),
        rule("guided-part", *(["part-" + name] for name in ("label", *controls, "editor", "search", "password"))),
        rule("part-label", sections('    add(label(@LABEL@), None, 28)?;\n', slots)),
        rule("control-start", sections('    add(Widget::Control { id: ControlId(0), label: @LABEL@.into(), skin: None, spec: pixelui::controls::ControlSpec { kind: pixelui::controls::ControlKind::', slots)),
        rule("part-editor", sections('''    {
        let mode = pixelui::text::TextMode::@MODE@;
        let height = if mode == pixelui::text::TextMode::MultiLine { 84 } else { 35 };
        add(Widget::TextField(Box::new(pixelui::widgets::TextField::new(
            pixelui::text::TextOptions { mode, ..Default::default() }, @VALUE@.into(),
        )?)), Some(@LABEL@), height)?;
    }
''', slots)),
    ]
    for name, kind in controls.items():
        ending = ', enabled: @BOOL@' if name == "button" else ', enabled: true'
        kind_slots = {**slots, "@STYLE@": "button-style", "@BOOL@": "enabled-or-checked", "@AMOUNT@": "percent"}
        rules.append(rule("part-" + name, ["control-start"] + sections(kind + ending + ' } }, None, 32)?;\n', kind_slots)))
    for name, constructor, height in (
        ("search", 'search(512, @VALUE@.into())', 35),
        ("password", 'password(128, String::new())', 35),
    ):
        parts = sections('    add(Widget::TextField(Box::new(pixelui::widgets::TextField::' + constructor + f'?)), Some(@LABEL@), {height})?;\n', slots)
        rules.append(rule("part-" + name, parts))
    rules += [
        rule("guided-layout", ["column-layout"], ["row-layout"], ["flow-layout"]),
        rule("column-layout", sections("LayoutNode::Column { children: &children, gap: 6 }")),
        rule("row-layout", sections("LayoutNode::Row { children: &children, gap: 6 }")),
        rule("flow-layout", sections("LayoutNode::Flow { children: &children, column_gap: 6, row_gap: 6 }")),
        rule("enabled-or-checked", [literal("true")], [literal("false")]),
        rule("button-style", *([literal(style)] for style in ("Primary", "Secondary", "Destructive"))),
        rule("text-mode", ["single-line"], ["multi-line"]),
        rule("single-line", [literal("SingleLine")]),
        rule("multi-line", [literal("MultiLine")]),
        rule("chooser-kind", ["open-path"], ["save-path"]),
        rule("open-path", sections('FileDialog::Open { title: @PROMPT@.into() }', {"@PROMPT@": "chooser-title"})),
        rule("save-path", sections('FileDialog::Save { title: @PROMPT@.into(), suggested_name: @NAME@.into() }', {"@PROMPT@": "chooser-title", "@NAME@": "save-name"})),
        rule("save-name", [literal('"'), r'[A-Za-z0-9_\-\u4E00-\u9FFF]{1,60}', literal('.txt"')]),
        *[rule(name, ["short-string"]) for name in (
            "window-title", "widget-label", "draft-label", "add-label", "chooser-label", "chooser-title",
        )],
        rule("short-string", [literal('"'), "text-char{1,80}", literal('"')]),
        rule("initial-text", [literal('"'), "text-char{0,128}", literal('"')]),
        rule("text-char", [r'[^"\\\x00-\x1F\x7F\u061C\u200E\u200F\u2028-\u202E\u2066-\u2069\uFEFF]'], [literal("\\"), r'["\\]']),
        rule("logical-size", ["[2-9]", "[0-9]", "[0-9]"], [literal("1"), "[0-5]", "[0-9]", "[0-9]"]),
        rule("percent", [literal("0")], ["[1-9]", "[0-9]?"], [literal("100")]),
    ]
    reference = reference_in(PATH.read_text(encoding="utf-8") if reference is None else reference)
    rules += rust_rules(rule, literal, reference)
    text = HEADER + "\n".join(rules) + "\n" + reference + "#\n" + RECIPES
    if len(text.encode("utf-8")) > MAX_BYTES:
        raise ValueError(f"grammar exceeds its {MAX_BYTES}-byte context budget; deduplicate without removing API exposure")
    return text


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help=f"regenerate {PATH.relative_to(ROOT)}")
    parser.add_argument("--reference", type=Path, help="replace the generated API section with a merged inventory")
    args = parser.parse_args()
    text = grammar(args.reference.read_text(encoding="utf-8") if args.reference else None)
    if args.write:
        PATH.write_text(text, encoding="utf-8")
    else:
        print(text, end="")


if __name__ == "__main__":
    main()
