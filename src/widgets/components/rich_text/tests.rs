use super::*;
use crate::raster::{Canvas, ExtentPx, Pixel};
use crate::scene::NodeSpec;
use crate::widgets::{TextPainter, Theme, Widget};

const WIDTH: usize = 160;
const HEIGHT: usize = 120;
const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: WIDTH as i32,
    bottom: HEIGHT as i32,
};
const RED: Rgba = Rgba {
    red: 255,
    green: 0,
    blue: 0,
    alpha: 128,
};
const BLUE: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 255,
    alpha: 255,
};

fn node(scene: &mut Scene, bounds: RectPx, parent: Option<NodeId>) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            fill: Rgba { alpha: 0, ..BLUE },
            visible: true,
            hit_testable: false,
            focusable: false,
        })
        .unwrap()
}

fn paint(
    scene: &mut Scene,
    widgets: &Widgets,
    id: NodeId,
    painter: &mut TextPainter,
    damage: RectPx,
) -> Vec<Pixel> {
    let mut pixels = vec![Pixel::TRANSPARENT; WIDTH * HEIGHT];
    let mut canvas = Canvas::new(
        &mut pixels,
        ExtentPx {
            width: WIDTH as u32,
            height: HEIGHT as u32,
        },
        WIDTH,
    )
    .unwrap();
    let command = *scene.paint_commands().find(|item| item.node == id).unwrap();
    if let Some(clip) = damage.intersect(command.bounds) {
        widgets
            .paint(&command, clip, 1., &mut canvas, painter, false)
            .unwrap();
    }
    pixels
}

fn ink(pixels: &[Pixel]) -> impl Iterator<Item = (PointPx, [u8; 4])> + '_ {
    pixels.iter().enumerate().filter_map(|(i, pixel)| {
        let rgba = pixel.rgba();
        (rgba[3] != 0).then_some((
            PointPx {
                x: (i % WIDTH) as i32,
                y: (i / WIDTH) as i32,
            },
            rgba,
        ))
    })
}

#[test]
fn rich_text_preserves_utf8_and_combines_run_styles() {
    let text = RichText::new([
        TextRun::new("A"),
        TextRun::new("").bold(),
        TextRun::new("é "),
        TextRun::new("世界\n\t").bold().italic().code().color(RED),
    ])
    .unwrap();
    assert_eq!(text.text(), "Aé 世界\n\t");
    assert_eq!(text.runs.len(), 2);
    assert_eq!(text.runs[0].0, 0..4);
    assert_eq!(&text.text()[text.runs[1].0.clone()], "世界\n\t");
    let attrs = text.runs[1].1.attrs();
    assert_eq!(attrs.weight, Weight::BOLD);
    assert_eq!(attrs.style, Style::Italic);
    assert_eq!(attrs.family, Family::Monospace);
    assert_eq!(attrs.color_opt, Some(Color::rgba(255, 0, 0, 128)));
    assert!(matches!(
        RichText::new([TextRun::new("\0")]),
        Err(WidgetError::InvalidLabel)
    ));
    let at_limit = "a".repeat(MAX_LABEL_BYTES);
    assert!(RichText::new([TextRun::new(&at_limit)]).is_ok());
    assert!(matches!(
        RichText::new([TextRun::new(at_limit), TextRun::new("é")]),
        Err(WidgetError::InvalidLabel)
    ));
}

#[test]
fn small_styled_text_keeps_antialiasing_in_a_pixel_theme() {
    let mut scene = Scene::new(VIEW).unwrap();
    let id = node(&mut scene, VIEW, None);
    let mut painter = TextPainter::new();
    let mut render = |pixel_text| {
        let mut widgets = Widgets::new(Theme {
            text: BLUE,
            font_size: 12,
            pixel_text,
            ..Theme::default()
        })
        .unwrap();
        RichText::new([
            TextRun::new("Retained ").bold(),
            TextRun::new("controls. "),
            TextRun::new("Tab").code(),
            TextRun::new(" moves focus."),
        ])
        .unwrap()
        .bind(&mut widgets, &mut scene, id)
        .unwrap();
        paint(&mut scene, &widgets, id, &mut painter, VIEW)
    };
    let smooth = render(false);
    assert!(ink(&smooth).any(|(_, [_, _, _, alpha])| alpha < 255));
    assert!(
        render(true) == smooth,
        "pixel text must not quantize styled runs"
    );
}

#[test]
fn rich_text_wraps_together_without_leaking_ink_or_layout_to_plain_labels() {
    let theme = Theme {
        text: BLUE,
        font_size: 16,
        ..Theme::default()
    };
    let mut scene = Scene::new(VIEW).unwrap();
    let id = node(&mut scene, VIEW, None);
    let plain = node(&mut scene, VIEW, None);
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(
            &scene,
            plain,
            Widget::Label {
                text: "MMMM MMMM".into(),
            },
        )
        .unwrap();
    let text = RichText::new([
        TextRun::new("MMMM ").bold(),
        TextRun::new("MMMM").color(RED).code(),
    ])
    .unwrap();
    text.bind(&mut widgets, &mut scene, id).unwrap();
    let mut painter = TextPainter::new();
    let plain_before = paint(&mut scene, &widgets, plain, &mut painter, VIEW);
    let bands = |scene: &mut Scene, painter: &mut TextPainter| {
        let pixels = paint(scene, &widgets, id, painter, VIEW);
        let mut blue = Vec::new();
        let mut red = Vec::new();
        for (p, [r, g, b, a]) in ink(&pixels) {
            assert_eq!(g, 0);
            if r != 0 {
                assert!(b == 0 && a <= RED.alpha);
                red.push(p.y);
            } else {
                assert_ne!(b, 0);
                blue.push(p.y);
            }
        }
        (*blue.iter().max().unwrap(), *red.iter().min().unwrap())
    };
    let wide = bands(&mut scene, &mut painter);
    assert!(wide.1 <= wide.0, "runs should share a line: {wide:?}");
    scene.set_bounds(id, RectPx { right: 55, ..VIEW }).unwrap();
    let narrow = bands(&mut scene, &mut painter);
    assert!(
        narrow.1 > narrow.0,
        "runs should wrap as one paragraph: {narrow:?}"
    );
    scene.set_bounds(id, VIEW).unwrap();
    assert_eq!(bands(&mut scene, &mut painter), wide);
    assert_eq!(
        paint(&mut scene, &widgets, plain, &mut painter, VIEW),
        plain_before
    );
}

#[test]
fn rich_text_preserves_ligatures_within_ink_and_honors_rgba_boundaries() {
    let theme = Theme {
        text: BLUE,
        font_size: 32,
        ..Theme::default()
    };
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(theme).unwrap();
    let mut painter = TextPainter::new();
    // Pick a font that really forms the ligature, rather than letting the
    // platform default make the regression pass with unligated letters.
    let fonts = &mut painter.backend.fonts;
    let families = fonts
        .db()
        .faces()
        .filter(|face| face.style == Style::Normal && face.weight == Weight::NORMAL)
        .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
        .collect::<Vec<_>>();
    let mut probe = cosmic_text::Buffer::new(fonts, cosmic_text::Metrics::new(32., 40.));
    let family = families
        .iter()
        .find(|family| {
            probe.set_text(
                "fi",
                &Attrs::new().family(Family::Name(family)),
                cosmic_text::Shaping::Advanced,
                None,
            );
            probe.shape_until_scroll(fonts, false);
            probe.layout_runs().any(|row| {
                matches!(row.glyphs, [glyph] if glyph.start == 0 && glyph.end == 2 && glyph.glyph_id != 0)
            })
        })
        .expect("a system font with the standard fi ligature");
    fonts.db_mut().set_sans_serif_family(family);
    let mut render = |runs| {
        let id = node(&mut scene, VIEW, None);
        RichText::new(runs)
            .unwrap()
            .bind(&mut widgets, &mut scene, id)
            .unwrap();
        let pixels = paint(&mut scene, &widgets, id, &mut painter, VIEW);
        let ligated = painter
            .backend
            .label
            .layout_runs()
            .any(|row| matches!(row.glyphs, [glyph] if glyph.start == 0 && glyph.end == 2));
        (pixels, ligated)
    };
    let (ligature, ligated) = render(vec![TextRun::new("fi")]);
    assert!(ligated && ink(&ligature).next().is_some());
    let (same_ink, ligated) = render(vec![TextRun::new("f"), TextRun::new("i").color(BLUE)]);
    assert!(ligated && same_ink == ligature);
    let (f, _) = render(vec![TextRun::new("f")]);
    assert!(f != ligature);
    let (transparent_i, _) = render(vec![
        TextRun::new("f"),
        TextRun::new("i").color(Rgba { alpha: 0, ..BLUE }),
    ]);
    assert!(f == transparent_i, "transparent i must add no pixels");
    let (next_line, _) = render(vec![TextRun::new("é\nf")]);
    let (next_line_with_transparent_i, _) = render(vec![
        TextRun::new("é\nf"),
        TextRun::new("i").color(Rgba { alpha: 0, ..BLUE }),
    ]);
    assert!(next_line == next_line_with_transparent_i);
    let (two_colors, _) = render(vec![TextRun::new("f"), TextRun::new("i").color(RED)]);
    assert!(ink(&two_colors).any(|(_, [r, _, b, a])| r > 0 && b == 0 && a <= RED.alpha));
    assert!(ink(&two_colors).any(|(_, [r, _, b, _])| r == 0 && b > 0));
}

#[test]
fn rich_text_color_changes_preserve_arabic_joining_and_combining_clusters() {
    let theme = Theme {
        text: BLUE,
        font_size: 32,
        ..Theme::default()
    };
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(theme).unwrap();
    let mut painter = TextPainter::new();
    let mut render = |runs| {
        let id = node(&mut scene, VIEW, None);
        RichText::new(runs)
            .unwrap()
            .bind(&mut widgets, &mut scene, id)
            .unwrap();
        let pixels = paint(&mut scene, &widgets, id, &mut painter, VIEW);
        let glyphs = painter
            .backend
            .label
            .layout_runs()
            .flat_map(|row| row.glyphs)
            .map(|g| (g.font_id, g.glyph_id, g.start..g.end, g.x, g.w))
            .collect::<Vec<_>>();
        (pixels, glyphs)
    };
    let (_, isolated) = render(vec![TextRun::new("ب")]);
    let (_, joined) = render(vec![TextRun::new("بب")]);
    assert_eq!(isolated.len(), 1);
    assert_eq!(joined.len(), 2);
    assert!(joined.iter().all(|g| g.0 == isolated[0].0 && g.1 != 0));
    assert!(
        joined
            .iter()
            .any(|g| g.1 != isolated[0].1 || g.4 != isolated[0].4)
    );
    let (two_colors, colored_joined) =
        render(vec![TextRun::new("ب"), TextRun::new("ب").color(RED)]);
    assert_eq!(colored_joined, joined);
    assert!(ink(&two_colors).any(|(_, [r, _, b, _])| r > 0 && b == 0));
    assert!(ink(&two_colors).any(|(_, [r, _, b, _])| r == 0 && b > 0));

    let (combined, cluster) = render(vec![TextRun::new("A\u{301}")]);
    assert!(cluster.iter().all(|g| g.2 == (0..3)));
    let (colored_mark, colored_cluster) =
        render(vec![TextRun::new("A"), TextRun::new("\u{301}").color(RED)]);
    assert_eq!(colored_cluster, cluster);
    assert!(
        colored_mark == combined,
        "an indivisible glyph uses its cluster's ink"
    );
}

#[test]
fn rich_text_aligns_and_clips_partial_repaint_without_repositioning() {
    let mut scene = Scene::new(VIEW).unwrap();
    let parent = node(&mut scene, RectPx { right: 153, ..VIEW }, None);
    let id = node(&mut scene, VIEW, Some(parent));
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    RichText::new([TextRun::new("MMMM\n"), TextRun::new("MMMM").italic()])
        .unwrap()
        .align(LabelAlign::Right)
        .bind(&mut widgets, &mut scene, id)
        .unwrap();
    let mut painter = TextPainter::new();
    let full = paint(&mut scene, &widgets, id, &mut painter, VIEW);
    let positions: Vec<_> = ink(&full).map(|(p, _)| p).collect();
    assert!(!positions.is_empty());
    assert!(positions.iter().all(|p| (80..153).contains(&p.x)));
    assert!(positions.iter().any(|p| p.y < 14));
    assert!(positions.iter().any(|p| p.y >= 14));
    let damage = RectPx {
        left: 138,
        top: 2,
        right: 160,
        bottom: 25,
    };
    let partial = paint(&mut scene, &widgets, id, &mut painter, damage);
    assert!(ink(&partial).next().is_some());
    for (i, pixel) in partial.into_iter().enumerate() {
        let point = PointPx {
            x: (i % WIDTH) as i32,
            y: (i / WIDTH) as i32,
        };
        assert_eq!(
            pixel,
            if damage.contains(point) {
                full[i]
            } else {
                Pixel::TRANSPARENT
            }
        );
    }
}

#[cfg(feature = "accessibility")]
#[test]
fn rich_text_exposes_full_plain_text_and_invalidates_retained_edits() {
    use accesskit::{Action, NodeId as AxId, Role};

    let mut scene = Scene::new(VIEW).unwrap();
    let bounds = RectPx {
        right: 20,
        bottom: 4,
        ..VIEW
    };
    let id = node(&mut scene, bounds, None);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    RichText::new([TextRun::new("Start\n"), TextRun::new("hidden").bold()])
        .unwrap()
        .bind(&mut widgets, &mut scene, id)
        .unwrap();
    let ax = |widgets: &Widgets, scene: &mut Scene| {
        widgets
            .ax_project(scene, "Test", VIEW, 1.)
            .nodes
            .into_iter()
            .find(|(node, _)| *node == AxId(id.a11y_number()))
            .unwrap()
            .1
    };
    let label = ax(&widgets, &mut scene);
    assert_eq!(label.role(), Role::Label);
    assert_eq!(label.value(), Some("Start\nhidden"));
    assert!(!label.supports_action(Action::Click));
    assert!(!label.supports_action(Action::Focus));
    scene.take_damage();
    widgets
        .edit_custom(&mut scene, id, |text: &mut RichText| {
            *text = RichText::new([TextRun::new("Changed")]).unwrap();
        })
        .unwrap();
    assert_eq!(scene.take_damage(), Some(bounds));
    assert_eq!(ax(&widgets, &mut scene).value(), Some("Changed"));
}
