"""Try pairing adjacent delete/insert packets within one staged winit dispatch.

Fcitx5 Hangul 5.1.6 emitted two protocol commits for one candidate choice.
This probe never delays or merges a separately dispatched delete.
"""

import argparse
from pathlib import Path

from patch_winit import Patch

BACKEND = "platform_impl/linux/wayland/"


def stage(root):
    if not (root.parent / ".pixelui-ime-experiment").is_file():
        raise ValueError("expected a disposable patched winit")
    p = Patch(root)
    seat = BACKEND + "seat/text_input/mod.rs"
    p.replace(seat, '''                            state.events_sink.push_window_event(
                                WindowEvent::Ime(Ime::WaylandBatch { token, serial, delete, commit, preedit }),
                                window_id,
                            );''', '''                            state.events_sink.push_wayland_ime(
                                Ime::WaylandBatch { token, serial, delete, commit, preedit },
                                window_id,
                                text_input.id(),
                            );''')
    sink = BACKEND + "event_loop/sink.rs"
    p.replace(sink, "use crate::event::{DeviceEvent, DeviceId as RootDeviceId, Event, WindowEvent};", '''use sctk::reexports::client::backend::ObjectId;
use crate::event::{DeviceEvent, DeviceId as RootDeviceId, Event, Ime, WindowEvent};''')
    p.replace(sink, "    pub window_events: Vec<Event<()>>,", '''    pub window_events: Vec<Event<()>>,
    last_ime: Option<(usize, ObjectId)>,''')
    p.replace(sink, "    #[inline]\n    pub fn append(&mut self, other: &mut Self) {", '''    pub fn push_wayland_ime(&mut self, mut event: Ime, window_id: WindowId, source: ObjectId) {
        let window_id = RootWindowId(window_id);
        let last = self.window_events.len().checked_sub(1);
        if self.last_ime.take().as_ref().is_some_and(|(index, proxy)| {
            Some(*index) == last && *proxy == source
        }) {
            match (self.window_events.last_mut(), &mut event) {
                (
                    Some(Event::WindowEvent {
                        window_id: last_window,
                        event: WindowEvent::Ime(Ime::WaylandBatch {
                            token: last_token, serial: last_serial, delete: last_delete,
                            commit: last_commit, preedit: last_preedit,
                        }),
                    }),
                    Ime::WaylandBatch { token, serial, delete: (0, 0), commit, preedit },
                ) if *last_window == window_id && last_token == token && last_serial == serial
                    && *last_delete != (0, 0) && last_commit.is_none() && last_preedit.0.is_empty()
                    && commit.as_ref().is_some_and(|s| !s.is_empty()) =>
                {
                    *last_commit = commit.take();
                    *last_preedit = std::mem::take(preedit);
                    return;
                },
                _ => {},
            }
        }
        self.last_ime = Some((self.window_events.len(), source));
        self.window_events.push(Event::WindowEvent { event: WindowEvent::Ime(event), window_id });
    }

    #[inline]
    pub fn append(&mut self, other: &mut Self) {
        self.last_ime = None;
        other.last_ime = None;''')
    p.replace(sink, "        self.window_events.drain(..)", "        self.last_ime = None;\n        self.window_events.drain(..)")
    p.write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="disposable winit copy after patch_winit.py")
    stage(parser.parse_args().source)
