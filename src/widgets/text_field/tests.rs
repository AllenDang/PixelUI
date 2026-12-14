use super::*;
use crate::raster::{ExtentPx, Pixel};
use crate::scene::Rgba;

#[test]
fn search_candidates_share_list_focus_and_use_one_undoable_replacement() {
    use crate::{
        input::{Input, InputState, Key, Phase, PointerButton},
        scene::NodeSpec,
        widgets::{List, RowIndex, WidgetMessage},
    };
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: 180,
        bottom: 90,
    };
    let mut scene = Scene::new(viewport).unwrap();
    let mut add = |top, bottom| {
        scene
            .insert(NodeSpec {
                parent: None,
                bounds: RectPx {
                    top,
                    bottom,
                    ..viewport
                },
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible: true,
                hit_testable: true,
                focusable: true,
            })
            .unwrap()
    };
    let query = add(0, 25);
    let list = add(25, 90);
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            query,
            Widget::TextField(Box::new(TextField::search(64, "old".into()).unwrap())),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            list,
            Widget::List(List::new(20, vec!["new".into(), "other".into()]).unwrap()),
        )
        .unwrap();
    widgets
        .bind_search_suggestions(&scene, query, list)
        .unwrap();
    let mut input = InputState::default();
    let mut route = |scene: &mut Scene, widgets: &mut Widgets, event| {
        let route = input.apply(scene, event);
        widgets
            .dispatch(scene, event, route, input.pointer(), 1.)
            .unwrap()
    };
    let key = |key, phase| Input::Key { key, phase };
    route(
        &mut scene,
        &mut widgets,
        Input::WindowFocused { focused: true },
    );
    scene.set_focus(Some(query)).unwrap();
    route(&mut scene, &mut widgets, key(Key::Down, Phase::Pressed));
    assert_eq!(scene.focus(), Some(list));
    route(&mut scene, &mut widgets, key(Key::Enter, Phase::Pressed));
    assert_eq!(
        route(&mut scene, &mut widgets, key(Key::Enter, Phase::Released)),
        Some(WidgetMessage::ListActivated {
            node: list,
            row: RowIndex(0)
        })
    );
    route(&mut scene, &mut widgets, key(Key::Escape, Phase::Pressed));
    assert_eq!(scene.focus(), Some(query));
    assert_eq!(scene.widget_clip(list), None);
    assert_eq!(widgets.text_editor(query).unwrap().text(), "old");

    scene.set_visible(list, true).unwrap();
    let pointer = |y| Input::PointerMoved {
        position: PointPx { x: 20, y },
    };
    let button = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    route(&mut scene, &mut widgets, pointer(27));
    route(&mut scene, &mut widgets, button(Phase::Pressed));
    route(&mut scene, &mut widgets, pointer(50));
    assert_eq!(
        route(&mut scene, &mut widgets, button(Phase::Released)),
        None
    );
    route(&mut scene, &mut widgets, pointer(27));
    route(&mut scene, &mut widgets, button(Phase::Pressed));
    assert_eq!(
        route(&mut scene, &mut widgets, button(Phase::Released)),
        Some(WidgetMessage::ListActivated {
            node: list,
            row: RowIndex(0)
        })
    );
    widgets
        .edit_text(&mut scene, query, Edit::ReplaceAll("new"))
        .unwrap();
    assert_eq!(widgets.text_editor(query).unwrap().text(), "new");
    assert!(widgets.edit_text(&mut scene, query, Edit::Undo).unwrap());
    assert_eq!(widgets.text_editor(query).unwrap().text(), "old");
}

#[test]
fn multiline_mark_reveals_a_caret_and_clipped_repaint_matches_at_each_scale() {
    let theme = Theme::default();
    let mut fonts = FontEngine::new();
    let mut painter = EditorPainter::new(&mut fonts);
    let opts = TextOptions {
        mode: TextMode::MultiLine,
        ..TextOptions::default()
    };
    let mut field = TextField::new(opts, String::from("A\nB café\nC\nD\nE\n")).unwrap();
    field.preedit("中文", Some((3, 6)));
    let extent = ExtentPx {
        width: 156,
        height: 100,
    };
    let bounds = RectPx {
        left: 8,
        top: 6,
        right: 145,
        bottom: 66,
    };
    for scale in [1., 1.25, 2.] {
        let layout = painter
            .layout(&mut fonts, &field, bounds, theme, scale)
            .unwrap();
        let anchor = layout
            .anchor(bounds)
            .expect("the scrolling editor reveals its mark");
        assert!(layout.offset().1 > 0);
        assert!(layout.position(layout.mark.end).unwrap().top >= 5 * 12);
        assert_eq!(layout.caret, Some(anchor));
        let clip = RectPx {
            left: anchor.left,
            top: anchor.top,
            right: anchor.right + 5,
            bottom: anchor.bottom,
        };
        let mut paint = |clip| {
            let mut pixels = vec![Pixel::TRANSPARENT; 156 * 100];
            let mut canvas = Canvas::new(&mut pixels, extent, 156).unwrap();
            layout.paint(&mut canvas, clip, theme, true, &mut fonts);
            pixels
        };
        let full = paint(bounds);
        let partial = paint(clip);
        assert_eq!(
            partial[anchor.top as usize * 156 + anchor.left as usize],
            Pixel::from_straight(theme.accent)
        );
        for (i, pixel) in partial.into_iter().enumerate() {
            let point = PointPx {
                x: (i % 156) as i32,
                y: (i / 156) as i32,
            };
            assert_eq!(
                pixel,
                if clip.contains(point) {
                    full[i]
                } else {
                    Pixel::TRANSPARENT
                }
            );
        }
    }
}

#[test]
fn preedit_that_hides_the_caret_still_exposes_a_candidate_anchor() {
    let mut fonts = FontEngine::new();
    let mut painter = EditorPainter::new(&mut fonts);
    let mut field = TextField::new(TextOptions::default(), String::from("A")).unwrap();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 160,
        bottom: 50,
    };
    field.preedit("中文", None);
    let layout = painter
        .layout(&mut fonts, &field, bounds, Theme::default(), 1.)
        .unwrap();
    assert!(layout.caret.is_none());
    assert!(layout.anchor(bounds).is_some());
    assert_eq!(field.editor().text(), "A");
}

#[test]
fn password_masks_unicode_selection_and_preedit_before_shaping() {
    let mut fonts = FontEngine::new();
    let mut painter = EditorPainter::new(&mut fonts);
    let phrase = "e\u{301}界🦀";
    let mut field = TextField::password(40, phrase.into()).unwrap();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 220,
        bottom: 54,
    };
    field
        .apply(Edit::Select(Selection {
            anchor: 3,
            caret: 6,
        }))
        .unwrap();
    for scale in [1., 1.25, 2.] {
        let layout = painter
            .layout(&mut fonts, &field, bounds, Theme::default(), scale)
            .unwrap();
        assert_eq!(layout.text.projected(), "***");
        assert_eq!(layout.mask_offsets, &[0, 3, 6, 10]);
        assert_eq!(layout.selection, ByteRange { start: 1, end: 2 });
        assert_eq!(layout.motion(6, TextMotion::End), Some(10));
        assert_eq!(layout.motion(6, TextMotion::Home), Some(0));
    }
    field.preedit("中文", Some((3, 6)));
    let layout = painter
        .layout(&mut fonts, &field, bounds, Theme::default(), 1.)
        .unwrap();
    assert_eq!(layout.text.projected(), "****");
    assert_eq!(layout.mark, ByteRange { start: 1, end: 3 });
    assert!(layout.anchor(bounds).is_some());
    assert!(matches!(
        field.editor().context(field.session.unwrap(), 128),
        Err(TextError::ContextUnavailable)
    ));
    field.commit("◎");
    assert_eq!(field.editor().text(), "e\u{301}◎🦀");
    assert!(!field.apply(Edit::Undo).unwrap());
}

#[cfg(feature = "desktop-services")]
#[test]
fn password_never_exports_clipboard_text_but_accepts_paste() {
    use crate::text::{ClipboardAction, TextClipboard};
    struct Fixture;
    impl TextClipboard for Fixture {
        type Error = std::convert::Infallible;
        fn read_text(&mut self) -> Result<Option<String>, Self::Error> {
            Ok(Some("replacement".into()))
        }
        fn write_text(&mut self, _: &str) -> Result<(), Self::Error> {
            panic!("password attempted to write clipboard")
        }
    }
    let mut field = TextField::password(32, "original".into()).unwrap();
    field
        .apply(Edit::Select(Selection {
            anchor: 0,
            caret: 8,
        }))
        .unwrap();
    assert!(
        !field
            .clipboard(ClipboardAction::Copy, &mut Fixture)
            .unwrap()
    );
    assert!(!field.clipboard(ClipboardAction::Cut, &mut Fixture).unwrap());
    assert_eq!(field.editor().text(), "original");
    assert!(
        field
            .clipboard(ClipboardAction::Paste, &mut Fixture)
            .unwrap()
    );
    assert_eq!(field.editor().text(), "replacement");
}
