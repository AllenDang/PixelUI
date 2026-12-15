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
    for (serve, accepted) in [(serve_rejected as fn(Peer), false), (serve_accepted, true)] {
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
    serve_write(peer, false);
}
fn serve_accepted(peer: Peer) {
    serve_write(peer, true);
}
fn serve_write(mut peer: Peer, accept: bool) {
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
    complete(&mut ack, fence);
    peer.socket.write_all(&ack).unwrap();
    if accept {
        peer.request(FIRST, 2);
    }
    // Keep the connection live until the client observes the acknowledgement.
    let mut byte = [0];
    let _ = std::io::Read::read(&mut peer.socket, &mut byte);
}
