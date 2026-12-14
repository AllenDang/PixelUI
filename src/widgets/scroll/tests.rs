use super::*;

const SIZE: ScrollSizePx = ScrollSizePx {
    viewport: ExtentPx {
        width: 90,
        height: 70,
    },
    content_width: 500,
    content_height: 10_000,
};

#[test]
fn two_axes_share_content_offsets_and_exclude_wholly_invisible_tracks() {
    let mut port = ScrollPort::default();
    assert!(port.scroll(SIZE, 30, 31));
    assert_eq!(port.offset(SIZE), ScrollOffsetPx { x: 30, y: 31 });
    assert_eq!(
        port.visible_tracks(ScrollAxis::Horizontal, SIZE, NonZeroU32::new(32).unwrap()),
        0..4
    );
    assert_eq!(
        port.visible_tracks(ScrollAxis::Vertical, SIZE, NonZeroU32::new(20).unwrap()),
        1..6
    );
    let viewport = RectPx {
        left: 10,
        top: 20,
        right: 100,
        bottom: 90,
    };
    let content_local = RectPx {
        left: 30,
        top: 31,
        right: 50,
        bottom: 51,
    };
    assert_eq!(
        port.place_child(viewport, SIZE, content_local),
        RectPx {
            left: 10,
            top: 20,
            right: 30,
            bottom: 40
        }
    );
    assert!(port.reveal(ScrollAxis::Vertical, SIZE, 159..185));
    assert_eq!(port.offset(SIZE), ScrollOffsetPx { x: 30, y: 115 });
    assert!(port.scroll(SIZE, i64::MAX, i64::MIN));
    assert_eq!(port.offset(SIZE), ScrollOffsetPx { x: 410, y: 0 });
}

#[cfg(feature = "accessibility")]
#[test]
fn accessible_axis_ranges_and_actions_follow_the_same_clamped_offsets() {
    use accesskit::{Action, Node, Role};

    let size = ScrollSizePx {
        content_height: (1 << 33) + 70,
        ..SIZE
    };
    let mut port = ScrollPort::default();
    assert!(port.scroll(size, i64::MAX, 31));
    let mut both = Node::new(Role::ScrollView);
    port.ax_both(&mut both, size);
    assert_eq!(both.scroll_x_min(), Some(0.));
    assert_eq!(both.scroll_x_max(), Some(410.));
    assert_eq!(both.scroll_x(), Some(410.));
    assert_eq!(both.scroll_y_min(), Some(0.));
    assert_eq!(both.scroll_y_max(), Some((1_u64 << 33) as f64));
    assert_eq!(both.scroll_y(), Some(31.));
    assert!(both.supports_action(Action::ScrollLeft));
    assert!(!both.supports_action(Action::ScrollRight));
    assert!(both.supports_action(Action::ScrollUp));
    assert!(both.supports_action(Action::ScrollDown));

    let mut vertical = Node::new(Role::ListBox);
    port.ax_vertical(
        &mut vertical,
        ScrollSizePx {
            content_height: 30,
            ..size
        },
    );
    assert_eq!(vertical.scroll_x(), None);
    assert_eq!(vertical.scroll_y(), Some(0.));
    assert_eq!(vertical.scroll_y_max(), Some(0.));
    for action in [
        Action::ScrollLeft,
        Action::ScrollRight,
        Action::ScrollUp,
        Action::ScrollDown,
    ] {
        assert!(!vertical.supports_action(action));
    }
}

#[test]
fn huge_offsets_and_minimum_thumbs_hit_exact_endpoints() {
    let mut port = ScrollPort::default();
    let size = ScrollSizePx {
        content_height: u64::MAX,
        ..SIZE
    };
    let axis = ScrollAxis::Vertical;
    assert_eq!(
        port.thumb(axis, size, 100, 16),
        Some(ScrollThumbPx {
            start: 0,
            length: 16
        })
    );
    for start in [1i64, 33, 42, 56, 83, 84] {
        assert!(port.drag_thumb(axis, size, 100, 16, start));
        assert_eq!(port.thumb(axis, size, 100, 16).unwrap().start, start as u32);
    }
    assert_eq!(port.offset(size).y, u64::MAX - 70);
    let visible = port.visible_tracks(axis, size, NonZeroU32::new(5).unwrap());
    assert_eq!(visible.end, u64::MAX / 5);
    assert!(port.drag_thumb(axis, size, 100, 16, i64::MIN));
    assert_eq!(port.offset(size).y, 0);
    assert!(!port.drag_thumb(axis, size, 5, 16, 10));
    assert_eq!(port.thumb(axis, size, 0, 2), None);
    let no_overflow = ScrollSizePx {
        content_height: 70,
        ..size
    };
    assert_eq!(port.thumb(axis, no_overflow, 24, 4), None);
}

#[test]
fn narrow_damage_keeps_partial_tracks_and_the_unclipped_origin() {
    assert_eq!(clipped_tracks(-10, 25..34, 21, 20), 2..4);
    assert_eq!(clipped_tracks(-10, 29..49, 21, 20), 3..4);
    assert_eq!(clipped_tracks(-10, 24..24, 21, 20), 0..0);
    let cap = u64::MAX / u64::from(u32::MAX);
    assert_eq!(
        clipped_tracks(
            i32::MIN,
            (i32::MAX - 1)..i32::MAX,
            u64::MAX - u64::from(u32::MAX),
            u32::MAX
        ),
        (cap - 1)..cap
    );
}
