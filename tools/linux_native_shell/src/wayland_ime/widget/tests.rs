use super::*;
use pixelui::{
    WindowOptions,
    desktop::{SceneWindow, WidgetWindow},
    input::{Input, Phase},
    raster::ExtentPx,
    scene::{FocusDirection, NodeSpec, RectPx, Rgba, Scene},
    text::TextOptions,
    widgets::{TextField, Theme, Widget, Widgets},
};
use std::os::unix::net::UnixStream;
use wayland_client::{
    Connection,
    protocol::{wl_compositor, wl_registry, wl_seat, wl_surface},
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_manager_v3;

struct Proxies;
wayland_client::delegate_noop!(Proxies: ignore wl_registry::WlRegistry);
wayland_client::delegate_noop!(Proxies: ignore wl_seat::WlSeat);
wayland_client::delegate_noop!(Proxies: ignore wl_compositor::WlCompositor);
wayland_client::delegate_noop!(Proxies: ignore wl_surface::WlSurface);
wayland_client::delegate_noop!(Proxies: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);
wayland_client::delegate_noop!(Proxies: ignore ZwpTextInputV3);

// Real proxy constructors on a private connection. Feed decoded protocol
// events into the same receiver the compositor queue calls, not into a copy
// of its ownership or serial logic. The peer FD just keeps the socket open.
fn native() -> (WidgetNative, [wl_surface::WlSurface; 2], UnixStream) {
    let (socket, peer) = UnixStream::pair().unwrap();
    let connection = Connection::from_socket(socket).unwrap();
    let queue = connection.new_event_queue::<Proxies>();
    let qh = queue.handle();
    let registry = connection.display().get_registry(&qh, ());
    let seat = registry.bind::<wl_seat::WlSeat, _, _>(1, 1, &qh, ());
    let compositor = registry.bind::<wl_compositor::WlCompositor, _, _>(2, 1, &qh, ());
    let manager =
        registry.bind::<zwp_text_input_manager_v3::ZwpTextInputManagerV3, _, _>(3, 1, &qh, ());
    let ime = WidgetNative::new(
        manager.get_text_input(&seat, &qh, ()),
        #[cfg(feature = "shell-fixtures")]
        false,
    );
    (
        ime,
        [
            compositor.create_surface(&qh, ()),
            compositor.create_surface(&qh, ()),
        ],
        peer,
    )
}

fn frame(values: [&str; 2]) -> NativeWidgetFrame {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 240,
        bottom: 80,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    for (index, value) in values.into_iter().enumerate() {
        let top = 40 * index as i32;
        let node = scene
            .insert(NodeSpec {
                parent: None,
                bounds: RectPx {
                    top,
                    bottom: top + 40,
                    ..bounds
                },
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
            .bind(
                &scene,
                node,
                Widget::TextField(Box::new(
                    TextField::new(TextOptions::default(), value.into()).unwrap(),
                )),
            )
            .unwrap();
    }
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "Text-input session fixture".into(),
                width: 240,
                height: 80,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame
        .resize(
            ExtentPx {
                width: 240,
                height: 80,
            },
            1.,
        )
        .unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    tab(&mut frame);
    frame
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

fn send(ime: &mut WidgetNative, id: usize, frame: &mut NativeWidgetFrame, event: Event) {
    ime.event(event, Some(id), Some(frame)).unwrap();
}

fn text(value: &str) -> Event {
    Event::CommitString {
        text: Some(value.into()),
    }
}

fn assert_document(frame: &NativeWidgetFrame, value: &str, mark: &str) {
    let editor = frame.editor().expect("a live ordinary editor");
    assert_eq!(editor.text(), value);
    assert_eq!(editor.display().marked, mark);
}

#[test]
fn a_reenable_drops_the_pending_batch_and_rejects_delayed_old_done() {
    let (mut ime, [surface, _], _peer) = native();
    let mut frame = frame(["search", "peer"]);
    // Exercise the real enable/disable path across u32 rollover as well.
    ime.serial = u32::MAX - 1;
    send(&mut ime, 3, &mut frame, Event::Enter { surface });
    let old = ime.enable_serial;
    assert_eq!(old, u32::MAX);
    send(
        &mut ime,
        3,
        &mut frame,
        Event::PreeditString {
            text: Some("ni".into()),
            cursor_begin: 2,
            cursor_end: 2,
        },
    );
    send(&mut ime, 3, &mut frame, Event::Done { serial: old });
    assert_document(&frame, "search", "ni");
    send(&mut ime, 3, &mut frame, text("pending before switch"));
    let latest_old = ime.serial;

    tab(&mut frame); // Change the actual editor, not just the serial.
    ime.refresh(3, &mut frame);
    let next = ime.enable_serial;
    assert_eq!(next, latest_old.wrapping_add(2)); // Disable old, enable new.
    assert!(next < old);
    send(&mut ime, 3, &mut frame, Event::Done { serial: next });
    assert_document(&frame, "peer", "");

    // Even a batch received after enabling the new field may carry the old
    // serial. Drain it without applying its mark or commit.
    send(
        &mut ime,
        3,
        &mut frame,
        Event::PreeditString {
            text: Some("old mark".into()),
            cursor_begin: 8,
            cursor_end: 8,
        },
    );
    send(&mut ime, 3, &mut frame, text("delayed after switch"));
    send(&mut ime, 3, &mut frame, Event::Done { serial: latest_old });
    assert_document(&frame, "peer", "");
    send(&mut ime, 3, &mut frame, Event::Done { serial: next });
    assert_document(&frame, "peer", "");
    send(&mut ime, 3, &mut frame, text("界"));
    send(&mut ime, 3, &mut frame, Event::Done { serial: next });
    assert_document(&frame, "peer界", "");
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_document(&frame, "peer", "");
    tab(&mut frame);
    assert_document(&frame, "search", "");
}

#[test]
fn retiring_the_previous_surface_cannot_remove_the_survivors_session() {
    let (mut ime, [surface_a, surface_b], _peer) = native();
    let (mut a, mut b) = (frame(["A", "A2"]), frame(["B", "B2"]));
    send(
        &mut ime,
        3,
        &mut a,
        Event::Enter {
            surface: surface_a.clone(),
        },
    );
    let old = ime.enable_serial;
    send(
        &mut ime,
        3,
        &mut a,
        Event::Leave {
            surface: surface_a.clone(),
        },
    );
    send(&mut ime, 4, &mut b, Event::Enter { surface: surface_b });
    let current = ime.enable_serial;
    send(&mut ime, 3, &mut a, Event::Leave { surface: surface_a });
    assert_eq!(ime.entered(), Some(4));
    send(&mut ime, 4, &mut b, text("old surface"));
    send(&mut ime, 4, &mut b, Event::Done { serial: old });
    assert_document(&a, "A", "");
    assert_document(&b, "B", "");
    send(&mut ime, 4, &mut b, text("前"));
    send(&mut ime, 4, &mut b, Event::Done { serial: current });
    assert_document(&b, "B前", "");
}
