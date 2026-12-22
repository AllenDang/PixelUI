use super::*;
use crate::{input::InputState, raster::Canvas, scene::NodeSpec};

const EXTENT: ExtentPx = ExtentPx {
    width: 180,
    height: 120,
};
const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 180,
    bottom: 120,
};
const AREA: RectPx = RectPx {
    left: 8,
    top: 8,
    right: 165,
    bottom: 100,
};

fn pixel_at(pixels: &[Pixel], x: i32, y: i32) -> Pixel {
    pixels[y as usize * EXTENT.width as usize + x as usize]
}

fn fixture(kind: ControlKind) -> (Theme, Widgets, Scene, NodeId) {
    let theme = Theme::default();
    let mut scene = Scene::new(VIEW).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds: AREA,
            fill: Rgba {
                alpha: 0,
                ..theme.surface
            },
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(
            &scene,
            node,
            Widget::Control {
                id: ControlId(1),
                spec: ControlSpec {
                    kind,
                    enabled: true,
                },
                label: "CINDER".into(),
                skin: None,
            },
        )
        .unwrap();
    (theme, widgets, scene, node)
}

fn render(widgets: &Widgets, scene: &mut Scene, clip: RectPx, scale: f64) -> Vec<Pixel> {
    let mut pixels = vec![Pixel::TRANSPARENT; (EXTENT.width * EXTENT.height) as usize];
    let mut canvas = Canvas::new(&mut pixels, EXTENT, EXTENT.width as usize).unwrap();
    let item = *scene.paint_commands().next().unwrap();
    widgets
        .paint(
            &item,
            clip,
            scale,
            &mut canvas,
            &mut TextPainter::new(),
            false,
        )
        .unwrap();
    pixels
}

#[test]
fn proportional_labels_align_wrap_and_ellipsize_without_changing_dirty_tiles() {
    let area = RectPx {
        left: 20,
        top: 15,
        right: 37,
        bottom: 43,
    };
    let draw = |text, align, overflow, clip| {
        let mut pixels = vec![Pixel::TRANSPARENT; (EXTENT.width * EXTENT.height) as usize];
        let mut canvas = Canvas::new(&mut pixels, EXTENT, EXTENT.width as usize).unwrap();
        assert!(bitmap::formatted(
            &mut canvas,
            text,
            area,
            clip,
            (10., color(255, 255, 255), 1.),
            LabelLayout { align, overflow }
        ));
        pixels
    };
    let right = draw("é", LabelAlign::Right, LabelOverflow::Clip, VIEW);
    assert!((area.top..area.bottom).all(|y| pixel_at(&right, area.left, y) == Pixel::TRANSPARENT));
    assert!(
        (area.top..area.bottom).any(|y| pixel_at(&right, area.right - 5, y) != Pixel::TRANSPARENT)
    );
    assert_eq!(
        draw("é ABCD", LabelAlign::Left, LabelOverflow::Ellipsis, VIEW),
        draw("é…", LabelAlign::Left, LabelOverflow::Clip, VIEW),
    );
    let wrapped = draw("éi WW", LabelAlign::Left, LabelOverflow::Wrap, VIEW);
    let tile = RectPx {
        top: area.top + 14,
        ..area
    };
    let partial = draw("éi WW", LabelAlign::Left, LabelOverflow::Wrap, tile);
    assert!(partial.iter().any(|&px| px != Pixel::TRANSPARENT));
    for y in tile.top..tile.bottom {
        for x in tile.left..tile.right {
            assert_eq!(pixel_at(&partial, x, y), pixel_at(&wrapped, x, y));
        }
    }
}

#[test]
fn formatted_label_paints_aspect_fit_icon_and_invalidates_on_reset() {
    let mut scene = Scene::new(VIEW).unwrap();
    let id = scene
        .insert(NodeSpec {
            parent: None,
            bounds: AREA,
            fill: color(0, 0, 0),
            visible: true,
            hit_testable: false,
            focusable: false,
        })
        .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            id,
            Widget::Label {
                text: "TITLE".into(),
            },
        )
        .unwrap();
    let ink = Pixel::from_straight(color(11, 71, 123));
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![ink; 2],
    )
    .unwrap();
    scene.take_damage();
    widgets
        .format_label(
            &mut scene,
            id,
            LabelFormat {
                icon: Some(LabelIcon { image, side: 12 }),
                layout: LabelLayout {
                    align: LabelAlign::Center,
                    overflow: LabelOverflow::Ellipsis,
                },
            },
        )
        .unwrap();
    assert_eq!(scene.take_damage(), Some(AREA));
    for (scale, width) in [(1., 12), (1.25, 15), (2., 24)] {
        let pixels = render(&widgets, &mut scene, VIEW, scale);
        assert_eq!(
            pixels.into_iter().filter(|px| *px == ink).count(),
            width * (width / 2)
        );
    }
    widgets
        .format_label(&mut scene, id, LabelFormat::default())
        .unwrap();
    assert_eq!(scene.take_damage(), Some(AREA));
    widgets
        .format_label(&mut scene, id, LabelFormat::default())
        .unwrap();
    assert_eq!(scene.take_damage(), None);
}

#[test]
fn optional_button_icon_invalidates_pixels_without_changing_the_control() {
    let (theme, mut widgets, mut scene, node) =
        fixture(ControlKind::Button(crate::controls::ButtonStyle::Secondary));
    let clean = render(&widgets, &mut scene, VIEW, 1.25);
    scene.take_damage();
    let accent = color(0, 255, 200);
    let icon = IconStyle {
        icon: Icon::named("save").unwrap(),
        side: 16,
        tint: Some(accent),
    };
    widgets.set_icon(&mut scene, node, Some(icon)).unwrap();
    assert_eq!(scene.take_damage(), Some(AREA));
    widgets.set_icon(&mut scene, node, Some(icon)).unwrap();
    assert_eq!(scene.take_damage(), None);
    let tinted = Pixel::from_straight(accent);
    assert!(render(&widgets, &mut scene, VIEW, 1.25).contains(&tinted));
    widgets.set_icon(&mut scene, node, None).unwrap();
    assert_eq!(render(&widgets, &mut scene, VIEW, 1.25), clean);
    widgets.set_icon(&mut scene, node, Some(icon)).unwrap();
    widgets
        .perform(&mut scene, ControlId(1), ControlAction::SetEnabled(false))
        .unwrap();
    let disabled = render(&widgets, &mut scene, VIEW, 1.25);
    assert!(!disabled.contains(&tinted));
    assert!(disabled.contains(&Pixel::from_straight(theme.muted_text)));
    assert_eq!(widgets.control_parts(node).unwrap().1, "CINDER");
}

#[test]
fn list_icon_follows_key_when_rows_move_and_can_be_cleared() {
    let mut scene = Scene::new(VIEW).unwrap();
    let node = scene
        .insert(NodeSpec {
            bounds: AREA,
            parent: None,
            fill: color(0, 0, 0),
            visible: true,
            focusable: true,
            hit_testable: true,
        })
        .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let rows = || {
        vec![
            ListRow::item(RowKey(5), "Open"),
            ListRow::item(RowKey(8), "Save"),
        ]
    };
    widgets
        .bind(
            &scene,
            node,
            Widget::List(List::from_rows(24, rows()).unwrap()),
        )
        .unwrap();
    let tint = color(255, 24, 205);
    let icon = IconStyle {
        icon: Icon::named("save").unwrap(),
        side: 16,
        tint: Some(tint),
    };
    widgets
        .set_item_icon(&mut scene, node, RowKey(8), Some(icon))
        .unwrap();
    let first_y = |pixels: Vec<Pixel>| {
        pixels
            .iter()
            .position(|pixel| *pixel == Pixel::from_straight(tint))
            .map(|offset| offset / EXTENT.width as usize)
    };
    let before = first_y(render(&widgets, &mut scene, VIEW, 1.)).unwrap();
    let mut reversed = rows();
    reversed.reverse();
    widgets
        .replace_list_rows(&mut scene, node, reversed)
        .unwrap();
    let after = first_y(render(&widgets, &mut scene, VIEW, 1.)).unwrap();
    assert_eq!(before - after, 24);
    widgets
        .set_item_icon(&mut scene, node, RowKey(8), None)
        .unwrap();
    assert_eq!(first_y(render(&widgets, &mut scene, VIEW, 1.)), None);
}

#[cfg(feature = "text-widgets")]
#[test]
fn icon_prefix_moves_editor_caret_and_native_candidate_anchor_together() {
    let theme = Theme::default();
    let mut editor = TextField::search(128, "Query".into()).unwrap();
    let mut painter = TextPainter::new();
    for scale in [1., 1.25, 2.] {
        editor.set_icon(None);
        let before = painter
            .editor_anchor(&mut editor, AREA, VIEW, theme, scale)
            .unwrap();
        editor.set_icon(Some(IconStyle {
            icon: Icon::named("search").unwrap(),
            side: 16,
            tint: None,
        }));
        let (body, rect) = editor.areas(AREA, theme, scale).unwrap();
        let rect = rect.unwrap();
        let after = painter
            .editor_anchor(&mut editor, AREA, VIEW, theme, scale)
            .unwrap();
        assert!(body.left > rect.right);
        assert_eq!(after.left - before.left, body.left - rect.left);
        let end = painter.editor_hit(
            &editor,
            AREA,
            crate::scene::PointPx {
                x: after.left,
                y: after.top,
            },
            theme,
            scale,
        );
        assert_eq!(end, Some("Query".len()));
    }
}

#[test]
fn swatch_checker_is_stable_in_clipped_damage_and_accepts_alpha_extrema() {
    let theme = Theme::default();
    let color = color(25, 65, 160);
    let clip = RectPx {
        left: 14,
        top: 48,
        right: 31,
        bottom: 55,
    };
    let draw = |clip, grid, alpha| {
        let mut pixels = vec![Pixel::TRANSPARENT; (EXTENT.width * EXTENT.height) as usize];
        let mut canvas = Canvas::new(&mut pixels, EXTENT, EXTENT.width as usize).unwrap();
        pixel::swatch(
            &mut canvas,
            AREA,
            clip,
            grid,
            theme.surface,
            Rgba { alpha, ..color },
        );
        pixels
    };
    for scale in [1., 1.25, 2.] {
        let grid = pixel::unit(scale);
        for alpha in [0, 128, 255] {
            let full = draw(VIEW, grid, alpha);
            let clipped = draw(clip, grid, alpha);
            for y in clip.top..clip.bottom {
                for x in clip.left..clip.right {
                    assert_eq!(pixel_at(&clipped, x, y), pixel_at(&full, x, y));
                }
            }
            let a = pixel_at(&full, 8, 54);
            let b = pixel_at(&full, 8 + 4 * grid, 54);
            if alpha == 255 {
                assert_eq!(a, Pixel::from_straight(color));
                assert_eq!(a, b);
            } else {
                assert_ne!(a, b);
                assert_ne!(a, Pixel::TRANSPARENT);
            }
        }
    }
}

#[test]
fn color_tracks_keep_gradient_endpoints_and_checkerboard_under_partial_damage() {
    use super::picker::ColorTrack;
    let surface = Theme::default().surface;
    let ink = color(25, 65, 160);
    let value = SteppedValue {
        min: 0,
        max: 255,
        step: 1,
        value: 128,
    };
    for scale in [1., 1.25, 2.] {
        let grid = pixel::unit(scale);
        let axis = pixel::slider_axis(AREA, scale, 6);
        let y = axis.bottom - 6 * grid;
        let clip = RectPx {
            left: axis.left + 1,
            right: axis.right - 2,
            top: y - grid,
            bottom: y + grid,
        };
        let draw = |clip, track| {
            let mut pixels = vec![Pixel::TRANSPARENT; (EXTENT.width * EXTENT.height) as usize];
            let mut canvas = Canvas::new(&mut pixels, EXTENT, EXTENT.width as usize).unwrap();
            pixel::color_slider(&mut canvas, axis, clip, value, grid, surface, track);
            pixels
        };
        let hue = draw(VIEW, ColorTrack::Hue);
        assert_eq!(
            pixel_at(&hue, axis.left, y),
            Pixel::from_straight(color(255, 0, 0))
        );
        let green = pixel_at(&hue, axis.left + (axis.right - axis.left) / 3, y).rgba();
        assert!(green[1] == 255 && green[0] < 12 && green[2] < 12);
        let opacity = draw(VIEW, ColorTrack::Opacity(ink));
        assert_eq!(
            pixel_at(&opacity, axis.right - 1, y),
            Pixel::from_straight(ink)
        );
        assert_eq!(
            pixel_at(&opacity, axis.left, y - 1),
            Pixel::from_straight(pixel::tone(surface, -40))
        );
        assert_eq!(
            pixel_at(&opacity, axis.left, y),
            Pixel::from_straight(pixel::tone(surface, 40))
        );
        let partial = draw(clip, ColorTrack::Opacity(ink));
        for y in clip.top..clip.bottom {
            for x in clip.left..clip.right {
                assert_eq!(pixel_at(&partial, x, y), pixel_at(&opacity, x, y));
            }
        }
    }
}

#[test]
fn pixel_bevel_preserves_grid_notches_and_partial_repaint() {
    let (theme, widgets, mut scene, _) =
        fixture(ControlKind::Button(crate::controls::ButtonStyle::Secondary));
    let damage = RectPx {
        left: 24,
        top: 10,
        right: 80,
        bottom: 70,
    };
    for scale in [1., 1.25, 2.] {
        let grid = pixel::unit(scale);
        let full = render(&widgets, &mut scene, AREA, scale);
        assert_eq!(pixel_at(&full, AREA.left, AREA.top), Pixel::TRANSPARENT);
        assert_eq!(
            pixel_at(&full, AREA.left + grid, AREA.top),
            Pixel::from_straight(pixel::tone(theme.surface, -40))
        );
        assert_eq!(
            pixel_at(&full, AREA.left + 2 * grid, AREA.top + grid),
            Pixel::from_straight(pixel::tone(theme.surface, 32))
        );
        assert_eq!(
            pixel_at(&full, AREA.left + 2 * grid, AREA.bottom - grid - 1),
            Pixel::from_straight(pixel::tone(theme.surface, -24))
        );
        let partial = render(&widgets, &mut scene, damage, scale);
        for y in 0..VIEW.bottom {
            for x in 0..VIEW.right {
                let expected = if damage.contains(PointPx { x, y }) {
                    pixel_at(&full, x, y)
                } else {
                    Pixel::TRANSPARENT
                };
                assert_eq!(pixel_at(&partial, x, y), expected);
            }
        }
    }
}

#[test]
fn native_latin_strikes_keep_proportions_hard_edges_and_stable_damage() {
    let area = RectPx {
        left: 4,
        top: 4,
        right: 160,
        bottom: 36,
    };
    let ink = Theme::default().text;
    let solid = Pixel::from_straight(ink);
    let draw = |text, size, scale, area, clip| {
        let mut pixels = vec![Pixel::TRANSPARENT; (EXTENT.width * EXTENT.height) as usize];
        let mut canvas = Canvas::new(&mut pixels, EXTENT, EXTENT.width as usize).unwrap();
        let supported = bitmap::formatted(
            &mut canvas,
            text,
            area,
            clip,
            (size * scale as f32, ink, scale),
            LabelLayout::default(),
        );
        (supported, pixels)
    };
    for (size, cap_height) in [(10., 7), (12., 9)] {
        let native_area = RectPx {
            bottom: area.top + size as i32 + 4,
            ..area
        };
        let (_, native) = draw("A", size, 1., native_area, VIEW);
        let ink_rows = (native_area.top..native_area.bottom)
            .filter(|&y| (area.left..area.right).any(|x| pixel_at(&native, x, y) == solid))
            .count();
        assert_eq!(ink_rows, cap_height);
        let double_area = RectPx {
            bottom: area.top + 2 * (size as i32 + 4),
            ..area
        };
        let (_, double) = draw("A", size, 2., double_area, VIEW);
        for y in 0..native_area.bottom - area.top {
            for x in 0..12 {
                let dot = pixel_at(&native, area.left + x, area.top + y);
                for (dx, dy) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    assert_eq!(
                        pixel_at(&double, area.left + 2 * x + dx, area.top + 2 * y + dy),
                        dot
                    );
                }
            }
        }
        for scale in [1., 1.25, 2.] {
            let damage = RectPx {
                left: 10,
                top: 7,
                right: 63,
                bottom: 29,
            };
            let (supported, full) = draw("Wi · ⌘K → é", size, scale, area, VIEW);
            let (_, partial) = draw("Wi · ⌘K → é", size, scale, area, damage);
            assert!(supported && partial.contains(&solid));
            for y in 0..VIEW.bottom {
                for x in 0..VIEW.right {
                    let pixel = pixel_at(&full, x, y);
                    assert!(pixel == solid || pixel == Pixel::TRANSPARENT);
                    assert_eq!(
                        pixel_at(&partial, x, y),
                        if damage.contains(PointPx { x, y }) {
                            pixel
                        } else {
                            Pixel::TRANSPARENT
                        }
                    );
                }
            }
        }
        assert_ne!(
            draw("iii", size, 1., area, VIEW).1,
            draw("WWW", size, 1., area, VIEW).1
        );
    }
    let (supported, pixels) = draw("Save 中文", 12., 1., area, VIEW);
    assert!(!supported);
    assert!(pixels.iter().all(|&px| px == Pixel::TRANSPARENT));
}

#[test]
fn hover_repaints_only_the_control_and_clears_on_keyboard_or_disable() {
    let (_, mut widgets, mut scene, _) =
        fixture(ControlKind::Button(crate::controls::ButtonStyle::Secondary));
    let mut input = InputState::default();
    let send = |widgets: &mut Widgets, scene: &mut Scene, input: &mut InputState, event| {
        let route = input.apply(scene, event);
        assert!(
            widgets
                .dispatch(scene, event, route, input.pointer(), 1.)
                .unwrap()
                .is_none()
        );
    };
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    let idle = render(&widgets, &mut scene, AREA, 1.);
    scene.take_damage();
    let over = Input::PointerMoved {
        position: PointPx { x: 120, y: 75 },
    };
    send(&mut widgets, &mut scene, &mut input, over);
    assert_eq!(scene.take_damage(), Some(AREA));
    assert_ne!(render(&widgets, &mut scene, AREA, 1.), idle);
    send(&mut widgets, &mut scene, &mut input, over);
    assert_eq!(scene.take_damage(), None);
    send(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::Key {
            key: Key::Escape,
            phase: Phase::Pressed,
        },
    );
    assert_eq!(scene.take_damage(), Some(AREA));
    assert_eq!(render(&widgets, &mut scene, AREA, 1.), idle);
    send(&mut widgets, &mut scene, &mut input, over);
    widgets
        .perform(&mut scene, ControlId(1), ControlAction::SetEnabled(false))
        .unwrap();
    assert_eq!(widgets.hovered_control, None);
    scene.take_damage();
    send(&mut widgets, &mut scene, &mut input, over);
    assert_eq!(scene.take_damage(), None);
    assert_eq!(widgets.hovered_control, None);
    widgets
        .perform(&mut scene, ControlId(1), ControlAction::SetEnabled(true))
        .unwrap();
    assert_eq!(render(&widgets, &mut scene, AREA, 1.), idle);
}

#[test]
fn text_role_changes_paint_metrics_and_invalidates_without_changing_bounds() {
    let (theme, mut widgets, mut scene, node) = fixture(ControlKind::Link);
    scene.take_damage();
    widgets
        .set_text_role(&mut scene, node, TextRole::Body)
        .unwrap();
    assert_eq!(scene.take_damage(), Some(AREA));
    let body = widgets.text_theme(node);
    assert_eq!(body.font_size, theme.font_size);
    assert_eq!(body.pixel_text, theme.pixel_text);
    assert_eq!(scene.widget_bounds(node), Some(AREA));
    widgets
        .set_text_role(&mut scene, node, TextRole::Body)
        .unwrap();
    assert_eq!(scene.take_damage(), None);
    widgets
        .set_text_role(&mut scene, node, TextRole::Ui)
        .unwrap();
    assert_eq!(widgets.text_theme(node).font_size, theme.font_size);
    assert_eq!(scene.take_damage(), Some(AREA));
    for (role, ink) in [
        (TextRole::Hint, theme.muted_text),
        (TextRole::Heading, theme.text),
    ] {
        widgets.set_text_role(&mut scene, node, role).unwrap();
        let styled = widgets.text_theme(node);
        assert_eq!(styled.font_size, theme.font_size);
        assert_eq!(styled.text, ink);
        assert!(styled.pixel_text);
    }
}

#[test]
fn keyboard_arms_visible_press_and_releases_one_activation() {
    let (theme, mut widgets, mut scene, node) =
        fixture(ControlKind::Button(crate::controls::ButtonStyle::Secondary));
    let mut input = InputState::default();
    input.apply(&mut scene, Input::WindowFocused { focused: true });
    scene.set_focus(Some(node)).unwrap();
    scene.take_damage();
    let press = Input::Key {
        key: Key::Space,
        phase: Phase::Pressed,
    };
    let route = input.apply(&mut scene, press);
    assert!(
        widgets
            .input(&mut scene, press, route, None, 1.)
            .unwrap()
            .is_none()
    );
    assert_eq!(scene.take_damage(), Some(AREA));
    let down = render(&widgets, &mut scene, AREA, 1.);
    assert_eq!(
        pixel_at(&down, 120, 75),
        Pixel::from_straight(theme.pressed)
    );
    let release = Input::Key {
        key: Key::Space,
        phase: Phase::Released,
    };
    let route = input.apply(&mut scene, release);
    assert_eq!(
        widgets
            .input(&mut scene, release, route, None, 1.)
            .unwrap()
            .unwrap()
            .change,
        ControlChange::Activated
    );
    assert!(
        widgets
            .input(&mut scene, release, route, None, 1.)
            .unwrap()
            .is_none()
    );
    let up = render(&widgets, &mut scene, AREA, 1.);
    assert_eq!(pixel_at(&up, 120, 75), Pixel::from_straight(theme.surface));
}

#[test]
fn slider_grip_centers_are_exact_pointer_extrema_at_every_scale() {
    for scale in [1., 1.25, 2.] {
        let slider = SteppedValue {
            min: -4,
            max: 8,
            step: 3,
            value: 2,
        };
        let (theme, mut widgets, mut scene, _) = fixture(ControlKind::Slider(slider));
        let mut input = InputState::default();
        input.apply(&mut scene, Input::WindowFocused { focused: true });
        let axis = pixel::slider_axis(AREA, scale, theme.padding);
        for (x, expected) in [(axis.left, slider.min), (axis.right - 1, slider.max)] {
            let moved = Input::PointerMoved {
                position: PointPx { x, y: 83 },
            };
            input.apply(&mut scene, moved);
            let press = Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            };
            let route = input.apply(&mut scene, press);
            let event = widgets
                .input(&mut scene, press, route, input.pointer(), scale)
                .unwrap()
                .unwrap();
            assert_eq!(event.change, ControlChange::Value(expected));
            let release = Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            };
            let route = input.apply(&mut scene, release);
            widgets
                .input(&mut scene, release, route, input.pointer(), scale)
                .unwrap();
            let painted = render(&widgets, &mut scene, AREA, scale);
            let tick = AREA.bottom - 6 * pixel::unit(scale);
            assert_eq!(
                pixel_at(&painted, x, tick),
                Pixel::from_straight(pixel::tone(theme.accent, -38))
            );
        }
    }
}
