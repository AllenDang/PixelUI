//! Pair winit's normalised input with the guest queue before using seat state.
//! Wayland can retire an offer before winit calls the app for an earlier event.
//! Do not use a later offer (or serial) when the original one is no longer live.

use super::NativeWaylandSurface;
use std::collections::VecDeque;
use winit::{
    event::{ElementState, MouseButton, WindowEvent},
    platform::scancode::PhysicalKeyExtScancode,
};

pub(super) const LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trigger {
    Key(u32, bool),
    Button(MouseButton, bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub seat: u32,
    pub surface: NativeWaylandSurface,
    pub serial: u32,
    pub focus: u64,
    pub selection: u64,
}

#[derive(Default)]
pub(super) struct Order {
    pending: VecDeque<(NativeWaylandSurface, Trigger, Option<Stamp>)>,
    desynced: bool,
}

pub(super) enum Scope {
    Ambient,
    Input(Option<Stamp>),
}

impl Order {
    pub(super) fn push(
        &mut self,
        surface: NativeWaylandSurface,
        event: Trigger,
        stamp: Option<Stamp>,
    ) {
        if self.pending.len() == LIMIT {
            self.invalidate();
        }
        if !self.desynced {
            self.pending.push_back((surface, event, stamp));
        }
    }

    pub(super) fn invalidate(&mut self) {
        self.pending.clear();
        self.desynced = true;
    }

    pub(super) fn reset(&mut self) {
        self.pending.clear();
        self.desynced = false;
    }

    pub(super) fn start(&mut self, surface: NativeWaylandSurface, event: &WindowEvent) -> Scope {
        let trigger = match event {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if !event.repeat => {
                let Some(key) = event.physical_key.to_scancode() else {
                    self.desynced = true;
                    return Scope::Input(None);
                };
                Trigger::Key(key, event.state == ElementState::Pressed)
            }
            WindowEvent::MouseInput { button, state, .. } => {
                Trigger::Button(*button, *state == ElementState::Pressed)
            }
            WindowEvent::KeyboardInput { .. }
            | WindowEvent::Ime(_)
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. } => return Scope::Input(None),
            _ => return Scope::Ambient,
        };
        Scope::Input(self.take(surface, trigger))
    }

    pub(super) fn take(
        &mut self,
        surface: NativeWaylandSurface,
        trigger: Trigger,
    ) -> Option<Stamp> {
        if !self.desynced
            && let Some((window, wire, stamp)) = self.pending.pop_front()
            && window == surface
            && wire == trigger
        {
            // winit's Wayland button events don't carry a distinct seat ID.
            // If indistinguishable inputs from different seats are in this
            // batch, a match alone cannot authorize clipboard access.
            if matches!(trigger, Trigger::Button(..))
                && self.pending.iter().any(|(window, event, other)| {
                    *window == surface
                        && *event == trigger
                        && other.map(|s| s.seat) != stamp.map(|s| s.seat)
                })
            {
                self.invalidate();
                return None;
            }
            return stamp;
        }
        self.invalidate();
        None
    }
}

pub(super) fn button(raw: u32) -> MouseButton {
    match raw {
        0x110 => MouseButton::Left,
        0x111 => MouseButton::Right,
        0x112 => MouseButton::Middle,
        0x113 | 0x116 => MouseButton::Back,
        0x114 | 0x115 => MouseButton::Forward,
        other => MouseButton::Other(other as u16),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn future_input_cannot_substitute_for_missing_or_out_of_order_input() {
        let surface = NativeWaylandSurface {
            raw: 10,
            generation: 1,
        };
        let stamp = |serial, selection| Stamp {
            seat: 7,
            surface,
            serial,
            focus: 1,
            selection,
        };
        let paste = Trigger::Key(55, true);
        let mut order = Order::default();
        order.push(surface, paste, Some(stamp(10, 3)));
        order.push(surface, paste, Some(stamp(11, 4)));
        assert_eq!(order.take(surface, paste), Some(stamp(10, 3)));
        assert_eq!(order.take(surface, paste), Some(stamp(11, 4)));
        order.push(surface, paste, Some(stamp(13, 5)));
        assert_eq!(order.take(surface, Trigger::Key(42, true)), None);
        assert_eq!(
            order.take(surface, paste),
            None,
            "cannot rescan for a convenient later key"
        );
        order.reset();
        order.push(surface, paste, Some(stamp(14, 6)));
        assert_eq!(order.take(surface, paste), Some(stamp(14, 6)));
    }

    #[test]
    fn indistinguishable_buttons_cannot_claim_another_seat() {
        let surface = NativeWaylandSurface {
            raw: 1,
            generation: 1,
        };
        let stamp = |seat| Stamp {
            seat,
            surface,
            serial: seat,
            focus: 1,
            selection: u64::from(seat),
        };
        let left = Trigger::Button(MouseButton::Left, true);
        let mut order = Order::default();
        order.push(surface, left, Some(stamp(2)));
        order.push(surface, left, Some(stamp(1)));
        assert_eq!(order.take(surface, left), None);
        assert_eq!(order.take(surface, left), None);
        order.reset();
        order.push(surface, left, Some(stamp(1)));
        assert_eq!(order.take(surface, left), Some(stamp(1)));
    }
}
