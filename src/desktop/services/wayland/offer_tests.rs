//! Tiny core-protocol peers test transfer lifetimes without a compositor.
use super::*;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};
use std::{
    collections::VecDeque,
    io::{IoSliceMut, Write},
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::net::UnixStream},
    thread,
    time::Duration,
};
use wayland_client::protocol::{wl_compositor::WlCompositor, wl_registry};

mod transactions;

const FIRST: u32 = 0xff00_0000;
const SECOND: u32 = FIRST + 1;
const LOCAL_URI: &[u8] = b"file:///tmp/%E5%89%8D%E6%A9%8B.txt\r\n";

wayland_client::delegate_noop!(State: ignore WlCompositor);
wayland_client::delegate_noop!(State: ignore WlSurface);

#[test]
fn a_new_drag_cannot_destroy_a_completed_offer_waiting_for_delivery() {
    let (connection, peer) = peer(serve_overlapping_drop);
    let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
    let compositor: WlCompositor = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
    let surface = compositor.create_surface(&queue.handle(), ());
    let mut transfer =
        NativeWaylandTransfer::from_globals(connection, &globals, queue, false).unwrap();
    let key = transfer.register_raw(surface_id(&surface)).unwrap();
    transfer
        .queue
        .as_mut()
        .unwrap()
        .roundtrip(&mut transfer.state)
        .unwrap();

    let second = transfer
        .state
        .seat_mut(2)
        .unwrap()
        .drag
        .as_ref()
        .unwrap()
        .offer
        .0
        .id();
    assert_eq!(second.protocol_id(), SECOND);
    let [first]: [_; 1] = transfer
        .take_drops()
        .try_into()
        .ok()
        .expect("one decoded drop");
    assert_eq!(first.surface, key);
    assert_eq!(first.paths, [std::path::PathBuf::from("/tmp/前橋.txt")]);
    assert!(first.offer.0.is_alive());
    assert_eq!(first.offer.0.id().protocol_id(), FIRST);
    first.accept();
    transfer.connection.flush().unwrap();
    peer.join().unwrap();
}

fn serve_overlapping_drop(mut peer: Peer) {
    let registry = peer.globals();
    let compositor = peer.bind(registry);
    let surface = peer.request(compositor, 0)[0];
    let device = peer.device(registry);
    let sync = peer.request(1, 0)[0];
    let mut batch = Vec::new();
    drag_enter(&mut batch, device, surface, FIRST);
    event(&mut batch, device, wl_data_device::EVT_DROP_OPCODE, &[]);
    event(&mut batch, device, wl_data_device::EVT_LEAVE_OPCODE, &[]);
    drag_enter(&mut batch, device, surface, SECOND);
    complete(&mut batch, sync);
    peer.socket.write_all(&batch).unwrap();

    peer.request(FIRST, 0); // accept
    peer.request(FIRST, 4); // set_actions
    peer.receive(FIRST, URI_LIST, LOCAL_URI);
    peer.request(SECOND, 0);
    peer.request(SECOND, 4);
    peer.request(FIRST, 3); // finish only after the later enter
    peer.request(FIRST, 2); // destroy only after finish
}

#[test]
fn unregister_discards_a_completed_drop_without_finishing_its_offer() {
    let (connection, peer) = peer(serve_retired_drop);
    let (globals, queue) = registry_queue_init::<State>(&connection).unwrap();
    let compositor: WlCompositor = globals.bind(&queue.handle(), 1..=1, ()).unwrap();
    let surfaces = [
        compositor.create_surface(&queue.handle(), ()),
        compositor.create_surface(&queue.handle(), ()),
    ];
    let mut transfer =
        NativeWaylandTransfer::from_globals(connection, &globals, queue, false).unwrap();
    let [retired, live] = surfaces
        .each_ref()
        .map(|surface| transfer.register_raw(surface_id(surface)).unwrap());
    let roundtrip = |transfer: &mut NativeWaylandTransfer| {
        transfer
            .queue
            .as_mut()
            .unwrap()
            .roundtrip(&mut transfer.state)
            .unwrap()
    };
    roundtrip(&mut transfer);
    assert_eq!(transfer.state.dropped.len(), 1);
    assert_eq!(transfer.state.dropped[0].surface, retired);
    assert_eq!(
        transfer.state.dropped[0].paths,
        [std::path::PathBuf::from("/tmp/前橋.txt")]
    );
    transfer.unregister(retired);
    assert!(!transfer.supports(retired));
    assert!(transfer.supports(live));
    assert!(transfer.take_drops().is_empty());

    roundtrip(&mut transfer);
    let [drop]: [_; 1] = transfer
        .take_drops()
        .try_into()
        .ok()
        .expect("one live drop");
    assert_eq!(drop.surface, live);
    assert_eq!(drop.paths, [std::path::PathBuf::from("/tmp/서울.txt")]);
    drop.accept();
    transfer.connection.flush().unwrap();
    peer.join().unwrap();
}

fn serve_retired_drop(mut peer: Peer) {
    let registry = peer.globals();
    let compositor = peer.bind(registry);
    let a = peer.request(compositor, 0)[0];
    let b = peer.request(compositor, 0)[0];
    let device = peer.device(registry);
    peer.complete_drop(device, a, FIRST, LOCAL_URI);
    peer.request(FIRST, 2); // destroy without finish: no application delivery
    peer.complete_drop(device, b, SECOND, b"file:///tmp/%EC%84%9C%EC%9A%B8.txt\r\n");
    peer.request(SECOND, 3); // finish only the delivered drop
    peer.request(SECOND, 2);
}

#[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
mod ordered {
    use super::{shared_queue::*, *};

    type Replay = Box<dyn FnOnce(&mut Host, &QueueHandle<Host>)>;

    struct Host {
        transfer: NativeWaylandTransfer,
        surfaces: [(WlSurface, NativeWaylandSurface); 2],
        target: Option<NativeWaylandSurface>,
        values: Vec<String>,
        events: Vec<Replay>,
    }

    impl Host {
        fn enter(&mut self, surface: &WlSurface) {
            self.target = self
                .surfaces
                .iter()
                .find(|(registered, _)| registered == surface)
                .map(|(_, key)| *key);
            self.transfer.record_input(2, self.target, None, true);
        }

        fn paste(&mut self, serial: u32, queue: &QueueHandle<Self>) {
            self.transfer
                .record_input(2, self.target, Some(serial), true);
            let value = self
                .transfer
                .clipboard(self.target.unwrap(), queue)
                .read_text()
                .unwrap()
                .unwrap();
            self.values.push(value);
        }
    }

    impl TransferHost for Host {
        fn enqueue_transfer(&mut self, event: impl FnOnce(&mut NativeWaylandTransfer) + 'static) {
            self.events
                .push(Box::new(move |host, _| event(&mut host.transfer)));
        }
    }

    wayland_client::delegate_noop!(Host: ignore WlCompositor);
    wayland_client::delegate_noop!(Host: ignore WlSurface);
    wayland_client::delegate_noop!(Host: ignore WlSeat);
    wayland_client::delegate_dispatch!(Host: [WlDataDeviceManager: GlobalData] => NativeWaylandTransfer);
    wayland_client::delegate_dispatch!(Host: [WlSeat: u32] => NativeWaylandTransfer);
    wayland_client::delegate_dispatch!(Host: [WlDataDevice: u32] => NativeWaylandTransfer);
    wayland_client::delegate_dispatch!(Host: [WlDataOffer: WaylandOfferData] => NativeWaylandTransfer);
    wayland_client::delegate_dispatch!(Host: [WlDataSource: DataSourceData] => NativeWaylandTransfer);
    wayland_client::delegate_dispatch!(Host: [WlCallback: ObjectId] => NativeWaylandTransfer);

    impl Dispatch<WlRegistry, GlobalListContents> for Host {
        fn event(
            _: &mut Self,
            _: &WlRegistry,
            _: wl_registry::Event,
            _: &GlobalListContents,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    impl Dispatch<WlKeyboard, ()> for Host {
        fn event(
            host: &mut Self,
            _: &WlKeyboard,
            event: wl_keyboard::Event,
            _: &(),
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
            host.events.push(Box::new(move |host, queue| match event {
                wl_keyboard::Event::Enter { surface, .. } => host.enter(&surface),
                wl_keyboard::Event::Leave { .. } => {
                    host.target = None;
                    host.transfer.record_input(2, None, None, true);
                }
                // The peer sends only two Paste key presses; the renderer is
                // not part of this transport test.
                wl_keyboard::Event::Key { serial, .. } => host.paste(serial, queue),
                _ => (),
            }));
        }
    }

    #[test]
    fn paste_before_a_focus_crossing_cannot_see_the_next_selection() {
        let (connection, peer) = peer(serve_mixed_batch);
        let (globals, mut queue) = registry_queue_init::<Host>(&connection).unwrap();
        let q = queue.handle();
        let compositor: WlCompositor = globals.bind(&q, 1..=1, ()).unwrap();
        let surfaces = [
            compositor.create_surface(&q, ()),
            compositor.create_surface(&q, ()),
        ];
        let input_seat: WlSeat = globals.bind(&q, 5..=5, ()).unwrap();
        let _keys = input_seat.get_keyboard(&q, ());
        let mut transfer =
            NativeWaylandTransfer::bind_with_globals(&connection, &globals, &q).unwrap();
        let surfaces = surfaces.map(|surface| {
            let key = transfer.register(&surface).unwrap();
            (surface, key)
        });
        let mut host = Host {
            transfer,
            surfaces,
            target: None,
            values: Vec::new(),
            events: Vec::new(),
        };
        queue.roundtrip(&mut host).unwrap();
        assert!(host.values.is_empty());
        for event in std::mem::take(&mut host.events) {
            event(&mut host, &q);
        }
        assert_eq!(host.values, ["old 前橋", "new 서울 😀"]);
        peer.join().unwrap();
    }

    fn serve_mixed_batch(mut peer: Peer) {
        let registry = peer.globals();
        let compositor = peer.bind(registry);
        let a = peer.request(compositor, 0)[0];
        let b = peer.request(compositor, 0)[0];
        let input_seat = peer.bind(registry);
        let keyboard = peer.request(input_seat, 1)[0];
        let device = peer.device(registry);
        let sync = peer.request(1, 0)[0];
        let mut batch = Vec::new();
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_ENTER_OPCODE,
            &bytes(&[10, a, 0]),
        );
        selection(&mut batch, device, FIRST);
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_KEY_OPCODE,
            &bytes(&[11, 0, 47, 1]),
        );
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_LEAVE_OPCODE,
            &bytes(&[12, a]),
        );
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_ENTER_OPCODE,
            &bytes(&[13, b, 0]),
        );
        selection(&mut batch, device, SECOND);
        event(
            &mut batch,
            keyboard,
            wl_keyboard::EVT_KEY_OPCODE,
            &bytes(&[14, 0, 47, 1]),
        );
        complete(&mut batch, sync);
        peer.socket.write_all(&batch).unwrap();

        peer.receive(FIRST, TEXT[0], "old 前橋".as_bytes());
        peer.request(FIRST, 2); // new selection retires old offer after its read
        peer.receive(SECOND, TEXT[0], "new 서울 😀".as_bytes());
    }

    fn selection(out: &mut impl Write, device: u32, id: u32) {
        announce(out, device, id, TEXT[0]);
        event(
            out,
            device,
            wl_data_device::EVT_SELECTION_OPCODE,
            &bytes(&[id]),
        );
    }
}

struct Peer {
    socket: UnixStream,
    fds: VecDeque<OwnedFd>,
}

fn peer(serve: impl FnOnce(Peer) + Send + 'static) -> (Connection, thread::JoinHandle<()>) {
    let (client, server) = UnixStream::pair().unwrap();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let thread = thread::spawn(move || {
        serve(Peer {
            socket: server,
            fds: VecDeque::new(),
        })
    });
    (Connection::from_socket(client).unwrap(), thread)
}

impl Peer {
    fn globals(&mut self) -> u32 {
        self.globals_with_seats(false)
    }

    fn globals_with_seats(&mut self, two: bool) -> u32 {
        let registry = self.request(1, 1)[0]; // wl_display.get_registry
        let sync = self.request(1, 0)[0];
        for (name, interface, version) in [
            (1, "wl_data_device_manager", 3),
            (2, "wl_seat", 5),
            (3, "wl_compositor", 1),
        ]
        .into_iter()
        .chain(two.then_some((4, "wl_seat", 5)))
        {
            let mut body = bytes(&[name]);
            string(&mut body, interface);
            body.extend(bytes(&[version]));
            event(
                &mut self.socket,
                registry,
                wl_registry::EVT_GLOBAL_OPCODE,
                &body,
            );
        }
        complete(&mut self.socket, sync);
        registry
    }

    fn bind(&mut self, registry: u32) -> u32 {
        *self.request(registry, 0).last().unwrap()
    }

    fn device(&mut self, registry: u32) -> u32 {
        let manager = self.bind(registry);
        self.bind(registry); // seat
        self.request(manager, 1)[0] // wl_data_device_manager.get_data_device
    }

    fn complete_drop(&mut self, device: u32, surface: u32, offer: u32, payload: &[u8]) {
        let sync = self.request(1, 0)[0];
        let mut batch = Vec::new();
        drag_enter(&mut batch, device, surface, offer);
        event(&mut batch, device, wl_data_device::EVT_DROP_OPCODE, &[]);
        event(&mut batch, device, wl_data_device::EVT_LEAVE_OPCODE, &[]);
        complete(&mut batch, sync);
        self.socket.write_all(&batch).unwrap();
        self.request(offer, 0);
        self.request(offer, 4);
        self.receive(offer, URI_LIST, payload);
    }

    fn receive(&mut self, offer: u32, mime: &str, payload: &[u8]) {
        let words = self.request(offer, 1);
        let mut expected = Vec::new();
        string(&mut expected, mime);
        assert_eq!(bytes(&words), expected);
        let mut pipe = std::fs::File::from(self.fds.pop_front().expect("offer receive fd"));
        pipe.write_all(payload).unwrap();
    }

    fn request(&mut self, object: u32, opcode: u16) -> Vec<u32> {
        let mut header = [0; 8];
        self.read(&mut header);
        let fields = u32::from_ne_bytes(header[4..].try_into().unwrap());
        assert_eq!(
            (
                u32::from_ne_bytes(header[..4].try_into().unwrap()),
                fields as u16
            ),
            (object, opcode)
        );
        let mut body = vec![0; ((fields >> 16) - 8) as usize];
        self.read(&mut body);
        body.chunks_exact(4)
            .map(|word| u32::from_ne_bytes(word.try_into().unwrap()))
            .collect()
    }

    fn read(&mut self, mut bytes: &mut [u8]) {
        while !bytes.is_empty() {
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
            let mut ancillary = RecvAncillaryBuffer::new(&mut space);
            let message = recvmsg(
                &self.socket,
                &mut [IoSliceMut::new(bytes)],
                &mut ancillary,
                RecvFlags::CMSG_CLOEXEC,
            )
            .unwrap();
            assert_ne!(message.bytes, 0, "peer closed while receiving a request");
            for item in ancillary.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = item {
                    self.fds.extend(fds);
                }
            }
            bytes = &mut bytes[message.bytes..];
        }
    }
}

fn announce(out: &mut impl Write, device: u32, offer: u32, mime: &str) {
    event(
        out,
        device,
        wl_data_device::EVT_DATA_OFFER_OPCODE,
        &bytes(&[offer]),
    );
    let mut encoded = Vec::new();
    string(&mut encoded, mime);
    event(out, offer, wl_data_offer::EVT_OFFER_OPCODE, &encoded);
}

fn drag_enter(out: &mut impl Write, device: u32, surface: u32, offer: u32) {
    announce(out, device, offer, URI_LIST);
    event(
        out,
        device,
        wl_data_device::EVT_ENTER_OPCODE,
        &bytes(&[12, surface, 0, 0, offer]),
    );
    event(out, offer, wl_data_offer::EVT_ACTION_OPCODE, &bytes(&[1]));
}

fn complete(out: &mut impl Write, callback: u32) {
    event(out, callback, 0, &bytes(&[0])); // wl_callback.done
    event(out, 1, 1, &bytes(&[callback])); // wl_display.delete_id
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_ne_bytes()).collect()
}

fn string(body: &mut Vec<u8>, value: &str) {
    body.extend(bytes(&[(value.len() + 1) as u32]));
    body.extend(value.bytes());
    body.resize((body.len() + 1).next_multiple_of(4), 0);
}

fn event(out: &mut impl Write, object: u32, opcode: u16, body: &[u8]) {
    let header = bytes(&[
        object,
        (((8 + body.len()) as u32) << 16) | u32::from(opcode),
    ]);
    out.write_all(&header).unwrap();
    out.write_all(body).unwrap();
}
