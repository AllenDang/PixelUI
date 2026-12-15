use pixelui::WindowOptions;
use pixelui::desktop::{SceneAppError, SceneWindow, run_scene_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::raster::Rgb;
use pixelui::scene::{NodeSpec, RectPx, Rgba, Scene};

fn main() -> Result<(), SceneAppError> {
    let accent = Rgba {
        red: 70,
        green: 210,
        blue: 185,
        alpha: 220,
    };
    let windows = vec![
        window("pixelui S2 A", accent)?,
        window("pixelui S2 B", accent)?,
    ];
    run_scene_windows(windows)
}

fn window(title: &str, accent: Rgba) -> Result<SceneWindow, SceneAppError> {
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 400,
        bottom: 260,
    };
    let mut scene = Scene::new(viewport).map_err(SceneAppError::Scene)?;
    let panel = NodeSpec {
        parent: None,
        bounds: viewport,
        fill: Rgba {
            red: 42,
            green: 67,
            blue: 98,
            alpha: 255,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    };
    let start = scene.insert(panel).map_err(SceneAppError::Scene)?;
    let end = scene
        .insert(NodeSpec {
            fill: accent,
            ..panel
        })
        .map_err(SceneAppError::Scene)?;
    let preferred = LogicalSize {
        width: 150,
        height: 140,
    };
    let children = [
        LayoutNode::Leaf {
            node: start,
            preferred,
        },
        LayoutNode::Leaf {
            node: end,
            preferred,
        },
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Row {
        children: &children,
        gap: 12,
    })
    .map_err(SceneAppError::Layout)?;
    Ok(SceneWindow {
        options: WindowOptions {
            title: String::from(title),
            width: 400,
            height: 260,
        },
        scene,
        layout: Some(layout),
        background: Rgb {
            red: 24,
            green: 30,
            blue: 40,
        },
    })
}

#[test]
fn foreign_layout_leaf_is_rejected_before_opening_either_scene() {
    use pixelui::scene::SceneError;
    let accent = Rgba {
        red: 70,
        green: 210,
        blue: 185,
        alpha: 220,
    };
    let mut first = window("Retained A", accent).unwrap();
    let mut second = window("Retained B", accent).unwrap();
    let foreign = first.layout.take().unwrap();
    let expected = foreign
        .arrange(
            foreign.preferred(),
            pixelui::layout::Scale::new(1.).unwrap(),
        )
        .unwrap()[0]
        .node;
    assert!(first.scene.contains_node(expected));
    assert!(!second.scene.contains_node(expected));
    second.layout = Some(foreign);
    assert!(
        matches!(run_scene_windows(vec![first, second]), Err(SceneAppError::Scene(SceneError::UnknownNode { node })) if node == expected)
    );
}
