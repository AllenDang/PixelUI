use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize, StripAxis},
    scene::NodeSpec,
    text::TextOptions,
    widgets::{TextField, Theme, Widget},
};

fn fixture() -> (NativeWidgetFrame, [NodeId; 2]) {
    fixture_with_password(false)
}

fn fixture_with_password(password: bool) -> (NativeWidgetFrame, [NodeId; 2]) {
    let plain = || TextField::new(TextOptions::default(), String::new()).unwrap();
    fixture_with_fields([
        plain(),
        if password {
            TextField::password(64, "private".into()).unwrap()
        } else {
            plain()
        },
    ])
}

fn fixture_with_fields(fields: [TextField; 2]) -> (NativeWidgetFrame, [NodeId; 2]) {
    let extent = ExtentPx {
        width: 200,
        height: 100,
    };
    let mut scene = Scene::new(extent.bounds().unwrap()).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    let nodes = fields.map(|field| {
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds: extent.bounds().unwrap(),
                visible: true,
                focusable: true,
                hit_testable: true,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap();
        widgets
            .bind(&scene, node, Widget::TextField(Box::new(field)))
            .unwrap();
        node
    });
    let leaves = nodes.map(|node| LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 200,
            height: 38,
        },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: 3,
        children: &leaves,
    })
    .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "fixture".into(),
                width: 200,
                height: 100,
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    (frame, nodes)
}

fn tab(frame: &mut NativeWidgetFrame) {
    frame
        .input(
            Input::Key {
                key: Key::Tab(FocusDirection::Forward),
                phase: Phase::Pressed,
            },
            false,
        )
        .unwrap();
}

fn submit(frame: &mut NativeWidgetFrame) -> Vec<u32> {
    let mut captured = Vec::new();
    frame
        .submit(None, |_, words, _| {
            captured.extend_from_slice(words);
            Ok(())
        })
        .unwrap();
    captured
}

#[test]
fn nested_editor_spends_wheel_delta_before_its_scroll_area() {
    use crate::{scene::PointPx, text::TextMode, widgets::ScrollArea};
    let extent = ExtentPx {
        width: 140,
        height: 100,
    };
    let bounds = extent.bounds().unwrap();
    let mut scene = Scene::new(bounds).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    let mut add = |parent, focusable| {
        scene
            .insert(NodeSpec {
                parent,
                bounds,
                visible: true,
                focusable,
                hit_testable: true,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap()
    };
    let area = add(None, true);
    let clip = add(Some(area), false);
    let text = add(Some(clip), true);
    let below = add(Some(clip), false);
    let leaves = [(text, 64), (below, 200)].map(|(node, height)| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width: 200, height },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &leaves,
        gap: 0,
    })
    .unwrap();
    widgets
        .bind(
            &scene,
            area,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    let field = TextField::new(
        TextOptions {
            mode: TextMode::MultiLine,
            ..TextOptions::default()
        },
        "line\n".repeat(20),
    )
    .unwrap();
    widgets
        .bind(&scene, text, Widget::TextField(Box::new(field)))
        .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "nested editor".into(),
                width: 140,
                height: 100,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame.model.scene.set_focus(Some(text)).unwrap();
    frame
        .edit(Edit::Select(crate::text::Selection {
            caret: 0,
            anchor: 0,
        }))
        .unwrap();
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 25, y: 22 },
            },
            false,
        )
        .unwrap();
    let before = submit(&mut frame);
    let initial = frame.model.scene.widget_bounds(text).unwrap();
    frame
        .input(
            Input::Scroll {
                delta_x_px: 0,
                delta_y_px: 8,
            },
            false,
        )
        .unwrap();
    assert_ne!(submit(&mut frame), before, "the text must scroll");
    assert_eq!(
        frame.model.scene.widget_bounds(text),
        Some(initial),
        "the parent must not also scroll"
    );
    frame
        .input(
            Input::Scroll {
                delta_x_px: 11,
                delta_y_px: 0,
            },
            false,
        )
        .unwrap();
    submit(&mut frame);
    assert_eq!(
        frame.model.scene.widget_bounds(text).unwrap().left,
        initial.left - 11
    );
    frame
        .input(
            Input::Scroll {
                delta_x_px: 0,
                delta_y_px: i32::MAX,
            },
            false,
        )
        .unwrap();
    submit(&mut frame);
    assert!(
        frame.model.scene.widget_bounds(text).unwrap().top < initial.top,
        "the parent must receive the clamped vertical remainder"
    );
}

#[test]
fn passive_release_does_not_erase_the_pressed_table_row_event() {
    use crate::widgets::{ColumnKey, RowKey, TableColumn, TableModel, TableRow, TableView};
    let extent = ExtentPx {
        width: 160,
        height: 100,
    };
    let bounds = extent.bounds().unwrap();
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            visible: true,
            focusable: true,
            hit_testable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let model = TableModel::new(
        vec![TableColumn {
            key: ColumnKey(1),
            label: "Name".into(),
            width: 100,
            min_width: 40,
            max_width: 140,
        }],
        vec![TableRow {
            key: RowKey(7),
            cells: vec!["First".into()],
        }],
    )
    .unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(
            &scene,
            node,
            Widget::Table(Box::new(TableView::new(model, 23).unwrap())),
        )
        .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "Table release fixture".into(),
                width: extent.width,
                height: extent.height,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 20, y: 35 },
            },
            false,
        )
        .unwrap();
    let input = |phase| Input::PointerButton {
        button: crate::input::PointerButton::Primary,
        phase,
    };
    frame.input(input(Phase::Pressed), false).unwrap();
    let selected = |pending: &Option<WidgetMessage>| matches!(pending, Some(WidgetMessage::TableSelected { node: table, row: RowKey(7) }) if *table == node);
    assert!(
        selected(&frame.widgets.pending),
        "press did not select the row"
    );

    // A Wayland queue may process both edges before the app callback runs.
    frame.input(input(Phase::Released), false).unwrap();
    assert!(
        selected(&frame.widgets.pending.take()),
        "release erased the queued selection"
    );
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 21, y: 35 },
            },
            false,
        )
        .unwrap();
    assert!(frame.widgets.pending.is_none());
}

#[test]
fn production_widget_pixels_only_present_damage_and_retry_a_failed_commit_frame() {
    let (mut frame, _) = fixture();
    tab(&mut frame);
    let before = submit(&mut frame);
    assert_eq!(before.len(), 20_000);
    assert!(
        submit(&mut frame).is_empty(),
        "idle scene submitted a frame"
    );
    assert!(frame.commit("café"));
    let mut failed = None;
    let result = frame.submit(None, |_, pixels, damage| {
        assert_ne!(pixels, before);
        failed = Some((pixels.to_vec(), damage));
        Err(std::io::Error::other("rejected native submit").into())
    });
    assert!(matches!(result, Err(SceneAppError::Surface(_))));
    let (pixels, damage) = failed.unwrap();
    frame
        .submit(None, |_, words, area| {
            assert_eq!(words, pixels);
            assert_eq!(area, damage);
            Ok(())
        })
        .unwrap();
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(submit(&mut frame), before);
}

#[test]
fn clipped_expose_is_a_noop_and_a_failed_submit_cannot_age_a_resized_surface() {
    let (mut frame, _) = fixture();
    assert!(!submit(&mut frame).is_empty());
    let clipped = RectPx {
        left: -4,
        top: -4,
        right: -1,
        bottom: -1,
    };
    frame
        .submit(Some(clipped), |_, _, _| {
            panic!("fully clipped expose presented")
        })
        .unwrap();
    assert!(frame.pending_damage.is_none());

    let small = RectPx {
        left: 1,
        top: 2,
        right: 5,
        bottom: 7,
    };
    let result = frame.submit(Some(small), |_, _, area| {
        assert_eq!(area, small);
        Err(std::io::Error::other("not committed").into())
    });
    assert!(matches!(result, Err(SceneAppError::Surface(_))));
    assert_eq!(frame.pending_damage, Some(small));

    let resized = ExtentPx {
        width: 181,
        height: 91,
    };
    frame.resize(resized, 1.).unwrap();
    frame
        .submit(None, |extent, words, area| {
            assert_eq!(extent, resized);
            assert_eq!(area, resized.bounds().unwrap());
            assert_eq!(words.len(), 181 * 91);
            Ok(())
        })
        .unwrap();
    assert!(submit(&mut frame).is_empty());
}

#[test]
fn repeated_translucent_expose_matches_a_fresh_full_frame() {
    let extent = ExtentPx {
        width: 23,
        height: 19,
    };
    let viewport = extent.bounds().unwrap();
    let patch = RectPx {
        left: 6,
        top: 3,
        right: 16,
        bottom: 13,
    };
    let foreground = RectPx {
        left: 0,
        top: 9,
        right: 20,
        bottom: 16,
    };
    let mut scene = Scene::new(viewport).unwrap();
    for (bounds, fill) in [
        (
            viewport,
            Rgba {
                red: 51,
                green: 150,
                blue: 83,
                alpha: 133,
            },
        ),
        (
            foreground,
            Rgba {
                red: 218,
                green: 48,
                blue: 110,
                alpha: 81,
            },
        ),
    ] {
        scene
            .insert(NodeSpec {
                parent: None,
                bounds,
                visible: true,
                focusable: false,
                hit_testable: false,
                fill,
            })
            .unwrap();
    }
    let theme = Theme::default();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "translucent".into(),
                width: extent.width,
                height: extent.height,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets: Widgets::new(theme).unwrap(),
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    let full = submit(&mut frame);
    assert_ne!(full[0], full[11 * extent.width as usize]);
    for _ in 0..3 {
        frame
            .submit(Some(patch), |size, words, area| {
                assert_eq!(size, extent);
                assert_eq!(area, patch);
                assert_eq!(words, full);
                Ok(())
            })
            .unwrap();
    }
    assert!(submit(&mut frame).is_empty());
}

#[test]
fn focus_switch_cancels_retained_mark_and_moves_the_original_caret_anchor() {
    let (mut frame, [first, second]) = fixture();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    let (_, normal) = frame.candidate_anchor().unwrap();
    assert_eq!(normal, 1.);
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(frame.editor().unwrap().display().marked, "ni");
    assert!(frame.editor().unwrap().text().is_empty());
    let before = frame.candidate_anchor().unwrap().0;
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(second));
    assert!(frame.candidate_anchor().unwrap().0.top > before.top);
    let original = frame.widgets.widgets.text_editor(first).unwrap();
    assert!(original.text().is_empty() && original.display().marked.is_empty());
    assert!(frame.commit("你好"));
    frame
        .resize(
            ExtentPx {
                width: 400,
                height: 200,
            },
            2.,
        )
        .unwrap();
    let (anchor, scale) = frame.candidate_anchor().unwrap();
    assert_eq!(scale, 2.);
    assert!(anchor.top > before.top * 2);
    assert_eq!(frame.editor().unwrap().text(), "你好");
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(frame.candidate_anchor().is_none());
    assert!(!frame.commit("must not reach an unfocused field"));
}

#[test]
fn native_resize_that_clips_the_editor_retires_its_active_mark() {
    let (mut frame, [first, _]) = fixture();
    frame.model.layout = None;
    frame
        .model
        .scene
        .set_bounds(
            first,
            RectPx {
                left: 80,
                top: 0,
                right: 120,
                bottom: 29,
            },
        )
        .unwrap();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame.preedit("ni", Some((2, 2)));
    frame
        .resize(
            ExtentPx {
                width: 60,
                height: 100,
            },
            1.,
        )
        .unwrap();
    assert_eq!(frame.text_node(), None);
    assert_eq!(
        frame
            .widgets
            .widgets
            .text_editor(first)
            .unwrap()
            .display()
            .marked,
        ""
    );
    frame
        .resize(
            ExtentPx {
                width: 200,
                height: 100,
            },
            1.,
        )
        .unwrap();
    tab(&mut frame);
    assert!(frame.edit(Edit::Insert("new")).unwrap());
    frame.preedit("hao", Some((3, 3)));
    assert!(frame.commit("好"));
    assert_eq!(frame.editor().unwrap().text(), "new好");
}

#[cfg(target_os = "linux")]
#[test]
fn private_text_focus_never_assigns_the_native_ime_but_accepts_local_keys() {
    let (mut frame, [ordinary, password]) = fixture_with_password(true);
    assert!(!frame.private_text_focus());
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(ordinary));
    assert!(!frame.private_text_focus());
    tab(&mut frame);
    assert!(frame.private_text_focus());
    assert_eq!(frame.text_node(), None);
    assert!(!frame.commit("native IME is not the owner"));
    assert!(frame.type_character('界'));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private界"
    );
    assert!(frame.local_text_navigation(Key::Backspace, false, false));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    let command = |letter, shift| crate::input::Shortcut::new(letter, shift).unwrap();
    assert!(frame.local_text_command(command('a', false)));
    assert!(frame.local_text_navigation(Key::Backspace, false, true));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
    // Passwords deliberately keep no undo history.
    assert!(frame.local_text_command(command('z', false)));
    assert!(frame.local_text_command(command('z', true)));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(!frame.private_text_focus());
    assert!(!frame.type_character('x'));
    assert!(!frame.local_text_command(command('z', false)));
}

#[cfg(target_os = "linux")]
#[test]
fn ordinary_local_editor_keeps_undo_and_redo() {
    let (mut frame, _) = fixture();
    tab(&mut frame);
    assert!(frame.commit("前é"));
    let undo = |shift| crate::input::Shortcut::new('z', shift).unwrap();
    assert!(frame.local_text_command(undo(false)));
    assert_eq!(frame.editor().unwrap().text(), "");
    assert!(frame.local_text_command(undo(true)));
    assert_eq!(frame.editor().unwrap().text(), "前é");
}

#[cfg(all(target_os = "linux", feature = "desktop-services"))]
#[test]
fn password_shortcuts_allow_paste_without_exporting_selected_text() {
    use crate::text::TextClipboard;
    struct Clipboard;
    impl TextClipboard for Clipboard {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(Some("é前".into()))
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            panic!("private clipboard export reached the service")
        }
    }
    let (mut frame, [_, password]) = fixture_with_password(true);
    frame.handler = Some(Box::new(|_, _, _, _| Ok(())));
    let mut host = NativeDesktopHost::default();
    tab(&mut frame);
    tab(&mut frame);
    assert!(frame.local_text_command(crate::input::Shortcut::new('a', false).unwrap()));
    for (letter, expected) in [('c', "private"), ('x', "private"), ('v', "é前")] {
        assert!(frame.local_text_command(crate::input::Shortcut::new(letter, false).unwrap()));
        assert!(
            host.dispatch_x11(&mut frame, None, &mut Clipboard, |_| unreachable!())
                .unwrap()
                .is_none()
        );
        assert_eq!(
            frame.widgets.widgets.text_editor(password).unwrap().text(),
            expected
        );
        assert_eq!(frame.text_node(), None);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_surrounding_uses_the_retained_document_and_one_versioned_undo() {
    use crate::text::{ByteRange, Selection, TextError, VersionedRange};
    let (mut frame, [first, second]) = fixture_with_password(true);
    tab(&mut frame);
    assert!(frame.commit("Aé前"));
    let surrounding = frame.ime_surrounding(5).unwrap();
    assert_eq!((surrounding.base, surrounding.text), (1, "é前"));
    let prior = VersionedRange {
        revision: surrounding.revision,
        range: ByteRange { start: 3, end: 6 },
    };
    // Querying surrounding content must not open a composition and block input.
    assert!(frame.local_text_navigation(Key::Left, true, false));
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 6,
            caret: 3
        }
    );
    assert!(matches!(
        frame.commit_surrounding(first, "界", prior),
        Err(TextError::StaleRevision)
    ));
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    let live = VersionedRange {
        revision: frame.ime_surrounding(5).unwrap().revision,
        ..prior
    };
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(frame.ime_surrounding(5).unwrap().text, "é前");
    let split = VersionedRange {
        range: ByteRange { start: 2, end: 6 },
        ..live
    };
    assert!(matches!(
        frame.commit_surrounding(first, "界", split),
        Err(TextError::InvalidByteRange { .. })
    ));
    assert_eq!(frame.editor().unwrap().display().marked, "ni");
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    assert!(frame.commit_surrounding(first, "界", live).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "Aé界");
    assert!(frame.editor().unwrap().display().marked.is_empty());
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "Aé前");
    tab(&mut frame);
    assert!(frame.ime_surrounding(4000).is_none());
    assert!(matches!(
        frame.commit_surrounding(second, "x", live),
        Err(TextError::StaleSession)
    ));
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "private"
    );
    assert!(frame.local_text_navigation(Key::Backspace, false, false));
    assert!(frame.ime_surrounding(4000).is_none());
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "privat"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn wayland_line_edges_keep_selection_direction_and_preserve_preedit() {
    use crate::text::Selection;
    let (mut frame, _) = fixture_with_password(false);
    tab(&mut frame);
    assert!(frame.commit("Aé前"));
    frame.local_text_line_edge(false, true);
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 6,
            caret: 0
        }
    );
    frame.local_text_line_edge(true, false);
    let end = Selection {
        anchor: 6,
        caret: 6,
    };
    assert_eq!(frame.editor().unwrap().selection(), end);
    frame.preedit("ni", Some((2, 2)));
    frame.local_text_line_edge(false, false);
    let editor = frame.editor().unwrap();
    assert_eq!(editor.selection(), end);
    assert_eq!(editor.display().marked, "ni");
}

#[cfg(feature = "accessibility")]
#[test]
fn ax_focus_moves_the_real_caret_and_keeps_sensitive_text_out_of_snapshot() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, Role, TreeId};
    let (mut frame, [first, second]) = fixture_with_password(true);
    tab(&mut frame);
    frame.preedit("ni", Some((2, 2)));
    assert_eq!(
        frame.accessibility_tree().unwrap().focus,
        AxId(first.a11y_number())
    );
    frame.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: AxId(second.a11y_number()),
        data: None,
    });
    assert!(frame.text_node().is_none());
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(first)
            .unwrap()
            .display()
            .marked
            .is_empty()
    );
    assert!(!frame.commit("engine"));
    assert!(frame.type_character('x'));
    assert_eq!(
        frame.widgets.widgets.text_editor(second).unwrap().text(),
        "privatex"
    );
    let tree = frame.accessibility_tree().unwrap();
    assert_eq!(tree.focus, AxId(second.a11y_number()));
    let (_, node) = tree.nodes.iter().find(|(id, _)| *id == tree.focus).unwrap();
    assert_eq!(node.role(), Role::PasswordInput);
    assert!(!node.value().unwrap_or_default().contains("private"));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert_eq!(frame.accessibility_tree().unwrap().focus, AxId(0));
}

#[cfg(feature = "accessibility")]
#[test]
fn background_ax_focus_supersedes_remembered_focus_on_the_next_activation() {
    use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
    let (mut frame, [first, second]) = fixture_with_password(false);
    let (mut other, [other_node, _]) = fixture_with_password(false);
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    tab(&mut other);
    assert_eq!(other.text_node(), Some(other_node));
    frame.accessibility_action(ActionRequest {
        action: Action::Focus,
        target_tree: TreeId::ROOT,
        target_node: AxId(second.a11y_number()),
        data: None,
    });
    assert_eq!(frame.accessibility_tree().unwrap().focus, AxId(0));
    assert_eq!(frame.text_node(), None);
    assert_eq!(other.text_node(), Some(other_node));
    other
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    assert_eq!(
        frame.accessibility_tree().unwrap().focus,
        AxId(second.a11y_number())
    );
    assert_eq!(frame.text_node(), Some(second));
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_replacement_queries_and_undo_share_the_retained_field() {
    use crate::text::Utf16Range;
    let (mut frame, [first, _]) = fixture_with_password(true);
    tab(&mut frame);
    assert!(frame.appkit_insert("前【橋】後😀", None).unwrap());
    let middle = Utf16Range {
        location: 2,
        length: 1,
    };
    assert!(frame.appkit_mark("箸", None, Some(middle)).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【橋】後😀");
    assert_eq!(frame.appkit_snapshot().unwrap().text, "前【箸】後😀");
    assert_eq!(frame.appkit_substring(middle).unwrap().0, "箸");
    assert!(
        frame
            .appkit_substring(Utf16Range {
                location: 6,
                length: 1
            })
            .is_none()
    );
    assert!(frame.appkit_insert("箸", Some(middle)).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【箸】後😀");
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(frame.editor().unwrap().text(), "前【橋】後😀");
    frame.appkit_mark("kana", None, Some(middle)).unwrap();
    tab(&mut frame);
    assert_eq!(
        frame
            .widgets
            .widgets
            .text_editor(first)
            .unwrap()
            .display()
            .marked,
        ""
    );
    assert!(frame.appkit_snapshot().is_none());
    assert!(!frame.appkit_insert("late", None).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_candidate_queries_use_projected_layout_and_hide_passwords() {
    use crate::text::Utf16Range;
    let range = |location, length| Utf16Range { location, length };
    let (mut frame, _) = fixture_with_password(true);
    assert!(frame.appkit_first_rect(Some(range(0, 0))).is_none());
    tab(&mut frame);
    assert!(frame.appkit_insert("A😀Z", None).unwrap());
    assert!(frame.appkit_mark("界", None, Some(range(1, 2))).unwrap());
    let (glyph, _, actual) = frame.appkit_first_rect(Some(range(1, 1))).unwrap();
    assert_eq!(actual, Some(range(1, 1)));
    assert!(glyph.right > glyph.left);
    let (caret, _, actual) = frame.appkit_first_rect(Some(range(0, 0))).unwrap();
    assert_eq!(actual, Some(range(0, 0)));
    assert_eq!(caret.left, caret.right);
    assert!(caret.left < glyph.right);
    assert_eq!(caret.top, glyph.top);
    assert!(
        frame
            .appkit_first_rect(Some(range(1, usize::MAX)))
            .is_none()
    );
    assert!(frame.appkit_cancel());
    assert!(frame.appkit_first_rect(Some(range(2, 1))).is_none());
    assert!(frame.appkit_first_rect(None).is_some());
    tab(&mut frame);
    assert!(frame.appkit_first_rect(Some(range(0, 0))).is_none());
    assert!(frame.appkit_first_rect(None).is_none());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_context_opt_out_can_anchor_but_cannot_report_a_document_range() {
    use crate::text::Utf16Range;
    let field = TextField::new(
        TextOptions {
            allow_context: false,
            ..TextOptions::default()
        },
        "foreground".into(),
    )
    .unwrap();
    let (mut frame, _) =
        fixture_with_fields([field, TextField::password(64, "private".into()).unwrap()]);
    tab(&mut frame);
    let (anchor, scale) = frame.candidate_anchor().unwrap();
    assert_eq!(
        frame.appkit_first_rect(Some(Utf16Range {
            location: 0,
            length: 3
        })),
        Some((anchor, scale, None))
    );
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_ax_replacement_is_one_committed_edit_and_keeps_private_fields_read_only() {
    use accesskit::{Action, ActionData, ActionRequest, NodeId as AxId, TreeId};
    let (mut frame, [first, password]) = fixture_with_password(true);
    tab(&mut frame);
    let request = |target: NodeId, value: &str| ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: AxId(target.a11y_number()),
        data: Some(ActionData::Value(value.into())),
    };
    let first_id = AxId(first.a11y_number());
    let secret_id = AxId(password.a11y_number());
    let tree = frame.accessibility_tree().unwrap();
    let node = &tree.nodes.iter().find(|(id, _)| *id == first_id).unwrap().1;
    assert!(node.supports_action(Action::SetValue));
    assert!(
        node.children().is_empty(),
        "no text range geometry is advertised"
    );
    let secret = &tree
        .nodes
        .iter()
        .find(|(id, _)| *id == secret_id)
        .unwrap()
        .1;
    assert!(!secret.supports_action(Action::SetValue));
    assert_ne!(secret.value(), Some("private"));
    frame.widgets.pending = None;
    frame.accessibility_action(request(password, "must not replace"));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    assert!(frame.widgets.pending.is_none());

    assert!(frame.appkit_mark("未確定😀", None, None).unwrap());
    let tree = frame.accessibility_tree().unwrap();
    let composing = &tree.nodes.iter().find(|(id, _)| *id == first_id).unwrap().1;
    assert!(composing.is_read_only());
    assert!(!composing.supports_action(Action::SetValue));
    assert_eq!(composing.value(), Some(""));
    frame.accessibility_action(request(first, "must not interrupt composition"));
    assert_eq!(frame.editor().unwrap().display().marked, "未確定😀");
    assert!(frame.widgets.pending.is_none());
    assert!(frame.appkit_cancel());

    let oversized = "x".repeat(TextOptions::default().max_document_bytes + 1);
    frame.accessibility_action(request(first, &oversized));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.widgets.pending.is_none());

    frame.accessibility_action(request(first, "前橋 東京 😀"));
    let editor = frame.editor().unwrap();
    assert_eq!(editor.text(), "前橋 東京 😀");
    let revision = editor.revision();
    assert!(
        matches!(frame.widgets.pending.take(), Some(WidgetMessage::TextChanged { node, revision: observed }) if node == first && observed == revision)
    );
    frame.accessibility_action(request(first, "前橋 東京 😀"));
    assert!(frame.widgets.pending.is_none());
    assert!(frame.edit(Edit::Undo).unwrap());
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(!frame.edit(Edit::Undo).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_editor_keys_preserve_graphemes_selection_and_active_transactions() {
    use crate::{input::Shortcut, text::Selection};
    let (mut frame, [first, second]) = fixture();
    let command = |letter, shift| Key::Command(Shortcut::new(letter, shift).unwrap());
    tab(&mut frame);
    assert!(frame.appkit_insert("Aé👩‍💻", None).unwrap());
    assert!(frame.appkit_editor_key(Key::Left, true, false));
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 14,
            caret: 3
        }
    );
    assert!(frame.appkit_editor_key(Key::Backspace, false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    assert!(frame.appkit_editor_key(command('z', false), false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé👩‍💻");
    assert!(frame.appkit_editor_key(command('z', true), false, false));
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    frame.local_text_line_edge(false, true);
    assert_eq!(
        frame.editor().unwrap().selection(),
        Selection {
            anchor: 3,
            caret: 0
        }
    );
    frame.appkit_mark("", None, None).unwrap();
    assert!(frame.appkit_editor_key(Key::Delete, false, false));
    assert!(
        frame.appkit_cancel(),
        "an empty visible mark can still own a session"
    );
    assert!(!frame.appkit_cancel());
    assert_eq!(frame.editor().unwrap().text(), "Aé");
    assert!(!frame.appkit_editor_key(Key::Tab(FocusDirection::Forward), false, false));
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(second));
    frame
        .input(Input::WindowFocused { focused: false }, false)
        .unwrap();
    assert!(!frame.appkit_editor_key(Key::Backspace, false, false));
    assert_eq!(
        frame.widgets.widgets.text_editor(first).unwrap().text(),
        "Aé"
    );
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_return_and_escape_keep_search_and_multiline_semantics_separate() {
    let (mut frame, [search, _]) = fixture_with_fields([
        TextField::search(64, "東京".into()).unwrap(),
        TextField::new(
            TextOptions {
                mode: crate::text::TextMode::MultiLine,
                ..TextOptions::default()
            },
            "one".into(),
        )
        .unwrap(),
    ]);
    tab(&mut frame);
    assert!(frame.appkit_editor_key(Key::Enter, false, true));
    assert!(frame.widgets.pending.is_none());
    assert!(frame.appkit_editor_key(Key::Enter, false, false));
    assert!(
        matches!(frame.widgets.pending.take(), Some(WidgetMessage::SearchSubmitted { node }) if node == search)
    );
    assert_eq!(frame.editor().unwrap().text(), "東京");
    assert!(frame.appkit_editor_key(Key::Escape, false, true));
    assert_eq!(frame.editor().unwrap().text(), "東京");
    assert!(frame.appkit_editor_key(Key::Escape, false, false));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(!frame.appkit_editor_key(Key::Escape, false, false));
    tab(&mut frame);
    assert!(frame.appkit_editor_key(Key::Enter, false, false));
    assert!(frame.editor().unwrap().text().contains('\n'));
    assert!(!matches!(
        frame.widgets.pending,
        Some(WidgetMessage::SearchSubmitted { .. })
    ));
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_clipboard_uses_the_desktop_service_and_drops_a_stale_window_request() {
    use crate::{input::Shortcut, text::TextClipboard};
    #[derive(Default)]
    struct Clip(Option<String>);
    impl TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(self.0.clone())
        }
        fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
            self.0 = Some(text.into());
            Ok(())
        }
    }
    let (mut frame, [_, password]) = fixture_with_password(true);
    let mut host = NativeDesktopHost::default();
    let mut clip = Clip::default();
    frame.handler = Some(Box::new(|_, _, _, _| Ok(())));
    let command = |letter| Key::Command(Shortcut::new(letter, false).unwrap());
    tab(&mut frame);
    assert!(frame.appkit_insert("前橋後 😀", None).unwrap());
    assert!(frame.appkit_editor_key(command('a'), false, false));
    assert!(frame.appkit_editor_key(command('x'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(clip.0.as_deref(), Some("前橋後 😀"));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.appkit_editor_key(command('v'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(frame.editor().unwrap().text(), "前橋後 😀");
    assert!(frame.appkit_editor_key(command('z'), false, false));
    assert!(frame.editor().unwrap().text().is_empty());
    assert!(frame.appkit_editor_key(command('v'), false, false));
    for focused in [false, true] {
        frame
            .input(Input::WindowFocused { focused }, false)
            .unwrap();
    }
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert!(frame.editor().unwrap().text().is_empty());
    tab(&mut frame);
    assert!(frame.appkit_editor_key(command('a'), false, false));
    assert!(frame.appkit_editor_key(command('x'), false, false));
    host.dispatch_appkit(&mut frame, None, &mut clip).unwrap();
    assert_eq!(clip.0.as_deref(), Some("前橋後 😀"));
    assert_eq!(
        frame.widgets.widgets.text_editor(password).unwrap().text(),
        "private"
    );
    assert!(frame.appkit_snapshot().is_none());
    assert!(frame.appkit_editor_key(Key::Backspace, false, false));
    assert!(
        frame
            .widgets
            .widgets
            .text_editor(password)
            .unwrap()
            .text()
            .is_empty()
    );
}

#[cfg(all(target_os = "linux", feature = "desktop-services"))]
#[test]
fn linux_scoped_chooser_is_one_shot_and_preserves_its_frame_and_capabilities() {
    use crate::text::TextClipboard;
    use std::{cell::Cell, path::PathBuf, rc::Rc};

    struct Clip;
    impl TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }

    for (x11, with_clipboard, restores_focus) in [
        (true, true, true),
        (false, true, true),
        (false, false, false),
    ] {
        let (mut frame, _) = fixture();
        let mut host = NativeDesktopHost::default();
        let calls = Rc::new(Cell::new(0));
        let seen = calls.clone();
        let id = DialogId(9);
        let dialog = || FileDialog::Open {
            title: "Choose 東京".into(),
        };
        let selected = PathBuf::from("/tmp/前橋😀.txt");
        let expected = selected.clone();
        frame.handler = Some(Box::new(move |event, _, _, access| {
            assert_eq!(access.capabilities().text_clipboard, with_clipboard);
            assert_eq!(access.capabilities().file_drop, with_clipboard);
            match event {
                DesktopEvent::File(FileEvent::Dropped(path)) => {
                    assert_eq!(path, PathBuf::from("/tmp/서울.txt"));
                    assert_eq!(seen.replace(1), 0);
                    access.request_file(id, dialog())?;
                }
                DesktopEvent::DialogComplete { id: actual, choice } => {
                    assert_eq!(actual, id);
                    assert_eq!(choice, FileChoice::Selected(expected.clone()));
                    assert_eq!(seen.replace(2), 1);
                    assert!(matches!(
                        access.request_file(id, dialog()),
                        Err(DesktopError::DialogPending)
                    ));
                }
                _ => unreachable!(),
            }
            Ok(())
        }));
        let choose = move |request| {
            assert_eq!(request, dialog());
            (FileChoice::Selected(selected), restores_focus)
        };
        let file = Some(FileEvent::Dropped(PathBuf::from("/tmp/서울.txt")));
        let mut clip = Clip;
        let child = if x11 {
            host.dispatch_x11(&mut frame, file, &mut clip, choose)
        } else {
            let selection =
                with_clipboard.then_some(&mut clip as &mut dyn TextClipboard<Error = DesktopError>);
            host.dispatch_wayland(&mut frame, file, selection, choose)
        };
        assert!(child.unwrap().is_none());
        assert_eq!(calls.get(), 2);
        assert_eq!(frame.input.focused(), restores_focus);
        assert!(frame.handler.is_some());
        assert!(
            host.dispatch_wayland(&mut frame, None, None, |_| panic!(
                "chooser requested again"
            ))
            .unwrap()
            .is_none()
        );
    }
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn appkit_batch_expires_the_native_context_even_when_original_focus_returns() {
    struct Clip;
    impl crate::text::TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }
    let (mut frame, [first, second]) = fixture();
    tab(&mut frame);
    assert_eq!(frame.text_node(), Some(first));
    frame.preedit("ni", None);
    let epoch = frame.appkit_text_epoch().unwrap();
    let mut next = [second, first].into_iter();
    frame.handler = Some(Box::new(move |event, scene, _, _| {
        assert!(matches!(event, DesktopEvent::File(FileEvent::Dropped(_))));
        scene.set_focus(next.next()).unwrap();
        Ok(())
    }));
    let mut host = NativeDesktopHost::default();
    for path in ["/first", "/second"] {
        host.dispatch_appkit(&mut frame, Some(FileEvent::Dropped(path.into())), &mut Clip)
            .unwrap();
    }
    assert_eq!(frame.text_node(), Some(first));
    assert_ne!(frame.appkit_text_epoch(), Some(epoch));
    assert!(frame.editor().unwrap().display().marked.is_empty());
    assert!(frame.edit(Edit::Insert("fresh")).unwrap());
}

#[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
#[test]
fn sheet_result_is_returned_once_to_the_initiating_callback() {
    use crate::text::TextClipboard;
    use std::{cell::Cell, path::PathBuf, rc::Rc};
    struct Clip;
    impl TextClipboard for Clip {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }
    let mut clipboard = Clip;
    let (mut frame, _) = fixture();
    let (mut other, _) = fixture();
    let mut host = NativeDesktopHost::default();
    let seen = Rc::new(Cell::new(0_u8));
    let received = seen.clone();
    let id = DialogId(17);
    let dialog = || FileDialog::Open {
        title: "Select Unicode file".to_owned(),
    };
    frame.handler = Some(Box::new(move |event, _, _, access| {
        assert!(access.capabilities().file_drop);
        match event {
            DesktopEvent::File(FileEvent::Dropped(path)) => {
                assert_eq!(path, PathBuf::from("/tmp/前橋後.txt"));
                access.request_file(id, dialog())?;
            }
            DesktopEvent::DialogComplete { id: actual, choice } => {
                assert_eq!(id, actual);
                assert_eq!(
                    choice,
                    FileChoice::Selected(PathBuf::from("/tmp/東京😀.txt"))
                );
                assert!(matches!(
                    access.request_file(id, dialog()),
                    Err(DesktopError::DialogPending)
                ));
                received.set(received.get() + 1);
            }
            _ => unreachable!(),
        }
        Ok(())
    }));
    let drop = FileEvent::Dropped(PathBuf::from("/tmp/前橋後.txt"));
    let outcome = host
        .dispatch_appkit(&mut frame, Some(drop), &mut clipboard)
        .unwrap();
    assert_eq!(outcome.sheet, Some((id, dialog())));
    assert!(outcome.window.is_none());
    assert_eq!(seen.get(), 0);
    assert!(
        host.dispatch_appkit(&mut other, None, &mut clipboard)
            .unwrap()
            .sheet
            .is_none()
    );
    host.complete_appkit(
        &mut frame,
        id,
        FileChoice::Selected(PathBuf::from("/tmp/東京😀.txt")),
        &mut clipboard,
    )
    .unwrap();
    assert!(
        host.dispatch_appkit(&mut frame, None, &mut clipboard)
            .unwrap()
            .sheet
            .is_none()
    );
    assert_eq!(seen.get(), 1);
}

#[cfg(any(
    all(target_os = "macos", feature = "macos-native-shell-experiment"),
    all(target_os = "linux", feature = "desktop-services")
))]
mod initial_window_set {
    use super::*;
    use crate::text::TextClipboard;
    use std::{cell::RefCell, path::Path, rc::Rc};

    fn window(title: &str, width: u32) -> WidgetWindow {
        let view = SceneWindow {
            options: WindowOptions {
                title: title.into(),
                width,
                height: 40,
            },
            scene: Scene::new(RectPx {
                left: 0,
                top: 0,
                right: 80,
                bottom: 40,
            })
            .unwrap(),
            layout: None,
            background: Theme::default().workspace,
        };
        WidgetWindow {
            view,
            widgets: Widgets::new(Theme::default()).unwrap(),
        }
    }

    #[test]
    fn empty_and_late_invalid_initial_windows_fail_preflight() {
        assert!(matches!(
            NativeDesktopHost::initial_windows(Vec::new(), Box::new(|_, _, _, _| Ok(()))),
            Err(SceneAppError::NoWindows),
        ));
        assert!(matches!(
            NativeDesktopHost::initial_windows(
                vec![window("first", 80), window("second", 0)],
                Box::new(|_, _, _, _| Ok(())),
            ),
            Err(SceneAppError::WindowSizeZero { index: 1 }),
        ));
    }

    #[test]
    fn initial_widget_validation_has_the_same_precedence_as_the_ordinary_runner() {
        let mut bad = window("invalid binding", 80);
        let rect = RectPx {
            left: 0,
            top: 0,
            right: 30,
            bottom: 20,
        };
        let node = bad
            .view
            .scene
            .insert(NodeSpec {
                parent: None,
                bounds: rect,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
                visible: true,
                focusable: false,
                hit_testable: false,
            })
            .unwrap();
        bad.widgets
            .bind(
                &bad.view.scene,
                node,
                Widget::Label {
                    text: "test".into(),
                },
            )
            .unwrap();
        bad.view.scene.remove(node).unwrap();
        assert!(matches!(
            NativeDesktopHost::initial_windows(
                vec![window("invalid size", 0), bad],
                Box::new(|_, _, _, _| Ok(())),
            ),
            Err(SceneAppError::Widget(WidgetError::UnknownNode { node: actual })) if actual == node,
        ));
    }

    struct Clipboard;
    impl TextClipboard for Clipboard {
        type Error = DesktopError;

        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            Ok(None)
        }

        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            Ok(())
        }
    }

    #[test]
    fn initial_windows_share_one_callback_while_opened_children_remain_scoped() {
        let events = Rc::new(RefCell::new(Vec::new()));
        let root_events = events.clone();
        let (mut host, mut frames) = NativeDesktopHost::initial_windows(
            vec![window("first", 80), window("second", 80)],
            Box::new(move |event, _, _, access| {
                let mut events = root_events.borrow_mut();
                match event {
                    DesktopEvent::File(FileEvent::Dropped(path)) if path == Path::new("/first") => {
                        assert!(events.is_empty());
                        events.push("first");
                    }
                    DesktopEvent::File(FileEvent::Dropped(path))
                        if path == Path::new("/second") =>
                    {
                        assert_eq!(*events, ["first"]);
                        events.push("second");
                        access.request_file(
                            DialogId(4),
                            FileDialog::Open {
                                title: "Select".into(),
                            },
                        )?;
                    }
                    DesktopEvent::DialogComplete {
                        id: DialogId(4),
                        choice: FileChoice::NoSelection,
                    } => {
                        assert_eq!(*events, ["first", "second"]);
                        events.push("cancel");
                        let child_events = root_events.clone();
                        access.open_window(window("child", 80), move |event, _, _, _| {
                            assert_eq!(
                                event,
                                DesktopEvent::File(FileEvent::Dropped("/child".into()))
                            );
                            child_events.borrow_mut().push("child");
                            Ok(())
                        })?;
                    }
                    _ => panic!("unexpected event in the shared handler: {event:?}"),
                }
                Ok(())
            }),
        )
        .unwrap();
        assert_eq!(frames.len(), 2);
        let mut first = frames.next().unwrap();
        let mut second = frames.next().unwrap();
        assert!(frames.next().is_none());
        assert_eq!(first.options().title, "first");
        assert_eq!(second.options().title, "second");
        let mut clipboard = Clipboard;
        let dropped = |path: &str| Some(FileEvent::Dropped(path.into()));
        #[cfg(target_os = "macos")]
        {
            let first_event = host
                .dispatch_appkit(&mut first, dropped("/first"), &mut clipboard)
                .unwrap();
            assert!(first_event.window.is_none() && first_event.sheet.is_none());
            drop(first);
            let second_event = host
                .dispatch_appkit(&mut second, dropped("/second"), &mut clipboard)
                .unwrap();
            assert!(second_event.window.is_none());
            let (sheet, _) = second_event.sheet.unwrap();
            let mut child = host
                .complete_appkit(&mut second, sheet, FileChoice::NoSelection, &mut clipboard)
                .unwrap()
                .unwrap();
            drop(second);
            let child_event = host
                .dispatch_appkit(&mut child, dropped("/child"), &mut clipboard)
                .unwrap();
            assert!(child_event.window.is_none() && child_event.sheet.is_none());
        }
        #[cfg(target_os = "linux")]
        {
            assert!(
                host.dispatch_x11(
                    &mut first,
                    dropped("/first"),
                    &mut clipboard,
                    |_| unreachable!()
                )
                .unwrap()
                .is_none()
            );
            drop(first);
            let mut child = host
                .dispatch_x11(&mut second, dropped("/second"), &mut clipboard, |request| {
                    assert!(matches!(request, FileDialog::Open { title } if title == "Select"));
                    (FileChoice::NoSelection, true)
                })
                .unwrap()
                .unwrap();
            drop(second);
            assert!(
                host.dispatch_wayland(&mut child, dropped("/child"), None, |_| unreachable!())
                    .unwrap()
                    .is_none()
            );
        }
        assert_eq!(*events.borrow(), ["first", "second", "cancel", "child"]);
    }
}
