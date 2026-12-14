"""Test a bounded split-replacement window in the disposable winit adapter.

This is a diagnostic policy, not a Wayland transaction identifier. Apply it
instead of coalesce_winit_ime.py, after patch_winit.py. No product code uses it.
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
                            );''', '''                            state.queue_wayland_ime(
                                Ime::WaylandBatch { token, serial, delete, commit, preedit },
                                window_id,
                                text_input.id(),
                            );''')
    sink = BACKEND + "event_loop/sink.rs"
    p.replace(sink, "use std::vec::Drain;", '''use std::time::{Duration, Instant};
use std::vec::Drain;

use sctk::reexports::client::backend::ObjectId;''')
    p.replace(sink, "use crate::event::{DeviceEvent, DeviceId as RootDeviceId, Event, WindowEvent};", "use crate::event::{DeviceEvent, DeviceId as RootDeviceId, Event, Ime, WindowEvent};")
    p.replace(sink, "    pub window_events: Vec<Event<()>>,", '''    pub window_events: Vec<Event<()>>,
    deferred_ime: Option<DeferredIme>,''')
    p.replace(sink, "impl EventSink {", '''struct DeferredIme {
    source: ObjectId,
    window: RootWindowId,
    event: Ime,
    deadline: Instant,
}

impl EventSink {''')
    p.replace(sink, "    pub fn push_device_event(&mut self, event: DeviceEvent, device_id: DeviceId) {", "    pub fn push_device_event(&mut self, event: DeviceEvent, device_id: DeviceId) {\n        self.flush_deferred_ime();")
    p.replace(sink, "    pub fn push_window_event(&mut self, event: WindowEvent, window_id: WindowId) {", '''    pub fn push_window_event(&mut self, event: WindowEvent, window_id: WindowId) {
        let invalidates = matches!(&event, WindowEvent::Focused(false) | WindowEvent::Ime(Ime::Disabled));
        if invalidates && self.deferred_ime.as_ref().is_some_and(|old| old.window == RootWindowId(window_id)) {
            self.deferred_ime = None;
        } else {
            self.flush_deferred_ime();
        }''')
    p.replace(sink, "    #[inline]\n    pub fn append(&mut self, other: &mut Self) {", '''    pub fn push_wayland_ime(&mut self, mut event: Ime, window_id: WindowId, source: ObjectId) -> Option<Instant> {
        let window = RootWindowId(window_id);
        let now = Instant::now();
        if let Some(mut old) = self.deferred_ime.take() {
            if old.source == source && old.window == window && now <= old.deadline {
                match (&mut old.event, &mut event) {
                    (
                        Ime::WaylandBatch { token: old_token, serial: old_serial, commit: old_commit, preedit: old_mark, .. },
                        Ime::WaylandBatch { token, serial, delete: (0, 0), commit, preedit },
                    ) if old_token == token && old_serial == serial && commit.as_ref().is_some_and(|s| !s.is_empty()) => {
                        *old_commit = commit.take();
                        *old_mark = std::mem::take(preedit);
                        self.window_events.push(Event::WindowEvent { event: WindowEvent::Ime(old.event), window_id: window });
                        return None;
                    },
                    (
                        Ime::WaylandBatch { token: old_token, serial: old_serial, .. },
                        Ime::WaylandBatch { token, serial, delete: (0, 0), commit: Some(empty), preedit },
                    ) if old_token == token && old_serial == serial && empty.is_empty() && preedit.0.is_empty() => {
                        // KWin relays Fcitx5's v1 clear as an empty commit after the delete.
                        // Keep the original deadline; repeated clears cannot defer the delete.
                        let deadline = old.deadline;
                        self.deferred_ime = Some(old);
                        return Some(deadline);
                    },
                    _ => {},
                }
            }
            self.window_events.push(Event::WindowEvent { event: WindowEvent::Ime(old.event), window_id: old.window });
        }
        if matches!(&event, Ime::WaylandBatch { delete, commit: None, preedit, .. }
            if *delete != (0, 0) && preedit.0.is_empty())
        {
            let deadline = now + Duration::from_millis(50);
            self.deferred_ime = Some(DeferredIme { source, window, event, deadline });
            return Some(deadline);
        }
        self.window_events.push(Event::WindowEvent { event: WindowEvent::Ime(event), window_id: window });
        None
    }

    pub fn flush_deferred_ime(&mut self) -> bool {
        if let Some(old) = self.deferred_ime.take() {
            self.window_events.push(Event::WindowEvent { event: WindowEvent::Ime(old.event), window_id: old.window });
            true
        } else {
            false
        }
    }

    #[inline]
    pub fn append(&mut self, other: &mut Self) {''')
    state = BACKEND + "state.rs"
    p.replace(state, "    pub events_sink: EventSink,", "    pub events_sink: EventSink,\n    ime_flush_timer: Option<sctk::reexports::calloop::RegistrationToken>,")
    p.replace(state, "            events_sink: EventSink::new(),", "            events_sink: EventSink::new(),\n            ime_flush_timer: None,")
    p.replace(state, "impl WinitState {\n", '''impl WinitState {
    pub fn queue_wayland_ime(
        &mut self, event: crate::event::Ime, window: WindowId, source: ObjectId,
    ) {
        use sctk::reexports::calloop::timer::{TimeoutAction, Timer};

        let deadline = self.events_sink.push_wayland_ime(event, window, source);
        if let Some(id) = self.ime_flush_timer.take() {
            self.loop_handle.remove(id);
        }
        if let Some(deadline) = deadline {
            match self.loop_handle.insert_source(Timer::from_deadline(deadline), |_, _, state| {
                state.ime_flush_timer = None;
                state.dispatched_events |= state.events_sink.flush_deferred_ime();
                TimeoutAction::Drop
            }) {
                Ok(id) => self.ime_flush_timer = Some(id),
                Err(_) => { self.events_sink.flush_deferred_ime(); },
            }
        }
    }

''')
    p.write()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, help="disposable winit copy after patch_winit.py")
    stage(parser.parse_args().source)
