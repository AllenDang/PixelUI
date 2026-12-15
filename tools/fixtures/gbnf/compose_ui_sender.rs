use pixelui::{
    WindowOptions,
    desktop::{SceneWindow, UiEvent, WidgetWindow, run_interactive_windows_with_messages},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{Theme, Widget, Widgets},
};

fn window(title: &str) -> Result<(WidgetWindow, NodeId), Box<dyn std::error::Error>> {
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 200,
        bottom: 100,
    };
    let mut scene = Scene::new(viewport)?;
    let label = scene.insert(NodeSpec {
        parent: None,
        bounds: viewport,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: false,
        focusable: false,
    })?;
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme)?;
    widgets.bind_managed(
        &scene,
        label,
        Widget::Label {
            text: "Loading".into(),
        },
    )?;
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: label,
        preferred: LogicalSize {
            width: 200,
            height: 100,
        },
    })?;
    Ok((
        WidgetWindow {
            view: SceneWindow {
                options: WindowOptions {
                    title: title.into(),
                    width: 200,
                    height: 100,
                },
                scene,
                layout: Some(layout),
                background: theme.workspace,
            },
            widgets,
        },
        label,
    ))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (first, a) = window("Background A")?;
    let (second, b) = window("Background B")?;
    run_interactive_windows_with_messages(
        vec![first, second],
        move |event, sender, scene, widgets| {
            match event {
                UiEvent::Ready => {
                    let (node, text) = if scene.contains_node(a) {
                        (a, "A ready")
                    } else {
                        (b, "B ready")
                    };
                    let sender = sender.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        let _ = sender.try_send((node, text));
                    });
                }
                UiEvent::Message((node, text)) => {
                    widgets.set_label(scene, node, text.into())?;
                    println!("{text}");
                }
                UiEvent::Widget(_) => {}
            }
            Ok(())
        },
    )?;
    Ok(())
}

#[test]
fn two_worker_targets_have_distinct_scenes() {
    let (first, a) = window("Background A").unwrap();
    let (second, b) = window("Background B").unwrap();
    assert_ne!(a, b);
    assert!(first.view.scene.contains_node(a));
    assert!(!first.view.scene.contains_node(b));
    assert!(second.view.scene.contains_node(b));
}
