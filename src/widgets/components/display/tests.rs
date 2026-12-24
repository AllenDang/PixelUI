use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale},
    raster::{Canvas, Pixel},
    scene::PointPx,
    widgets::TextPainter,
};

const VIEW: RectPx = rect(0, 0, 100, 60);
const RED: Rgba = color(210, 50, 40);
const BLUE: Rgba = color(30, 90, 210);

const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn setup() -> (Scene, Widgets) {
    (
        Scene::new(VIEW).unwrap(),
        Widgets::new(Theme::default()).unwrap(),
    )
}

fn image(colors: &[Rgba]) -> Image {
    Image::new(
        ExtentPx {
            width: colors.len() as u32,
            height: 1,
        },
        colors.iter().copied().map(Pixel::from_straight).collect(),
    )
    .unwrap()
}

fn render(scene: &mut Scene, widgets: &Widgets, damage: RectPx) -> Vec<Pixel> {
    render_with_painter(scene, widgets, damage, &mut TextPainter::new())
}

fn render_with_painter(
    scene: &mut Scene,
    widgets: &Widgets,
    damage: RectPx,
    text: &mut TextPainter,
) -> Vec<Pixel> {
    let extent = ExtentPx {
        width: VIEW.right as u32,
        height: VIEW.bottom as u32,
    };
    let mut pixels = vec![Pixel::TRANSPARENT; (extent.width * extent.height) as usize];
    let mut canvas = Canvas::new(&mut pixels, extent, extent.width as usize).unwrap();
    for item in scene.paint_commands() {
        if let Some(clip) = damage.intersect(item.bounds) {
            canvas.fill(clip, item.color);
            widgets
                .paint(item, clip, 1., &mut canvas, text, (false, None))
                .unwrap();
        }
    }
    pixels
}

fn pixel(frame: &[Pixel], x: i32, y: i32) -> Pixel {
    frame[(y * VIEW.right + x) as usize]
}

#[test]
fn avatar_centers_and_crops_photo_and_can_restore_initials() {
    let (mut scene, mut widgets) = setup();
    let bounds = rect(2, 2, 42, 26);
    let id = avatar(
        &mut widgets,
        &mut scene,
        None,
        bounds,
        Avatar::new("Ada Lovelace"),
    )
    .unwrap();
    assert_eq!(initials(" ada\u{2003}lovelace "), "AL");
    assert_eq!(initials("élodie"), "É");
    assert_eq!(initials("   "), "?");
    let fallback = render(&mut scene, &widgets, VIEW);
    let background = Pixel::from_straight(widgets.theme.surface);
    assert!(
        fallback
            .iter()
            .any(|&p| p != background && p != Pixel::TRANSPARENT)
    );
    scene.take_damage();

    set_avatar_image(&mut widgets, &mut scene, id, Some(image(&[RED, BLUE, RED]))).unwrap();
    assert_eq!(scene.take_damage(), Some(bounds));
    let photo = render(&mut scene, &widgets, VIEW);
    assert_eq!(pixel(&photo, 10, 2), Pixel::TRANSPARENT);
    assert_eq!(pixel(&photo, 9, 14), Pixel::TRANSPARENT);
    assert_eq!(pixel(&photo, 22, 14), Pixel::from_straight(BLUE));
    assert!(!photo.contains(&Pixel::from_straight(RED)));
    assert_eq!(
        widgets
            .custom_widget::<Avatars>(&scene, id)
            .unwrap()
            .accessibility()
            .unwrap()
            .name,
        "Ada Lovelace"
    );

    set_avatar_image(&mut widgets, &mut scene, id, None).unwrap();
    assert_eq!(render(&mut scene, &widgets, VIEW), fallback);
}

#[test]
fn avatar_group_overlaps_in_order_and_counts_hidden_members() {
    let (mut scene, mut widgets) = setup();
    let bounds = rect(0, 0, 61, 24);
    let id = avatar_group(
        &mut widgets,
        &mut scene,
        None,
        bounds,
        [
            Avatar::new("Ada").with_image(image(&[RED])),
            Avatar::new("Grace").with_image(image(&[BLUE])),
            Avatar::new("Alan"),
        ],
        2,
    )
    .unwrap();
    let group = widgets.custom_widget::<Avatars>(&scene, id).unwrap();
    assert_eq!(group.faces.len(), 3);
    assert_eq!(group.accessibility().unwrap().name, "Ada, Grace, +1");
    let frame = render(&mut scene, &widgets, VIEW);
    assert_eq!(pixel(&frame, 10, 12), Pixel::from_straight(RED));
    assert_eq!(pixel(&frame, 20, 12), Pixel::from_straight(BLUE));
    let workspace = widgets.theme.workspace;
    assert_eq!(
        pixel(&frame, 18, 12),
        Pixel::from_straight(color(workspace.red, workspace.green, workspace.blue))
    );
    assert_ne!(pixel(&frame, 47, 12), Pixel::TRANSPARENT);
    assert!(matches!(
        set_avatar_image(&mut widgets, &mut scene, id, None),
        Err(WidgetError::IncompatibleProperty { .. })
    ));

    let damage = rect(19, 9, 39, 16);
    let partial = render(&mut scene, &widgets, damage);
    for y in 0..VIEW.bottom {
        for x in 0..VIEW.right {
            assert_eq!(
                pixel(&partial, x, y),
                if damage.contains(PointPx { x, y }) {
                    pixel(&frame, x, y)
                } else {
                    Pixel::TRANSPARENT
                }
            );
        }
    }
}

#[test]
fn avatar_group_paints_the_entire_two_digit_count_in_a_42_by_24_leaf() {
    let (mut scene, mut widgets) = setup();
    assert!(widgets.theme.pixel_text);
    avatar_group(
        &mut widgets,
        &mut scene,
        None,
        rect(0, 0, 42, 24),
        (0..11).map(|_| Avatar::new("Ada").with_image(image(&[RED]))),
        1,
    )
    .unwrap();
    let mut painter = TextPainter::new();
    let frame = render_with_painter(&mut scene, &widgets, VIEW, &mut painter);
    for (symbol, columns, rows) in [('+', 22..27, 5), ('1', 29..32, 7), ('0', 33..37, 7)] {
        let ink = Pixel::from_straight(widgets.theme.text);
        let ink_rows = (4..20)
            .filter(|&y| columns.clone().any(|x| pixel(&frame, x, y) == ink))
            .count();
        assert_eq!(ink_rows, rows, "missing bitmap {symbol}");
    }
    let background = Pixel::from_straight(widgets.theme.surface);
    // Unlike the old two one-pixel periods, the count has visible ink over
    // several rows on both sides of the overflow circle's center.
    for columns in [22..30, 30..38] {
        let ink_rows = (4..20)
            .filter(|&y| columns.clone().any(|x| pixel(&frame, x, y) != background))
            .count();
        assert!(ink_rows >= 4, "no readable count in {columns:?}");
    }
}

#[test]
fn badge_key_badge_alert_and_skeleton_are_passive_and_distinct() {
    let (mut scene, mut widgets) = setup();
    let bounds = rect(4, 4, 90, 30);
    let under = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            fill: TRANSPARENT,
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    scene.set_focus(Some(under)).unwrap();
    let badge_id = badge(
        &mut widgets,
        &mut scene,
        None,
        rect(4, 4, 36, 19),
        "New",
        Tone::Success,
    )
    .unwrap();
    let key_id = key_badge(&mut widgets, &mut scene, None, rect(37, 4, 69, 19), "Esc").unwrap();
    let alert_id = alert(
        &mut widgets,
        &mut scene,
        None,
        rect(4, 20, 90, 38),
        "Disk full",
        Tone::Error,
    )
    .unwrap();
    let skeleton_id = skeleton(&mut widgets, &mut scene, None, rect(4, 42, 90, 55)).unwrap();
    assert_eq!(scene.focus(), Some(under));
    assert_eq!(scene.modal_root(), None);
    assert_eq!(scene.hit_test(PointPx { x: 10, y: 12 }), Some(under));
    assert_eq!(scene.hit_test(PointPx { x: 50, y: 50 }), None);
    assert!(matches!(
        widgets.widget(&scene, alert_id),
        Some(Widget::Status {
            kind: StatusKind::Error,
            ..
        })
    ));
    assert!(
        widgets
            .custom_widget::<Skeleton>(&scene, skeleton_id)
            .unwrap()
            .accessibility()
            .is_none()
    );
    for id in [badge_id, key_id] {
        assert_eq!(
            widgets.label_format(&scene, id).unwrap().layout.align,
            LabelAlign::Center
        );
    }
    let frame = render(&mut scene, &widgets, VIEW);
    assert_ne!(pixel(&frame, 4, 4), pixel(&frame, 37, 4));
    assert_ne!(pixel(&frame, 4, 4), pixel(&frame, 4, 20));
    assert_eq!(pixel(&frame, 4, 42), Pixel::TRANSPARENT);
    assert_ne!(pixel(&frame, 5, 42), Pixel::TRANSPARENT);
}

#[test]
fn description_list_produces_layout_leaves_in_term_value_order() {
    let (mut scene, mut widgets) = setup();
    assert!(matches!(
        description_list(
            &mut widgets,
            &mut scene,
            None,
            &[("Good", "Value"), ("Bad\nterm", "Value")]
        ),
        Err(WidgetError::InvalidLabel)
    ));
    assert_eq!(scene.paint_commands().len(), 0);
    let pairs = description_list(
        &mut widgets,
        &mut scene,
        None,
        &[("Model", "A4"), ("Color", "Blue")],
    )
    .unwrap();
    let children = pairs
        .iter()
        .flatten()
        .copied()
        .map(|node| LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 40,
                height: 18,
            },
        })
        .collect::<Vec<_>>();
    let size = LogicalSize {
        width: 100,
        height: 60,
    };
    let placements = MeasuredLayout::measure(&LayoutNode::Grid {
        children: &children,
        columns: 2,
        gap: 4,
    })
    .unwrap()
    .arrange(size, Scale::new(1.).unwrap())
    .unwrap();
    scene
        .apply_arrangement(VIEW, placements.iter().map(|p| (p.node, p.bounds)))
        .unwrap();
    assert_eq!(placements[0].bounds.left, placements[2].bounds.left);
    assert_eq!(placements[1].bounds.left, placements[3].bounds.left);
    assert_eq!(widgets.text_role(&scene, pairs[0][0]), Some(TextRole::Hint));
    assert_eq!(
        widgets
            .label_format(&scene, pairs[0][1])
            .unwrap()
            .layout
            .overflow,
        LabelOverflow::Wrap
    );
    assert!(
        matches!(widgets.widget(&scene, pairs[1][1]), Some(Widget::Label { text }) if text == "Blue")
    );
}
