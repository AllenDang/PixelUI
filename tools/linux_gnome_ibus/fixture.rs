//! Synthetic native IME diagnostic. Do not use it with real user text.
use pixelui::{
    WindowOptions,
    desktop::{DesktopEvent, SceneWindow, WidgetWindow, run_desktop_windows},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    text::TextOptions,
    widgets::{TextField, Theme, Widget, WidgetMessage, Widgets},
};
use std::error::Error;

const FIRST_TEXT: &str = "";
const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

fn build() -> Result<(WidgetWindow, [NodeId; 2], NodeId), Box<dyn Error>> {
    let theme = Theme::default();
    let mut scene = Scene::new(EMPTY)?;
    let mut widgets = Widgets::new(theme)?;
    let mut insert = |widget, interactive| {
        let node = scene.insert(NodeSpec {
            parent: None,
            bounds: EMPTY,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        widgets.bind(&scene, node, widget)?;
        Ok::<_, Box<dyn Error>>(node)
    };
    // Existing trace readers use NodeId(2) and NodeId(3) for the editors.
    let status = insert(
        Widget::Label {
            text: "Ready".into(),
        },
        false,
    )?;
    let mut field = |value: &str| {
        insert(
            Widget::TextField(Box::new(TextField::new(
                TextOptions::default(),
                value.into(),
            )?)),
            true,
        )
    };
    let fields = [field(FIRST_TEXT)?, field("")?];
    for (node, name) in fields.into_iter().zip(["Field A", "Field B"]) {
        widgets.set_accessible_name(&mut scene, node, name.into())?;
    }
    let leaf = |node, height| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width: 224, height },
    };
    let children = [leaf(status, 28), leaf(fields[0], 35), leaf(fields[1], 35)];
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 6,
    })?;
    let window = WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "PixelUI IME boundary".into(),
                width: 430,
                height: 260,
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    };
    Ok((window, fields, status))
}

fn main() -> Result<(), Box<dyn Error>> {
    let (window, _, status) = build()?;
    run_desktop_windows(vec![window], move |event, scene, widgets, _| {
        if let DesktopEvent::Widget(WidgetMessage::TextChanged { node, .. }) = event {
            if let Some(editor) = widgets.text_editor(node) {
                eprintln!("committed {node:?} {:?}", editor.text());
            }
            widgets.set_label(scene, status, "Text edited".into())?;
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn fixture_preserves_field_ids_and_seed_text_without_opening_a_window() {
    let (window, [a, b], _) = build().unwrap();
    window.validate().unwrap();
    assert_eq!(format!("{a:?} {b:?}"), "NodeId(2) NodeId(3)");
    assert_eq!(window.widgets.text_editor(a).unwrap().text(), FIRST_TEXT);
    assert_eq!(window.widgets.text_editor(b).unwrap().text(), "");
}
