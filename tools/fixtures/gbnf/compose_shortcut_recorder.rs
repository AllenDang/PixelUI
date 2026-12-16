use pixelui::{
    controls::{ButtonStyle, ControlId, ControlKind, ControlSpec},
    input::Shortcut,
    layout::MeasuredLayout,
    scene::{NodeSpec, RectPx, Rgba, Scene},
    widgets::{Theme, Widget, WidgetMessage, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    };
    let mut scene = Scene::new(bounds)?;
    let node = scene.insert(NodeSpec {
        bounds,
        parent: None,
        visible: true,
        focusable: true,
        hit_testable: true,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let id = ControlId(1);
    widgets.bind_managed(
        &scene,
        node,
        Widget::Control {
            id,
            label: "Export".into(),
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Button(ButtonStyle::Primary),
            },
            skin: None,
        },
    )?;
    let shortcut = Shortcut::new('E', true).unwrap();
    widgets.bind_shortcut(id, shortcut)?;
    let recorder = widgets.mount_shortcut_recorder(&mut scene, None, "Export shortcut", id)?;
    let _layout = MeasuredLayout::measure(&recorder.layout())?;
    let event = WidgetMessage::ShortcutChanged {
        node: recorder.node,
        id,
        shortcut: Some(shortcut),
    };
    if let WidgetMessage::ShortcutChanged { id, shortcut, .. } = event {
        assert_eq!(widgets.command_shortcut(id), shortcut);
    }
    Ok(())
}

#[test]
fn compose_window_shortcut_recorder() {
    main().unwrap();
}
