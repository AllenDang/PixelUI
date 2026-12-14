use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale},
    scene::{NodeSpec, PointPx, RectPx, Rgba},
};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 100,
    bottom: 60,
};
const LEFT: PageId = PageId(10);
const RIGHT: PageId = PageId(20);

fn insert(scene: &mut Scene, parent: Option<NodeId>, bounds: RectPx, focusable: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: focusable,
            focusable,
        })
        .unwrap()
}

#[test]
fn stack_restores_focus_and_never_keeps_capture_in_a_hidden_page() {
    let mut scene = Scene::new(VIEW).unwrap();
    let a = insert(&mut scene, None, VIEW, false);
    let b = insert(&mut scene, None, VIEW, false);
    let first = insert(&mut scene, Some(a), VIEW, true);
    let second = insert(&mut scene, Some(a), VIEW, true);
    let third = insert(&mut scene, Some(b), VIEW, true);
    let mut deck = PageDeck::new(
        &mut scene,
        PageMode::Stack,
        &[
            PageSpec { id: LEFT, root: a },
            PageSpec { id: RIGHT, root: b },
        ],
        LEFT,
    )
    .unwrap();
    assert_eq!(scene.hit_test(PointPx { x: 4, y: 4 }), Some(second));
    scene.set_focus(Some(second)).unwrap();
    scene.set_capture(Some(second)).unwrap();
    assert_eq!(
        deck.apply(&mut scene, PageAction::Push(RIGHT)).unwrap(),
        PageChange::Shown {
            previous: LEFT,
            current: RIGHT
        }
    );
    assert!(deck.can_go_back());
    assert_eq!(scene.focus(), Some(third));
    assert_eq!(scene.capture_owner(), None);
    assert_eq!(scene.hit_test(PointPx { x: 4, y: 4 }), Some(third));
    assert_eq!(
        deck.apply(&mut scene, PageAction::Back).unwrap(),
        PageChange::Shown {
            previous: RIGHT,
            current: LEFT
        }
    );
    assert_eq!(scene.focus(), Some(second));
    assert!(!deck.can_go_back());
    deck.apply(&mut scene, PageAction::Push(RIGHT)).unwrap();
    scene.remove(second).unwrap();
    deck.apply(&mut scene, PageAction::Back).unwrap();
    assert_eq!(scene.focus(), Some(first));
}

#[test]
fn tabs_keep_external_chrome_focus_and_validation_is_transactional() {
    let mut scene = Scene::new(VIEW).unwrap();
    let chrome = insert(&mut scene, None, RectPx { bottom: 10, ..VIEW }, true);
    let a = insert(&mut scene, None, VIEW, false);
    let b = insert(&mut scene, None, VIEW, false);
    let illegal = insert(&mut scene, Some(a), VIEW, false);
    let bad = [
        PageSpec { id: LEFT, root: a },
        PageSpec {
            id: RIGHT,
            root: illegal,
        },
    ];
    assert!(matches!(
        PageDeck::new(&mut scene, PageMode::Tabs, &bad, LEFT),
        Err(WidgetError::InvalidPages)
    ));
    assert!(scene.widget_clip(a).is_some());
    assert!(scene.widget_clip(illegal).is_some());
    let mut deck = PageDeck::new(
        &mut scene,
        PageMode::Tabs,
        &[
            PageSpec { id: LEFT, root: a },
            PageSpec { id: RIGHT, root: b },
        ],
        LEFT,
    )
    .unwrap();
    scene.set_focus(Some(chrome)).unwrap();
    assert!(matches!(
        deck.apply(&mut scene, PageAction::Push(RIGHT)),
        Err(WidgetError::WrongPageMode)
    ));
    assert_eq!(deck.active(), LEFT);
    deck.apply(&mut scene, PageAction::Select(RIGHT)).unwrap();
    assert_eq!(scene.focus(), Some(chrome));
    assert_eq!(scene.widget_clip(a), None);
    assert!(scene.widget_clip(b).is_some());
}

#[test]
fn unsorted_pages_work_and_duplicate_ids_or_roots_never_hide_content() {
    let mut scene = Scene::new(VIEW).unwrap();
    let a = insert(&mut scene, None, VIEW, false);
    let b = insert(&mut scene, None, VIEW, false);
    let left = PageSpec { id: LEFT, root: a };
    let right = PageSpec { id: RIGHT, root: b };
    for second in [
        PageSpec { id: LEFT, ..right },
        PageSpec { root: a, ..right },
    ] {
        assert!(matches!(
            PageDeck::new(&mut scene, PageMode::Tabs, &[left, second], LEFT),
            Err(WidgetError::InvalidPages)
        ));
        assert_eq!(scene.widget_clip(a), Some(VIEW));
        assert_eq!(scene.widget_clip(b), Some(VIEW));
    }
    let mut deck = PageDeck::new(&mut scene, PageMode::Tabs, &[right, left], LEFT).unwrap();
    assert_eq!(scene.widget_clip(a), Some(VIEW));
    assert_eq!(scene.widget_clip(b), None);
    deck.apply(&mut scene, PageAction::Select(RIGHT)).unwrap();
    assert_eq!(scene.widget_clip(a), None);
    assert_eq!(scene.widget_clip(b), Some(VIEW));
}

#[test]
fn layers_share_origins_and_keep_hidden_pages_arranged() {
    let mut scene = Scene::new(VIEW).unwrap();
    let a = insert(&mut scene, None, VIEW, false);
    let b = insert(&mut scene, None, VIEW, false);
    let pages = [a, b].map(|node| LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 50,
            height: 70,
        },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Layer { children: &pages }).unwrap();
    assert_eq!(
        layout.preferred(),
        LogicalSize {
            width: 50,
            height: 70
        }
    );
    let mut deck = PageDeck::new(
        &mut scene,
        PageMode::Tabs,
        &[
            PageSpec { id: LEFT, root: a },
            PageSpec { id: RIGHT, root: b },
        ],
        LEFT,
    )
    .unwrap();
    let viewport = RectPx {
        right: 38,
        bottom: 49,
        ..VIEW
    };
    let places = layout
        .arrange(
            LogicalSize {
                width: 30,
                height: 39,
            },
            Scale::new(1.25).unwrap(),
        )
        .unwrap();
    scene
        .apply_arrangement(viewport, places.iter().map(|p| (p.node, p.bounds)))
        .unwrap();
    assert_eq!(scene.widget_clip(a), Some(viewport));
    assert_eq!(scene.widget_clip(b), None);
    deck.apply(&mut scene, PageAction::Select(RIGHT)).unwrap();
    assert_eq!(scene.widget_clip(a), None);
    assert_eq!(scene.widget_clip(b), Some(viewport));
}
