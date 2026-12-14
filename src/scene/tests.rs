use super::*;

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn spec(parent: Option<NodeId>, bounds: RectPx) -> NodeSpec {
    NodeSpec {
        parent,
        bounds,
        fill: Rgba {
            red: 20,
            green: 30,
            blue: 40,
            alpha: 255,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    }
}

#[test]
fn paint_and_hit_share_ancestor_clips_and_subtree_order() {
    let mut scene = Scene::new(rect(0, 0, 80, 80)).unwrap();
    let a = scene.insert(spec(None, rect(0, 0, 50, 50))).unwrap();
    let b = scene.insert(spec(None, rect(40, 0, 60, 50))).unwrap();
    let child = scene.insert(spec(Some(a), rect(-10, 30, 70, 70))).unwrap();
    let top = scene
        .insert(NodeSpec {
            hit_testable: false,
            ..spec(None, rect(0, 0, 80, 80))
        })
        .unwrap();
    let paints: Vec<_> = scene
        .paint_commands()
        .map(|paint| (paint.node, paint.bounds))
        .collect();
    assert_eq!(
        paints,
        [
            (a, rect(0, 0, 50, 50)),
            (child, rect(0, 30, 50, 50)),
            (b, rect(40, 0, 60, 50)),
            (top, rect(0, 0, 80, 80))
        ]
    );
    assert_eq!(scene.hit_test(PointPx { x: 39, y: 30 }), Some(child));
    assert_eq!(scene.hit_test(PointPx { x: 40, y: 30 }), Some(b));
    assert_eq!(scene.hit_test(PointPx { x: 39, y: 50 }), None);
    assert_eq!(scene.hit_test(PointPx { x: -1, y: 30 }), None);
}

#[test]
fn capture_and_focus_are_pruned_when_ancestor_is_hidden_or_removed() {
    let mut scene = Scene::new(rect(0, 0, 100, 100)).unwrap();
    let root = scene.insert(spec(None, rect(0, 0, 60, 60))).unwrap();
    let child = scene
        .insert(spec(Some(root), rect(10, 10, 20, 20)))
        .unwrap();
    scene.set_focus(Some(child)).unwrap();
    scene.set_capture(Some(child)).unwrap();
    let outside = PointPx { x: -1, y: -1 };
    assert_eq!(scene.pointer_target(outside), Some(child));
    scene.set_visible(root, false).unwrap();
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.pointer_target(outside), None);
    assert_eq!(
        scene.set_focus(Some(child)),
        Err(SceneError::NotFocusable { node: child })
    );
    assert_eq!(
        scene.set_capture(Some(child)),
        Err(SceneError::NotCapturable { node: child })
    );
    scene.set_visible(root, true).unwrap();
    assert_eq!(scene.focus(), None);
    scene.set_focus(Some(child)).unwrap();
    scene.set_capture(Some(child)).unwrap();
    scene.remove(root).unwrap();
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.pointer_target(outside), None);
    assert_eq!(scene.paint_commands().len(), 0);
    assert_eq!(
        scene.remove(child),
        Err(SceneError::UnknownNode { node: child })
    );
}

#[test]
fn tab_order_wraps_and_skips_hidden_or_unfocusable_nodes() {
    let mut scene = Scene::new(rect(0, 0, 100, 100)).unwrap();
    let a = scene.insert(spec(None, rect(0, 0, 100, 100))).unwrap();
    let _ = scene
        .insert(NodeSpec {
            visible: false,
            ..spec(None, rect(20, 0, 40, 20))
        })
        .unwrap();
    let _ = scene
        .insert(NodeSpec {
            focusable: false,
            ..spec(None, rect(0, 0, 100, 100))
        })
        .unwrap();
    let b = scene
        .insert(NodeSpec {
            hit_testable: false,
            ..spec(Some(a), rect(0, 0, 10, 10))
        })
        .unwrap();
    let c = scene.insert(spec(None, rect(50, 50, 70, 70))).unwrap();
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(a));
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(b));
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(c));
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(a));
    assert_eq!(scene.step_focus(FocusDirection::Backward), Some(c));
    assert_eq!(scene.step_focus(FocusDirection::Backward), Some(b));
}

#[test]
fn damage_covers_old_and_new_visible_bounds_and_is_drained_once() {
    let mut scene = Scene::new(rect(0, 0, 100, 100)).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(0, 0, 100, 100)));
    let parent = scene.insert(spec(None, rect(20, 20, 80, 80))).unwrap();
    let child = scene
        .insert(spec(Some(parent), rect(30, 30, 60, 60)))
        .unwrap();
    assert_eq!(scene.take_damage(), Some(rect(20, 20, 80, 80)));
    scene.set_bounds(child, rect(10, 10, 45, 45)).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(20, 20, 60, 60)));
    assert_eq!(scene.take_damage(), None);
    scene.set_bounds(child, rect(10, 10, 45, 45)).unwrap();
    assert_eq!(scene.take_damage(), None);
    scene.set_visible(child, false).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(20, 20, 45, 45)));
    scene.remove(child).unwrap();
    assert_eq!(scene.take_damage(), None);
    scene.set_viewport(rect(0, 0, 50, 50)).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(0, 0, 100, 100)));
    assert_eq!(
        scene.paint_commands().next().unwrap().bounds,
        rect(20, 20, 50, 50)
    );
    assert_eq!(scene.take_damage(), None);
}

#[test]
fn rejects_foreign_stale_and_inverted_inputs_without_mutating_the_scene() {
    let mut scene = Scene::new(rect(0, 0, 40, 40)).unwrap();
    let mut other = Scene::new(rect(0, 0, 40, 40)).unwrap();
    let bounds = rect(0, 0, 20, 20);
    let node = scene.insert(spec(None, bounds)).unwrap();
    other.take_damage();
    assert_eq!(
        other.insert(spec(Some(node), bounds)),
        Err(SceneError::UnknownNode { node })
    );
    assert_eq!(
        other.set_capture(Some(node)),
        Err(SceneError::UnknownNode { node })
    );
    assert_eq!(other.take_damage(), None);
    assert_eq!(other.paint_commands().len(), 0);
    scene.take_damage();
    let inverted = rect(21, 0, 20, 20);
    assert_eq!(
        scene.set_bounds(node, inverted),
        Err(SceneError::InvertedRect { rect: inverted })
    );
    assert_eq!(scene.take_damage(), None);
    assert_eq!(scene.paint_commands().next().unwrap().bounds, bounds);
    scene.remove(node).unwrap();
    let newer = scene.insert(spec(None, bounds)).unwrap();
    assert_ne!(newer, node);
    assert_eq!(
        scene.set_visible(node, true),
        Err(SceneError::UnknownNode { node })
    );
}

#[test]
fn empty_viewport_normalizes_to_no_paint_or_input_owners() {
    let mut scene = Scene::new(rect(0, 0, 10, 10)).unwrap();
    let id = scene.insert(spec(None, rect(0, 0, 10, 10))).unwrap();
    scene.set_capture(Some(id)).unwrap();
    scene.set_focus(Some(id)).unwrap();
    assert_eq!(scene.paint_commands().len(), 1);
    scene.set_viewport(rect(0, 0, 0, 0)).unwrap();
    assert_eq!(scene.paint_commands().len(), 0);
    assert_eq!(scene.pointer_target(PointPx { x: 0, y: 0 }), None);
    assert_eq!(scene.focus(), None);
    scene.set_viewport(rect(0, 0, 10, 10)).unwrap();
    assert_eq!(scene.paint_commands().len(), 1);
    assert_eq!(scene.focus(), None);
}

#[test]
fn deep_subtree_can_be_prepared_and_destroyed_iteratively() {
    let bounds = rect(0, 0, 10, 10);
    let mut scene = Scene::new(bounds).unwrap();
    let root = scene.insert(spec(None, bounds)).unwrap();
    let mut child = root;
    for _ in 0..512 {
        child = scene.insert(spec(Some(child), bounds)).unwrap();
    }
    assert_eq!(scene.paint_commands().len(), 513);
    assert_eq!(scene.hit_test(PointPx { x: 1, y: 1 }), Some(child));
    scene.remove(root).unwrap();
    assert_eq!(scene.paint_commands().len(), 0);
}

#[test]
fn repainting_only_scene_damage_matches_a_full_opaque_repaint() {
    fn repaint(scene: &mut Scene, pixels: &mut [u8; 80], area: RectPx) {
        let mut fill = |area: RectPx, red: u8| {
            for y in area.top..area.bottom {
                let row = y as usize * 10;
                pixels[row + area.left as usize..row + area.right as usize].fill(red);
            }
        };
        let Some(clip) = area.intersect(rect(0, 0, 10, 8)) else {
            return;
        };
        fill(clip, 0);
        for cmd in scene.paint_commands() {
            if let Some(area) = clip.intersect(cmd.bounds) {
                fill(area, cmd.color.red);
            }
        }
    }

    fn verify_damage(scene: &mut Scene, partial: &mut [u8; 80], screen: RectPx) -> RectPx {
        let dirty = scene.take_damage().unwrap();
        repaint(scene, partial, dirty);
        let mut full = [0; 80];
        repaint(scene, &mut full, screen);
        assert_eq!(*partial, full);
        assert_eq!(scene.take_damage(), None);
        dirty
    }

    let screen = rect(0, 0, 10, 8);
    let mut scene = Scene::new(screen).unwrap();
    let parent = scene.insert(spec(None, rect(1, 1, 8, 7))).unwrap();
    let mut child = spec(Some(parent), rect(2, 2, 7, 5));
    child.fill.red = 160;
    let child = scene.insert(child).unwrap();
    let mut overlay = spec(None, rect(5, 0, 9, 5));
    overlay.fill.red = 100;
    let overlay = scene.insert(overlay).unwrap();
    let mut partial = [0; 80];
    let initial = scene.take_damage().unwrap();
    repaint(&mut scene, &mut partial, initial);

    scene.set_bounds(child, rect(5, 4, 10, 8)).unwrap();
    assert_ne!(verify_damage(&mut scene, &mut partial, screen), screen);
    scene.set_visible(overlay, false).unwrap();
    assert_ne!(verify_damage(&mut scene, &mut partial, screen), screen);
    scene.set_viewport(rect(0, 0, 9, 7)).unwrap();
    verify_damage(&mut scene, &mut partial, screen);
}

#[test]
fn modal_scope_releases_outside_capture_and_restores_live_focus() {
    let mut scene = Scene::new(rect(0, 0, 100, 100)).unwrap();
    let outside = scene.insert(spec(None, rect(0, 0, 30, 30))).unwrap();
    let mut panel = spec(None, rect(40, 40, 90, 90));
    panel.focusable = false;
    let modal = scene.insert(panel).unwrap();
    let inside = scene
        .insert(spec(Some(modal), rect(45, 45, 60, 60)))
        .unwrap();
    scene.set_focus(Some(outside)).unwrap();
    scene.set_capture(Some(outside)).unwrap();
    scene.set_modal(Some(modal)).unwrap();
    assert_eq!(scene.focus(), Some(inside));
    assert_eq!(scene.capture_owner(), None);
    assert_eq!(scene.hit_test(PointPx { x: 2, y: 2 }), None);
    assert_eq!(
        scene.set_focus(Some(outside)),
        Err(SceneError::NotFocusable { node: outside })
    );
    assert_eq!(scene.step_focus(FocusDirection::Forward), Some(inside));
    scene.set_capture(Some(inside)).unwrap();
    scene.set_modal(None).unwrap();
    assert_eq!(scene.focus(), Some(outside));
    assert_eq!(scene.capture_owner(), None);
    scene.set_modal(Some(modal)).unwrap();
    scene.remove(outside).unwrap();
    scene.set_visible(modal, false).unwrap();
    assert_eq!(scene.focus(), None);
    assert_eq!(scene.capture_owner(), None);
}

#[test]
fn focus_display_damage_covers_old_and_new_nodes() {
    let mut scene = Scene::new(rect(0, 0, 100, 100)).unwrap();
    let a = scene.insert(spec(None, rect(1, 1, 10, 10))).unwrap();
    let b = scene.insert(spec(None, rect(20, 20, 30, 30))).unwrap();
    scene.take_damage();
    scene.set_focus(Some(a)).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(1, 1, 10, 10)));
    scene.set_focus(Some(b)).unwrap();
    assert_eq!(scene.take_damage(), Some(rect(1, 1, 30, 30)));
    scene.set_focus(Some(b)).unwrap();
    assert_eq!(scene.take_damage(), None);
}

#[test]
fn resize_arrangement_is_atomic_and_preserves_repositioned_focus() {
    let mut scene = Scene::new(rect(0, 0, 20, 20)).unwrap();
    let child = scene.insert(spec(None, rect(12, 12, 15, 15))).unwrap();
    let mut other = Scene::new(rect(0, 0, 20, 20)).unwrap();
    let foreign = other.insert(spec(None, rect(1, 1, 2, 2))).unwrap();
    scene.set_focus(Some(child)).unwrap();
    assert_eq!(
        scene.apply_arrangement(
            rect(0, 0, 6, 6),
            [(child, rect(0, 0, 5, 5)), (foreign, rect(0, 0, 2, 2))].into_iter()
        ),
        Err(SceneError::UnknownNode { node: foreign }),
    );
    assert_eq!(
        scene.paint_commands().next().unwrap().bounds,
        rect(12, 12, 15, 15)
    );
    scene
        .apply_arrangement(rect(0, 0, 6, 6), [(child, rect(0, 0, 5, 5))].into_iter())
        .unwrap();
    assert_eq!(scene.focus(), Some(child));
    assert_eq!(
        scene.paint_commands().next().unwrap().bounds,
        rect(0, 0, 5, 5)
    );
}
