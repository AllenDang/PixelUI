use super::*;
use crate::{
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    scene::{NodeId, NodeSpec},
    widgets::{DialogOutcome, Theme, Widget},
};
use std::{cell::RefCell, rc::Rc};

mod capture;

fn panel(title: &str) -> (Panel, NodeId) {
    let theme = Theme::default();
    let bounds = ExtentPx {
        width: 200,
        height: 100,
    }
    .bounds()
    .unwrap();
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            visible: true,
            hit_testable: true,
            focusable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind_managed(
            &scene,
            node,
            Widget::Control {
                id: ControlId(1),
                label: title.into(),
                skin: None,
                spec: ControlSpec {
                    kind: ControlKind::Button(ButtonStyle::Primary),
                    enabled: true,
                },
            },
        )
        .unwrap();
    let panel = widget_panel(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: title.into(),
                ..Default::default()
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    (panel, node)
}

#[test]
fn custom_business_event_reaches_the_owning_window_without_forcing_damage() {
    use crate::widgets::{CustomEvent, CustomInput, CustomPaint, CustomResponse, CustomWidget};

    struct Endpoint(u8);
    impl CustomWidget for Endpoint {
        fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
        fn event(&mut self, event: CustomEvent) -> CustomResponse {
            if matches!(
                event,
                CustomEvent::Input(CustomInput {
                    input: Input::Key {
                        key: Key::Enter,
                        phase: Phase::Pressed
                    },
                    ..
                })
            ) {
                self.0 += 1;
                CustomResponse::Emit {
                    code: 42,
                    changed: false,
                }
            } else {
                CustomResponse::Ignored
            }
        }
    }
    let (mut panel, anchor) = panel("Custom event");
    let scene = &mut panel.model.scene;
    let custom = scene.insert(scene.widget_spec(anchor).unwrap()).unwrap();
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .bind_custom(scene, custom, Endpoint(0))
        .unwrap();
    let send = |panel: &mut Panel, input| panel.apply_input(input).unwrap();
    send(&mut panel, Input::WindowFocused { focused: true });
    panel.model.scene.set_focus(Some(custom)).unwrap();
    let _ = panel.model.scene.take_damage();
    let press = |phase| Input::Key {
        key: Key::Enter,
        phase,
    };
    send(&mut panel, press(Phase::Pressed));
    send(&mut panel, press(Phase::Released));
    assert!(!panel.model.scene.has_damage());
    let mut callback = move |event, scene: &mut Scene, widgets: &mut Widgets| {
        assert_eq!(
            event,
            WidgetMessage::Custom {
                node: custom,
                code: 42
            }
        );
        assert_eq!(
            widgets.custom_widget::<Endpoint>(scene, custom).unwrap().0,
            1
        );
        Ok(())
    };
    assert!(panel.dispatch_widget(&mut callback).unwrap());
    assert!(!panel.dispatch_widget(&mut callback).unwrap());
}

fn control(node: NodeId) -> WidgetMessage {
    WidgetMessage::Control(WidgetEvent {
        node,
        control: ControlId(1),
        change: ControlChange::Activated,
    })
}

#[test]
fn full_widget_callback_delivers_control_and_non_control_messages_once_to_the_local_model() {
    let (mut panel, node) = panel("Commands");
    let events = [
        control(node),
        WidgetMessage::SplitChanged {
            node,
            leading_basis_points: 6000,
        },
        WidgetMessage::DialogResolved {
            node,
            outcome: DialogOutcome::Cancelled,
        },
    ];
    let received = Rc::new(RefCell::new(Vec::new()));
    let out = received.clone();
    let mut callback = move |event, scene: &mut Scene, widgets: &mut Widgets| {
        assert!(scene.contains_node(node));
        assert!(widgets.control_handle(scene, ControlId(1)).is_some());
        out.borrow_mut().push(event);
        Ok(())
    };
    for event in events {
        panel.widgets.as_mut().unwrap().pending = Some(event);
        assert!(panel.dispatch_widget(&mut callback).unwrap());
        assert!(!panel.dispatch_widget(&mut callback).unwrap());
    }
    assert_eq!(*received.borrow(), events);
}

#[test]
fn legacy_widget_callback_only_delivers_controls_without_replays() {
    use crate::widgets::Texel;
    let (mut panel, node) = panel("Commands");
    let WidgetMessage::Control(expected) = control(node) else {
        unreachable!()
    };
    let events = [
        WidgetMessage::SplitChanged {
            node,
            leading_basis_points: 6000,
        },
        WidgetMessage::Control(expected),
        WidgetMessage::CanvasPicked {
            node,
            texel: Texel { x: 2, y: 4 },
        },
        WidgetMessage::DialogResolved {
            node,
            outcome: DialogOutcome::Cancelled,
        },
    ];
    let received = Rc::new(RefCell::new(Vec::new()));
    let out = received.clone();
    let mut callback = control_only(move |event| out.borrow_mut().push(event));
    for (message, count) in events.into_iter().zip([0, 1, 1, 1]) {
        panel.widgets.as_mut().unwrap().pending = Some(message);
        assert!(panel.dispatch_widget(&mut callback).unwrap());
        assert!(!panel.dispatch_widget(&mut callback).unwrap());
        assert_eq!(received.borrow().as_slice(), &([expected][..count]));
    }
}

#[test]
fn pointer_keyboard_and_accessible_canvas_picks_share_one_callback() {
    use crate::{
        raster::{Canvas, Pixel},
        widgets::{Image, PixelCanvas, Texel},
    };
    let (mut panel, _) = panel("Canvas");
    let bounds = panel.model.scene.widget_viewport();
    let rgba = |red, green, blue| Rgba {
        red,
        green,
        blue,
        alpha: 255,
    };
    let clip = panel
        .model
        .scene
        .insert(NodeSpec {
            parent: None,
            bounds: RectPx {
                right: 183,
                ..bounds
            },
            visible: true,
            hit_testable: false,
            focusable: false,
            fill: rgba(0, 0, 0),
        })
        .unwrap();
    let node = panel
        .model
        .scene
        .insert(NodeSpec {
            parent: Some(clip),
            bounds,
            visible: true,
            hit_testable: true,
            focusable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 2,
        },
        [
            rgba(255, 0, 0),
            rgba(0, 255, 0),
            rgba(0, 0, 255),
            rgba(255, 255, 0),
        ]
        .map(Pixel::from_straight)
        .to_vec(),
    )
    .unwrap();
    panel
        .widgets
        .as_mut()
        .unwrap()
        .widgets
        .bind_managed(
            &panel.model.scene,
            node,
            Widget::PixelCanvas(
                PixelCanvas::centered(image, 7)
                    .unwrap()
                    .with_scaled_initial_zoom(),
            ),
        )
        .unwrap();
    let send = |panel: &mut Panel, event| {
        window_input::dispatch_input(
            &mut panel.model.scene,
            &mut panel.input,
            panel.widgets.as_mut(),
            event,
            1.25,
            #[cfg(feature = "text-widgets")]
            false,
        )
        .unwrap()
    };
    send(&mut panel, Input::WindowFocused { focused: true });
    panel.model.scene.set_focus(Some(node)).unwrap();
    let extent = ExtentPx {
        width: 200,
        height: 100,
    };
    let mut pixels = vec![Pixel::TRANSPARENT; 20_000];
    let point = PointPx { x: 91, y: 50 };
    let offset = (point.y * 200 + point.x) as usize;
    for (scale, picked) in [(1., false), (1.25, true)] {
        let mut canvas = Canvas::new(&mut pixels, extent, 200).unwrap();
        presentation::paint_canvas(
            &mut panel.model.scene,
            &mut canvas,
            bounds,
            panel.widgets.as_mut().map(|state| (state, scale)),
        )
        .unwrap();
        assert_eq!(
            pixels[offset] == Pixel::from_straight(rgba(0, 0, 255)),
            picked
        );
    }
    let expected = WidgetMessage::CanvasPicked {
        node,
        texel: Texel { x: 0, y: 1 },
    };
    let seen = Rc::new(RefCell::new(Vec::new()));
    let out = seen.clone();
    let mut callback = move |message, _: &mut Scene, _: &mut Widgets| {
        out.borrow_mut().push(message);
        Ok(())
    };
    send(&mut panel, Input::PointerMoved { position: point });
    send(
        &mut panel,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Pressed,
        },
    );
    assert!(!panel.dispatch_widget(&mut callback).unwrap());
    send(
        &mut panel,
        Input::PointerButton {
            button: PointerButton::Primary,
            phase: Phase::Released,
        },
    );
    assert!(panel.dispatch_widget(&mut callback).unwrap());
    send(
        &mut panel,
        Input::Key {
            key: Key::Enter,
            phase: Phase::Pressed,
        },
    );
    assert!(panel.dispatch_widget(&mut callback).unwrap());
    send(
        &mut panel,
        Input::Key {
            key: Key::Enter,
            phase: Phase::Released,
        },
    );
    assert!(!panel.dispatch_widget(&mut callback).unwrap());
    #[cfg(feature = "accessibility")]
    {
        use accesskit::{Action, ActionRequest, NodeId as AxId, TreeId};
        let state = panel.widgets.as_mut().unwrap();
        let id = AxId(node.a11y_number());
        let tree = state
            .widgets
            .ax_project(&mut panel.model.scene, "Canvas", bounds, 1.25);
        assert!(tree.nodes.into_iter().any(|(actual, candidate)| actual == id && candidate.supports_action(Action::Click)));
        state.pending = state.widgets.ax_action(
            &mut panel.model.scene,
            ActionRequest {
                action: Action::Click,
                target_node: id,
                target_tree: TreeId::ROOT,
                data: None,
            },
            1.25,
        );
        assert!(panel.dispatch_widget(&mut callback).unwrap());
    }
    assert_eq!(
        *seen.borrow(),
        vec![expected; 2 + usize::from(cfg!(feature = "accessibility"))]
    );
    let mut view_changed = move |event, scene: &mut Scene, widgets: &mut Widgets| {
        assert_eq!(event, WidgetMessage::CanvasViewChanged { node });
        let Some(Widget::PixelCanvas(canvas)) = widgets.widget(scene, node) else {
            panic!("missing canvas");
        };
        assert_eq!(canvas.view(1.25).unwrap().offset.x, 8);
        Ok(())
    };
    send(
        &mut panel,
        Input::Key {
            key: Key::Right,
            phase: Phase::Pressed,
        },
    );
    assert!(panel.dispatch_widget(&mut view_changed).unwrap());
    send(
        &mut panel,
        Input::Key {
            key: Key::Right,
            phase: Phase::Released,
        },
    );
    assert!(!panel.dispatch_widget(&mut view_changed).unwrap());
}

#[cfg(feature = "desktop-services")]
#[test]
fn ordinary_chooser_returns_same_window_and_id_without_document_io_on_cancel() {
    use std::path::PathBuf;
    let (mut a, open) = panel("開く");
    let (mut b, save) = panel("保存");
    let id = DialogId(9);
    let open_request = FileDialog::Open {
        title: "選擇筆記".into(),
    };
    let save_request = FileDialog::Save {
        title: "保存筆記".into(),
        suggested_name: "新筆記-é.txt".into(),
    };
    let unicode = PathBuf::from("筆記/新筆記-é.txt");
    let seen = Rc::new(RefCell::new(Vec::new()));
    let io_requests = Rc::new(RefCell::new(Vec::new()));
    let mut callback = {
        let (seen, io_requests) = (seen.clone(), io_requests.clone());
        let (open_request, save_request) = (open_request.clone(), save_request.clone());
        move |event, scene: &mut Scene, widgets: &mut Widgets, access: &mut DesktopAccess<'_>| {
            let owner = if scene.contains_node(open) {
                open
            } else {
                save
            };
            assert!(scene.contains_node(owner));
            assert!(widgets.control_handle(scene, ControlId(1)).is_some());
            match event {
                DesktopEvent::Widget(WidgetMessage::Control(event)) => {
                    assert_eq!(event.node, owner);
                    let request = if owner == open {
                        &open_request
                    } else {
                        &save_request
                    };
                    access.request_file(id, request.clone())?;
                    assert!(matches!(
                        access.request_file(id, request.clone()),
                        Err(DesktopError::DialogPending)
                    ));
                }
                DesktopEvent::DialogComplete { id: actual, choice } => {
                    assert_eq!(actual, id);
                    assert!(matches!(
                        access.request_file(id, open_request.clone()),
                        Err(DesktopError::DialogPending)
                    ));
                    if let FileChoice::Selected(path) = &choice {
                        io_requests.borrow_mut().push((owner, path.clone()));
                    }
                    seen.borrow_mut().push((owner, choice));
                }
                DesktopEvent::File(FileEvent::Dropped(path)) => {
                    // Dropped may be the first and only event; display/retain the
                    // path without treating it as a command to open a document.
                    seen.borrow_mut().push((owner, FileChoice::Selected(path)));
                }
                _ => panic!("unexpected event"),
            }
            Ok(())
        }
    };
    let access = || DesktopAccess {
        capabilities: Capabilities {
            text_clipboard: false,
            file_drop: true,
            file_dialog_options: true,
        },
        clipboard: None,
        dialog: None,
        new_window: None,
        screen_color: Default::default(),
        can_request: true,
    };
    for (source, expected, choice) in [
        (open, &open_request, FileChoice::NoSelection),
        (save, &save_request, FileChoice::NoSelection),
        (save, &save_request, FileChoice::Selected(unicode.clone())),
    ] {
        let panel = if source == open { &mut a } else { &mut b };
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        panel.widgets.as_mut().unwrap().pending = Some(control(source));
        let mut access = access();
        assert!(
            panel
                .dispatch_desktop(&mut callback, &mut access, None)
                .unwrap()
        );
        let (id, request) = access.dialog.take().unwrap();
        panel
            .start_file_picker(id, request, |panel, id, request| {
                assert_eq!(&request, expected);
                assert!(
                    !panel.input.focused(),
                    "reset focus before starting the picker"
                );
                assert!(panel.model.scene.contains_node(source));
                chooser::FilePicker {
                    id,
                    future: Box::pin(std::future::ready(choice)),
                }
            })
            .unwrap();
        let (id, choice) = panel.poll_file_picker(std::task::Waker::noop()).unwrap();
        panel
            .apply_input(Input::WindowFocused { focused: true })
            .unwrap();
        assert!(
            panel
                .dispatch_desktop(
                    &mut callback,
                    &mut access,
                    Some(DesktopEvent::DialogComplete { id, choice })
                )
                .unwrap()
        );
        assert!(panel.input.focused());
        assert!(access.dialog.is_none());
        assert!(panel.poll_file_picker(std::task::Waker::noop()).is_none());
    }
    assert_eq!(
        *seen.borrow(),
        [
            (open, FileChoice::NoSelection),
            (save, FileChoice::NoSelection),
            (save, FileChoice::Selected(unicode.clone()))
        ]
    );
    assert_eq!(*io_requests.borrow(), [(save, unicode.clone())]);
    b.file_event = Some(FileEvent::Dropped(unicode.clone()));
    assert!(
        b.dispatch_desktop(&mut callback, &mut access(), None)
            .unwrap()
    );
    assert_eq!(
        seen.borrow().last(),
        Some(&(save, FileChoice::Selected(unicode.clone())))
    );
    assert_eq!(*io_requests.borrow(), [(save, unicode)]);
}

#[cfg(feature = "desktop-services")]
#[test]
fn a_late_drop_cannot_follow_a_closed_windows_slot_to_its_live_neighbor() {
    use crate::desktop::event_loop::live_window_index;
    use std::path::PathBuf;

    let (first, a) = panel("閉じる");
    let (second, b) = panel("残す");
    let [closing, remaining] = [WindowId::from(11), WindowId::from(12)];
    // Inject native identities and semantic drops. The ID lookup and
    // callback delivery are the ordinary runner's; no OS loop is started.
    let mut panels = vec![(Some(closing), first), (Some(remaining), second)];
    let route = |panels: &[(Option<WindowId>, Panel)], id| {
        live_window_index(panels.iter().map(|(identity, _)| *identity), id)
    };
    let received = Rc::new(RefCell::new(Vec::new()));
    let seen = received.clone();
    let mut callback =
        move |event, scene: &mut Scene, _: &mut Widgets, _: &mut DesktopAccess<'_>| {
            let owner = if scene.contains_node(a) {
                a
            } else {
                assert!(scene.contains_node(b));
                b
            };
            let DesktopEvent::File(FileEvent::Dropped(path)) = event else {
                panic!("unexpected event")
            };
            seen.borrow_mut().push((owner, path));
            Ok(())
        };
    let mut drop_on = |panels: &mut [(Option<WindowId>, Panel)], id, path: PathBuf| {
        let Some(index) = route(panels, id) else {
            return false;
        };
        let panel = &mut panels[index].1;
        panel.file_event = Some(FileEvent::Dropped(path));
        let mut access = DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: false,
                file_drop: true,
                file_dialog_options: true,
            },
            clipboard: None,
            dialog: None,
            new_window: None,
            screen_color: Default::default(),
            can_request: true,
        };
        panel
            .dispatch_desktop(&mut callback, &mut access, None)
            .unwrap()
    };
    let paths = ["第一-é.txt", "遅着-é.txt", "第二-é.txt"].map(PathBuf::from);
    assert!(drop_on(&mut panels, closing, paths[0].clone()));
    let closed = route(&panels, closing).unwrap();
    drop(panels.swap_remove(closed));
    assert_eq!(route(&panels, remaining), Some(closed));
    assert!(!drop_on(&mut panels, closing, paths[1].clone()));
    assert!(drop_on(&mut panels, remaining, paths[2].clone()));
    assert_eq!(
        *received.borrow(),
        [(a, paths[0].clone()), (b, paths[2].clone())]
    );
}

#[cfg(feature = "desktop-services")]
#[test]
fn a_pending_picker_does_not_gate_another_windows_events() {
    use std::{cell::Cell, task::Poll};
    let (mut a, _) = panel("Picker parent");
    let (mut b, button) = panel("Independent window");
    let ready = Rc::new(Cell::new(false));
    let future_ready = ready.clone();
    let id = DialogId(5);
    let paths = ["前橋.png", "東京.jpg"]
        .map(std::path::PathBuf::from)
        .to_vec();
    let selected = paths.clone();
    a.start_file_picker(
        id,
        FileDialog::Options {
            title: "Open images".into(),
            mode: FileDialogMode::OpenMultiple,
            initial_directory: None,
            filters: vec![],
        },
        |_, id, _| chooser::FilePicker {
            id,
            future: Box::pin(std::future::poll_fn(move |_| {
                if future_ready.get() {
                    Poll::Ready(FileChoice::SelectedFiles(selected.clone()))
                } else {
                    Poll::Pending
                }
            })),
        },
    )
    .unwrap();
    assert!(a.poll_file_picker(std::task::Waker::noop()).is_none());
    b.widgets.as_mut().unwrap().pending = Some(control(button));
    let mut access = DesktopAccess {
        capabilities: Capabilities {
            text_clipboard: false,
            file_drop: false,
            file_dialog_options: false,
        },
        clipboard: None,
        dialog: None,
        new_window: None,
        screen_color: Default::default(),
        can_request: true,
    };
    let mut callback =
        move |message, scene: &mut Scene, _: &mut Widgets, _: &mut DesktopAccess<'_>| {
            assert_eq!(message, DesktopEvent::Widget(control(button)));
            assert!(scene.contains_node(button));
            Ok(())
        };
    assert!(
        b.dispatch_desktop(&mut callback, &mut access, None)
            .unwrap()
    );
    assert!(a.poll_file_picker(std::task::Waker::noop()).is_none());
    ready.set(true);
    assert_eq!(
        a.poll_file_picker(std::task::Waker::noop()),
        Some((id, FileChoice::SelectedFiles(paths)))
    );
    assert!(a.poll_file_picker(std::task::Waker::noop()).is_none());
}
