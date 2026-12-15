use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize, StripAxis},
    scene::NodeSpec,
    text::TextOptions,
    widgets::{TextField, Theme, Widget},
};

fn fixture() -> (NativeWidgetFrame, [NodeId; 2]) {
    fixture_with_password(false)
}

fn fixture_with_password(password: bool) -> (NativeWidgetFrame, [NodeId; 2]) {
    let plain = || TextField::new(TextOptions::default(), String::new()).unwrap();
    fixture_with_fields([
        plain(),
        if password {
            TextField::password(64, "private".into()).unwrap()
        } else {
            plain()
        },
    ])
}

fn fixture_with_fields(fields: [TextField; 2]) -> (NativeWidgetFrame, [NodeId; 2]) {
    let extent = ExtentPx {
        width: 200,
        height: 100,
    };
    let mut scene = Scene::new(extent.bounds().unwrap()).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    let nodes = fields.map(|field| {
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds: extent.bounds().unwrap(),
                visible: true,
                focusable: true,
                hit_testable: true,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap();
        widgets
            .bind(&scene, node, Widget::TextField(Box::new(field)))
            .unwrap();
        node
    });
    let leaves = nodes.map(|node| LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 200,
            height: 38,
        },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: 3,
        children: &leaves,
    })
    .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "fixture".into(),
                width: 200,
                height: 100,
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    (frame, nodes)
}

fn tab(frame: &mut NativeWidgetFrame) {
    frame
        .input(
            Input::Key {
                key: Key::Tab(FocusDirection::Forward),
                phase: Phase::Pressed,
            },
            false,
        )
        .unwrap();
}

fn submit(frame: &mut NativeWidgetFrame) -> Vec<u32> {
    let mut captured = Vec::new();
    frame
        .submit(None, |_, words, _| {
            captured.extend_from_slice(words);
            Ok(())
        })
        .unwrap();
    captured
}

#[cfg(feature = "accessibility")]
mod accessibility;
#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
mod appkit;
#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(target_os = "linux", feature = "desktop-services")
))]
mod initial_window_set;
mod presentation;
mod text;
#[cfg(target_os = "linux")]
mod wayland;
