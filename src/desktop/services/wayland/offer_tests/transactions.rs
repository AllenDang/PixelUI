use super::*;

fn transfer(
    connection: Connection,
    count: usize,
) -> (NativeWaylandTransfer, Vec<NativeWaylandSurface>) {
    let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
    let compositor: WlCompositor = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
    let surfaces: Vec<_> = (0..count)
        .map(|_| compositor.create_surface(&queue.handle(), ()))
        .collect();
    let mut transfer =
        NativeWaylandTransfer::from_globals(connection, &globals, queue, true).unwrap();
    let keys = surfaces
        .iter()
        .map(|surface| transfer.register_raw(surface_id(surface)).unwrap())
        .collect();
    let queue = transfer.queue.as_mut().unwrap();
    queue.roundtrip(&mut transfer.state).unwrap(); // bind the mirrored keyboard
    queue.roundtrip(&mut transfer.state).unwrap(); // pump one host batch
    (transfer, keys)
}

fn negotiate(peer: &mut Peer, count: usize) -> (u32, u32, u32, Vec<u32>, u32) {
    let registry = peer.globals();
    let compositor = peer.bind(registry);
    let surfaces = (0..count).map(|_| peer.request(compositor, 0)[0]).collect();
    let manager = peer.bind(registry);
    let seat = peer.bind(registry);
    let device = peer.request(manager, 1)[0];
    let sync = peer.request(1, 0)[0];
    let mut batch = Vec::new();
    event(
        &mut batch,
        seat,
        wl_seat::EVT_CAPABILITIES_OPCODE,
        &bytes(&[2]),
    );
    complete(&mut batch, sync);
    peer.socket.write_all(&batch).unwrap();
    let keyboard = peer.request(seat, 1)[0];
    let sync = peer.request(1, 0)[0];
    (manager, device, keyboard, surfaces, sync)
}

fn input(out: &mut Vec<u8>, device: u32, keyboard: u32, surface: u32, offer: u32, serial: u32) {
    announce(out, device, offer, TEXT[0]);
    event(
        out,
        device,
        wl_data_device::EVT_SELECTION_OPCODE,
        &bytes(&[offer]),
    );
    event(
        out,
        keyboard,
        wl_keyboard::EVT_ENTER_OPCODE,
        &bytes(&[serial - 1, surface, 0]),
    );
    event(
        out,
        keyboard,
        wl_keyboard::EVT_KEY_OPCODE,
        &bytes(&[serial, 0, 47, 1]),
    );
}

#[test]
fn ordinary_guest_batch_rejects_a_retired_offer_and_reads_the_later_live_one() {
    let (connection, peer) = peer(|mut peer| {
        let (_, device, keyboard, surfaces, sync) = negotiate(&mut peer, 2);
        let mut batch = Vec::new();
        input(&mut batch, device, keyboard, surfaces[0], FIRST, 11);
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_LEAVE_OPCODE,
            &bytes(&[12, surfaces[0]]),
        );
        input(&mut batch, device, keyboard, surfaces[1], SECOND, 14);
        complete(&mut batch, sync);
        peer.socket.write_all(&batch).unwrap();
        peer.request(FIRST, 2); // retired, never received from this object
        peer.receive(SECOND, TEXT[0], "new 서울 😀".as_bytes());
    });
    let (mut transfer, keys) = transfer(connection, 2);
    let old = transfer
        .state
        .order
        .take(keys[0], Trigger::Key(47, true))
        .unwrap();
    let new = transfer
        .state
        .order
        .take(keys[1], Trigger::Key(47, true))
        .unwrap();
    assert_eq!((old.serial, new.serial), (11, 14));
    assert!(matches!(
        transfer.read(keys[0], Some(old)),
        Err(DesktopError::ClipboardUnavailable)
    ));
    assert_eq!(
        transfer.read(keys[1], Some(new)).unwrap().as_deref(),
        Some("new 서울 😀")
    );
    peer.join().unwrap();
}

#[test]
fn ordinary_selection_receipt_requires_matching_echo_not_just_a_sync_fence() {
    for (serve, accepted) in [
        (serve_rejected as fn(Peer), false),
        (serve_accepted, true),
        (serve_lost_focus, false),
    ] {
        let (connection, peer) = peer(serve);
        let (mut transfer, keys) = transfer(connection, 1);
        let stamp = transfer
            .state
            .order
            .take(keys[0], Trigger::Key(47, true))
            .unwrap();
        let queue = transfer.queue.as_ref().unwrap().handle();
        let receipt = transfer
            .write(keys[0], Some(stamp), "剪切", &queue)
            .unwrap();
        assert_eq!(receipt.confirmed(), None);
        while receipt.confirmed().is_none() {
            transfer
                .queue
                .as_mut()
                .unwrap()
                .blocking_dispatch(&mut transfer.state)
                .unwrap();
        }
        assert_eq!(receipt.confirmed(), Some(accepted));
        transfer.connection.flush().unwrap();
        drop(transfer);
        peer.join().unwrap();
    }
}

fn serve_rejected(peer: Peer) {
    serve_write(peer, false, false);
}
fn serve_accepted(peer: Peer) {
    serve_write(peer, true, false);
}
fn serve_lost_focus(peer: Peer) {
    serve_write(peer, true, true);
}
fn serve_write(mut peer: Peer, accept: bool, lose_focus: bool) {
    let (manager, device, keyboard, surfaces, sync) = negotiate(&mut peer, 1);
    let mut batch = Vec::new();
    input(&mut batch, device, keyboard, surfaces[0], FIRST, 11);
    complete(&mut batch, sync);
    peer.socket.write_all(&batch).unwrap();
    let source = peer.request(manager, 0)[0];
    for _ in TEXT {
        peer.request(source, 0);
    }
    let stamp = bytes(&peer.request(source, 0));
    assert_eq!(peer.request(device, 1), [source, 11]);
    let fence = peer.request(1, 0)[0];
    let mut ack = Vec::new();
    if accept {
        announce(&mut ack, device, SECOND, TEXT[0]);
        event(&mut ack, SECOND, wl_data_offer::EVT_OFFER_OPCODE, &stamp);
        event(
            &mut ack,
            device,
            wl_data_device::EVT_SELECTION_OPCODE,
            &bytes(&[SECOND]),
        );
    }
    if lose_focus {
        event(
            &mut ack,
            keyboard,
            wl_keyboard::EVT_LEAVE_OPCODE,
            &bytes(&[12, surfaces[0]]),
        );
    }
    complete(&mut ack, fence);
    peer.socket.write_all(&ack).unwrap();
    if accept {
        peer.request(FIRST, 2);
    }
    // Keep the connection live until the client observes the acknowledgement.
    let mut byte = [0];
    let _ = std::io::Read::read(&mut peer.socket, &mut byte);
}

#[test]
fn rejected_publications_settle_independently_without_dropping_the_confirmed_source() {
    let (connection, peer) = peer(|mut peer| {
        let (manager, device, keyboard, surfaces, sync) = negotiate(&mut peer, 1);
        let mut batch = Vec::new();
        input(&mut batch, device, keyboard, surfaces[0], FIRST, 11);
        complete(&mut batch, sync);
        peer.socket.write_all(&batch).unwrap();
        let (ack, mime) = publication(&mut peer, manager, device);
        let mut selected = Vec::new();
        announce(&mut selected, device, SECOND, TEXT[0]);
        event(
            &mut selected,
            SECOND,
            wl_data_offer::EVT_OFFER_OPCODE,
            &mime,
        );
        event(
            &mut selected,
            device,
            wl_data_device::EVT_SELECTION_OPCODE,
            &bytes(&[SECOND]),
        );
        complete(&mut selected, ack);
        peer.socket.write_all(&selected).unwrap();
        peer.request(FIRST, 2);
        let (b, _) = publication(&mut peer, manager, device);
        let (c, _) = publication(&mut peer, manager, device);
        let mut rejected = Vec::new();
        complete(&mut rejected, b);
        complete(&mut rejected, c);
        peer.socket.write_all(&rejected).unwrap();
        let mut byte = [0];
        let _ = std::io::Read::read(&mut peer.socket, &mut byte);
    });
    let (mut transfer, keys) = transfer(connection, 1);
    let handle = transfer.queue.as_ref().unwrap().handle();
    let a = transfer.write(keys[0], None, "原选区", &handle).unwrap();
    dispatch_until(&mut transfer, &[&a]);
    assert_eq!(a.confirmed(), Some(true));
    let proxy = transfer.state.seats[0]
        .owner
        .as_ref()
        .unwrap()
        .source
        .inner()
        .clone();
    // Flush the retired offer before the next publication requests.
    transfer.connection.flush().unwrap();
    let b = transfer.write(keys[0], None, "拒绝 B", &handle).unwrap();
    let c = transfer.write(keys[0], None, "拒绝 C", &handle).unwrap();
    assert!(matches!(
        transfer.write(keys[0], None, "overflow", &handle),
        Err(DesktopError::ClipboardTransfer)
    ));
    dispatch_until(&mut transfer, &[&b, &c]);
    assert_eq!((b.confirmed(), c.confirmed()), (Some(false), Some(false)));
    let (read, write) = rustix::pipe::pipe().unwrap();
    transfer
        .state
        .send_clipboard(&proxy, TEXT[0], std::fs::File::from(write));
    let received = super::super::transfer::read(std::fs::File::from(read), 100).unwrap();
    assert_eq!(received, "原选区".as_bytes());
    drop(transfer);
    peer.join().unwrap();
}

fn publication(peer: &mut Peer, manager: u32, device: u32) -> (u32, Vec<u8>) {
    let source = peer.request(manager, 0)[0];
    for _ in TEXT {
        peer.request(source, 0);
    }
    let mime = bytes(&peer.request(source, 0));
    assert_eq!(peer.request(device, 1), [source, 11]);
    (peer.request(1, 0)[0], mime)
}

fn dispatch_until(transfer: &mut NativeWaylandTransfer, receipts: &[&ClipboardWrite]) {
    while receipts.iter().any(|receipt| receipt.confirmed().is_none()) {
        transfer
            .queue
            .as_mut()
            .unwrap()
            .blocking_dispatch(&mut transfer.state)
            .unwrap();
    }
}

#[cfg(feature = "text-widgets")]
#[test]
fn confirmed_cut_rechecks_the_initiating_seat_and_source_before_deleting() {
    use crate::{
        desktop::{Capabilities, DesktopAccess, SceneWindow, WidgetWindow, widget_panel},
        scene::{NodeSpec, RectPx, Rgba, Scene},
        text::{Edit, Selection, TextClipboard, TextOptions},
        widgets::{TextField, Theme, Widget, Widgets},
    };

    struct Sink(Option<ClipboardWrite>);
    impl TextClipboard for Sink {
        type Error = DesktopError;
        fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
            unreachable!()
        }
        fn write_text(&mut self, _: &str) -> Result<(), DesktopError> {
            unreachable!()
        }
        fn publish_text(&mut self, text: &str) -> Result<ClipboardWrite, DesktopError> {
            assert_eq!(text, "剪切");
            Ok(self.0.take().unwrap())
        }
    }

    for change in [
        AfterAck::None,
        AfterAck::Leave,
        AfterAck::Return,
        AfterAck::Cancel,
        AfterAck::Clear,
        AfterAck::Reregister,
    ] {
        let (connection, peer) = peer(move |peer| acknowledge_then(peer, change));
        let (mut transfer, keys) = transfer(connection, 1);
        let surface = keys[0];
        let stamp = transfer
            .state
            .order
            .take(surface, Trigger::Key(47, true))
            .unwrap();
        assert_eq!(stamp.seat, 2, "the cut was initiated on the first seat");
        let handle = transfer.queue.as_ref().unwrap().handle();
        let receipt = transfer
            .write(surface, Some(stamp), "剪切", &handle)
            .unwrap();
        let bounds = RectPx {
            left: 0,
            top: 0,
            right: 100,
            bottom: 30,
        };
        let mut scene = Scene::new(bounds).unwrap();
        let field = scene
            .insert(NodeSpec {
                parent: None,
                bounds,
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
            .unwrap();
        let mut widgets = Widgets::new(Theme::default()).unwrap();
        widgets
            .bind_managed(
                &scene,
                field,
                Widget::TextField(Box::new(
                    TextField::new(TextOptions::default(), "剪切".into()).unwrap(),
                )),
            )
            .unwrap();
        let mut panel = widget_panel(WidgetWindow {
            view: SceneWindow {
                options: Default::default(),
                scene,
                layout: None,
                background: Theme::default().workspace,
            },
            widgets,
        })
        .unwrap();
        let scene = &mut panel.model.scene;
        let state = panel.widgets.as_mut().unwrap();
        scene.set_focus(Some(field)).unwrap();
        state
            .widgets
            .edit_text(
                scene,
                field,
                Edit::Select(Selection {
                    anchor: 0,
                    caret: "剪切".len(),
                }),
            )
            .unwrap();
        let revision = state.widgets.text_editor(field).unwrap().revision();
        let focus_version = scene.focus_version();
        let mut sink = Sink(Some(receipt));
        let mut access = DesktopAccess {
            capabilities: Capabilities {
                text_clipboard: true,
                file_drop: false,
                file_dialog_options: false,
            },
            clipboard: Some(&mut sink),
            dialog: None,
            new_window: None,
            screen_color: Default::default(),
            can_request: true,
        };
        state.begin_clipboard_cut(scene, field, &mut access);
        assert!(!state.ready_clipboard_cut());
        while !state.ready_clipboard_cut() {
            transfer
                .queue
                .as_mut()
                .unwrap()
                .blocking_dispatch(&mut transfer.state)
                .unwrap();
        }
        assert_eq!(state.widgets.text_editor(field).unwrap().text(), "剪切");
        // Process the rest of the protocol batch without an artificial
        // Focused(false): the other seat still holds the same window.
        transfer
            .queue
            .as_mut()
            .unwrap()
            .roundtrip(&mut transfer.state)
            .unwrap();
        assert_eq!(
            transfer
                .state
                .seat_index(4)
                .and_then(|i| transfer.state.seats[i].key_focus),
            Some(surface.raw)
        );
        let current = if matches!(change, AfterAck::Reregister) {
            transfer.unregister(surface);
            transfer.register_raw(surface.raw).unwrap()
        } else {
            surface
        };
        let expected = matches!(change, AfterAck::None);
        state.finish_clipboard_cut_checked(scene, |receipt| {
            assert_eq!(
                receipt.confirmed(),
                Some(true),
                "publication is a historical fact: {change:?}"
            );
            transfer.state.allows_cut(current, receipt)
        });
        assert!(
            !state.ready_clipboard_cut(),
            "the result is consumed even when denied"
        );
        assert_eq!(scene.focus_version(), focus_version);
        let editor = state.widgets.text_editor(field).unwrap();
        assert_eq!(
            editor.text(),
            if expected { "" } else { "剪切" },
            "{change:?}"
        );
        assert_eq!(editor.revision() != revision, expected, "{change:?}");
        if expected {
            state.widgets.edit_text(scene, field, Edit::Undo).unwrap();
            assert_eq!(state.widgets.text_editor(field).unwrap().text(), "剪切");
        }
        drop(transfer);
        peer.join().unwrap();
    }
}

#[cfg(feature = "text-widgets")]
#[derive(Clone, Copy, Debug)]
enum AfterAck {
    None,
    Leave,
    Return,
    Cancel,
    Clear,
    Reregister,
}

#[cfg(feature = "text-widgets")]
fn acknowledge_then(mut peer: Peer, change: AfterAck) {
    let registry = peer.globals_with_seats(true);
    let compositor = peer.bind(registry);
    let surface = peer.request(compositor, 0)[0];
    let manager = peer.bind(registry);
    let a = peer.bind(registry);
    let device = peer.request(manager, 1)[0];
    let b = peer.bind(registry);
    peer.request(manager, 1);
    let sync = peer.request(1, 0)[0];
    for seat in [a, b] {
        event(
            &mut peer.socket,
            seat,
            wl_seat::EVT_CAPABILITIES_OPCODE,
            &bytes(&[2]),
        );
    }
    complete(&mut peer.socket, sync);
    let kb_a = peer.request(a, 1)[0];
    let kb_b = peer.request(b, 1)[0];
    let sync = peer.request(1, 0)[0];
    let mut batch = Vec::new();
    event(
        &mut batch,
        kb_b,
        wl_keyboard::EVT_ENTER_OPCODE,
        &bytes(&[8, surface, 0]),
    );
    input(&mut batch, device, kb_a, surface, FIRST, 11);
    complete(&mut batch, sync);
    peer.socket.write_all(&batch).unwrap();

    let source = peer.request(manager, 0)[0];
    for _ in TEXT {
        peer.request(source, 0);
    }
    let mime = bytes(&peer.request(source, 0));
    assert_eq!(peer.request(device, 1), [source, 11]);
    let fence = peer.request(1, 0)[0];
    let mut ack = Vec::new();
    announce(&mut ack, device, SECOND, TEXT[0]);
    event(&mut ack, SECOND, wl_data_offer::EVT_OFFER_OPCODE, &mime);
    event(
        &mut ack,
        device,
        wl_data_device::EVT_SELECTION_OPCODE,
        &bytes(&[SECOND]),
    );
    complete(&mut ack, fence);
    peer.socket.write_all(&ack).unwrap();
    peer.request(FIRST, 2);
    let sync = peer.request(1, 0)[0];
    let mut later = Vec::new();
    match change {
        AfterAck::Leave | AfterAck::Return => {
            event(
                &mut later,
                kb_a,
                wl_keyboard::EVT_LEAVE_OPCODE,
                &bytes(&[12, surface]),
            );
            if matches!(change, AfterAck::Return) {
                event(
                    &mut later,
                    kb_a,
                    wl_keyboard::EVT_ENTER_OPCODE,
                    &bytes(&[13, surface, 0]),
                );
            }
        }
        AfterAck::Cancel => event(
            &mut later,
            source,
            wl_data_source::EVT_CANCELLED_OPCODE,
            &[],
        ),
        AfterAck::Clear => event(
            &mut later,
            device,
            wl_data_device::EVT_SELECTION_OPCODE,
            &bytes(&[0]),
        ),
        AfterAck::None | AfterAck::Reregister => (),
    }
    complete(&mut later, sync);
    peer.socket.write_all(&later).unwrap();
    let mut byte = [0];
    let _ = std::io::Read::read(&mut peer.socket, &mut byte);
}

#[test]
fn ordinary_pointer_button_is_not_published_until_its_frame() {
    let (connection, peer) = peer(|mut peer| {
        let registry = peer.globals();
        let compositor = peer.bind(registry);
        let surface = peer.request(compositor, 0)[0];
        let device_manager = peer.bind(registry);
        let seat = peer.bind(registry);
        let device = peer.request(device_manager, 1)[0];
        let sync = peer.request(1, 0)[0];
        event(
            &mut peer.socket,
            seat,
            wl_seat::EVT_CAPABILITIES_OPCODE,
            &bytes(&[3]),
        );
        complete(&mut peer.socket, sync);
        let keyboard = peer.request(seat, 1)[0];
        let pointer = peer.request(seat, 0)[0];
        let sync = peer.request(1, 0)[0];
        let mut batch = Vec::new();
        input(&mut batch, device, keyboard, surface, FIRST, 11);
        event(
            &mut batch,
            pointer,
            wl_pointer::EVT_ENTER_OPCODE,
            &bytes(&[12, surface, 0, 0]),
        );
        event(
            &mut batch,
            pointer,
            wl_pointer::EVT_BUTTON_OPCODE,
            &bytes(&[13, 0, 0x110, 1]),
        );
        complete(&mut batch, sync);
        peer.socket.write_all(&batch).unwrap();
        let sync = peer.request(1, 0)[0];
        event(&mut peer.socket, pointer, wl_pointer::EVT_FRAME_OPCODE, &[]);
        complete(&mut peer.socket, sync);
        let mut byte = [0];
        let _ = std::io::Read::read(&mut peer.socket, &mut byte);
    });
    let (mut transfer, keys) = transfer(connection, 1);
    assert_eq!(transfer.state.seats[0].button_frame.len(), 1);
    // A second button event is not yet available to the ordinary host.
    assert!(
        transfer
            .state
            .order
            .take(keys[0], Trigger::Key(47, true))
            .is_some()
    );
    let left = Trigger::Button(winit::event::MouseButton::Left, true);
    assert!(transfer.state.order.take(keys[0], left).is_none());
    transfer.state.order.reset();
    transfer
        .queue
        .as_mut()
        .unwrap()
        .roundtrip(&mut transfer.state)
        .unwrap();
    assert!(transfer.state.seats[0].button_frame.is_empty());
    assert_eq!(transfer.state.order.take(keys[0], left).unwrap().serial, 13);
    drop(transfer);
    peer.join().unwrap();
}
