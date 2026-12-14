use pixelui::scene::{FocusDirection, NodeSpec, PointPx, RectPx, Rgba, Scene, SceneError};

fn main() -> Result<(), SceneError> {
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 96,
        bottom: 64,
    };
    let mut scene = Scene::new(viewport)?;
    let root = scene.insert(NodeSpec {
        parent: None,
        bounds: viewport,
        fill: Rgba {
            red: 30,
            green: 40,
            blue: 50,
            alpha: 255,
        },
        visible: true,
        hit_testable: false,
        focusable: false,
    })?;
    let child_bounds = RectPx {
        left: 8,
        top: 8,
        right: 32,
        bottom: 32,
    };
    let child = scene.insert(NodeSpec {
        parent: Some(root),
        bounds: child_bounds,
        fill: Rgba {
            red: 80,
            green: 150,
            blue: 240,
            alpha: 255,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    })?;
    let inside = PointPx { x: 16, y: 16 };
    assert_eq!(scene.hit_test(inside), Some(child));
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(child));
    scene.set_focus(Some(child))?;
    assert_eq!(scene.focus(), Some(child));
    scene.set_capture(Some(child))?;
    assert_eq!(scene.pointer_target(PointPx { x: -1, y: -1 }), Some(child));
    scene.set_capture(None)?;
    assert_eq!(scene.paint_commands().len(), 2);
    assert_eq!(scene.take_damage(), Some(viewport));
    scene.set_bounds(child, viewport)?;
    scene.set_visible(child, false)?;
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.hit_test(inside), None);
    scene.remove(child)?;
    scene.set_viewport(child_bounds)?;
    assert_eq!(scene.paint_commands().len(), 1);
    Ok(())
}
