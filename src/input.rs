//! Window-local input data and deterministic routing without platform event types.

use crate::scene::FillRect;
use crate::scene::{FocusDirection, NodeId, PointPx, Scene};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Secondary,
    Middle,
}

impl PointerButton {
    fn bit(self) -> u8 {
        match self {
            Self::Primary => 1,
            Self::Secondary => 2,
            Self::Middle => 4,
        }
    }
}

/// A window-local Command (macOS) or Ctrl (other desktops) plus an ASCII letter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shortcut {
    letter: u8,
    shift: bool,
}

impl Shortcut {
    pub fn new(letter: char, shift: bool) -> Option<Self> {
        letter.is_ascii_alphabetic().then_some(Self {
            letter: letter.to_ascii_uppercase() as u8,
            shift,
        })
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn components(self) -> (u8, bool) {
        (self.letter, self.shift)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Tab(FocusDirection),
    Enter,
    Escape,
    Help,
    Context,
    Command(Shortcut),
    Space,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    /// Move a focused item up (Alt/Option + Up in desktop windows).
    MoveUp,
    /// Move a focused item down (Alt/Option + Down in desktop windows).
    MoveDown,
    Home,
    End,
    ZoomIn,
    ZoomOut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Pressed,
    Released,
}

/// Normalized non-text events for one window. Native IME and text are not synthetic keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    WindowFocused {
        focused: bool,
    },
    PointerMoved {
        position: PointPx,
    },
    PointerLeft,
    PointerButton {
        button: PointerButton,
        phase: Phase,
    },
    /// Positive values scroll toward the right/bottom; units are physical pixels.
    Scroll {
        delta_x_px: i32,
        delta_y_px: i32,
    },
    Key {
        key: Key,
        phase: Phase,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routing {
    pub target: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub focus_changed: bool,
    pub released_capture: Option<NodeId>,
}

/// Own one instance per window. Capture is logical: it routes events the OS delivers,
/// but does not confine the pointer or claim events from other windows.
#[derive(Default)]
pub struct InputState {
    focused: bool,
    pointer: Option<PointPx>,
    held: u8,
    restore_focus: Option<NodeId>,
}

impl InputState {
    #[cfg(feature = "widgets")]
    pub(crate) fn pointer(&self) -> Option<PointPx> {
        self.pointer
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn focused(&self) -> bool {
        self.focused
    }

    pub fn apply(&mut self, scene: &mut Scene, input: Input) -> Routing {
        self.apply_filtered(scene, input, |_, _| true)
    }

    pub(crate) fn apply_filtered(
        &mut self,
        scene: &mut Scene,
        input: Input,
        accepts_owner: impl Fn(&Scene, NodeId) -> bool,
    ) -> Routing {
        self.apply_with_hits(scene, input, accepts_owner, |_, _| true)
    }

    pub(crate) fn apply_with_hits(
        &mut self,
        scene: &mut Scene,
        input: Input,
        accepts_owner: impl Fn(&Scene, NodeId) -> bool,
        hit: impl Fn(&FillRect, PointPx) -> bool,
    ) -> Routing {
        let previous_focus = scene.focus();
        let previous_capture = scene.capture_owner();
        if previous_focus.is_some_and(|node| !accepts_owner(scene, node)) {
            let _ = scene.set_focus(None);
        }
        if previous_capture.is_some_and(|node| !accepts_owner(scene, node)) {
            let _ = scene.set_capture(None);
        }
        let target = match input {
            Input::WindowFocused { focused } => {
                self.on_window_focus(scene, focused, &accepts_owner);
                scene.focus()
            }
            Input::PointerMoved { position } => {
                self.pointer = Some(position);
                if self.focused {
                    scene
                        .capture_owner()
                        .or_else(|| scene.hit_test_filtered(position, |fill| hit(fill, position)))
                } else {
                    None
                }
            }
            Input::PointerLeft => {
                self.pointer = None;
                if self.focused {
                    scene.capture_owner()
                } else {
                    None
                }
            }
            _ if !self.focused => None,
            Input::PointerButton { button, phase } => {
                self.button(scene, button, phase, &accepts_owner, &hit)
            }
            Input::Scroll { .. } => self
                .pointer
                .and_then(|p| scene.hit_test_filtered(p, |fill| hit(fill, p))),
            Input::Key { key, phase } => match (key, phase) {
                (Key::Tab(direction), Phase::Pressed) => {
                    scene.step_focus_filtered(direction, accepts_owner)
                }
                _ => scene.focus(),
            },
        };
        let focus = scene.focus();
        Routing {
            target,
            focus,
            focus_changed: previous_focus != focus,
            released_capture: previous_capture.filter(|&id| Some(id) != scene.capture_owner()),
        }
    }

    fn on_window_focus(
        &mut self,
        scene: &mut Scene,
        focused: bool,
        accepts_owner: &impl Fn(&Scene, NodeId) -> bool,
    ) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        if focused {
            // A focus request received while inactive supersedes the old owner.
            let remembered = self.restore_focus.take();
            if scene.focus().is_none()
                && let Some(node) = remembered.filter(|&node| accepts_owner(scene, node))
            {
                let _ = scene.set_focus(Some(node));
            }
        } else {
            self.restore_focus = scene.focus();
            self.pointer = None;
            self.held = 0;
            let _ = scene.set_capture(None);
            let _ = scene.set_focus(None);
        }
    }

    fn button(
        &mut self,
        scene: &mut Scene,
        button: PointerButton,
        phase: Phase,
        accepts_owner: &impl Fn(&Scene, NodeId) -> bool,
        hit: &impl Fn(&FillRect, PointPx) -> bool,
    ) -> Option<NodeId> {
        let target = scene.capture_owner().or_else(|| {
            self.pointer
                .and_then(|point| scene.hit_test_filtered(point, |fill| hit(fill, point)))
        });
        let bit = button.bit();
        match phase {
            Phase::Pressed => {
                if self.held & bit == 0
                    && button == PointerButton::Primary
                    && target.is_none_or(|node| accepts_owner(scene, node))
                {
                    // Non-focusable targets may still receive the pointer; keep existing focus.
                    let _ = scene.set_focus(target);
                    if scene.capture_owner().is_none() {
                        let _ = scene.set_capture(target);
                    }
                }
                self.held |= bit;
            }
            Phase::Released => {
                if self.held & bit == 0 {
                    return None;
                }
                self.held &= !bit;
                if self.held == 0 {
                    let _ = scene.set_capture(None);
                }
            }
        }
        target
    }
}

#[cfg(test)]
mod tests;
