//! Uses the library's public retained scene, capture, raster and damage journal.
use pixelui::{
    damage::DamageJournal,
    input::{Input, InputState, Key, Phase, PointerButton},
    raster::{Canvas, ExtentPx, Pixel, Rgb},
    scene::{NodeId, NodeSpec, PointPx, RectPx, Rgba, Scene},
};

use crate::{HEIGHT, Result, WIDTH};

pub struct Frame {
    scene: Scene,
    input: InputState,
    pointer: Option<PointPx>,
    armed: Option<NodeId>,
    key_armed: Option<Key>,
    active: NodeId,
    previous_setting: NodeId,
    next_setting: NodeId,
    pixels: Vec<Pixel>,
    words: Vec<u32>,
    viewport: RectPx,
    unsubmitted: Option<RectPx>,
    journal: DamageJournal,
    scale: i32,
    enabled: bool,
}

const BACKGROUND: Rgb = Rgb {
    red: 89,
    green: 73,
    blue: 93,
};
const OFF: Rgba = Rgba {
    red: 185,
    green: 105,
    blue: 85,
    alpha: 255,
};
const ON: Rgba = Rgba {
    red: 64,
    green: 168,
    blue: 118,
    alpha: 255,
};

impl Frame {
    pub fn new() -> Result<Self> {
        let mut scene = Scene::new(rect(WIDTH, HEIGHT))?;
        let button = button_rect(WIDTH, HEIGHT, 1);
        let active = scene.insert(NodeSpec {
            parent: None,
            bounds: button,
            visible: true,
            focusable: true,
            hit_testable: true,
            fill: OFF,
        })?;
        let previous_setting = scene.insert(indicator(button, active, OFF, true))?;
        let next_setting = scene.insert(indicator(button, active, ON, false))?;
        let mut frame = Self {
            scene,
            input: InputState::default(),
            pointer: None,
            armed: None,
            key_armed: None,
            active,
            previous_setting,
            next_setting,
            pixels: Vec::new(),
            words: Vec::new(),
            viewport: rect(0, 0),
            unsubmitted: None,
            journal: DamageJournal::default(),
            scale: 1,
            enabled: false,
        };
        frame.resize(WIDTH, HEIGHT, 1)?;
        Ok(frame)
    }

    pub fn resize(&mut self, width: i32, height: i32, scale: i32) -> Result<()> {
        if !(1..=4).contains(&scale) {
            return Err("unsupported integer scale in probe".into());
        }
        let area = rect(width.saturating_mul(scale), height.saturating_mul(scale));
        if !(1..=4096).contains(&area.right) || !(1..=4096).contains(&area.bottom) {
            return Err("probe viewport outside 1–4096 physical px".into());
        }
        if area == self.viewport && scale == self.scale {
            return Ok(());
        }
        let button = button_rect(area.right, area.bottom, scale);
        self.scene.set_viewport(area)?;
        self.scene.set_bounds(self.active, button)?;
        self.scene.set_bounds(self.previous_setting, button)?;
        self.scene.set_bounds(self.next_setting, button)?;
        let len = area.right as usize * area.bottom as usize;
        self.pixels.resize(len, Pixel::TRANSPARENT);
        self.words.resize(len, 0);
        self.viewport = area;
        self.scale = scale;
        self.unsubmitted = Some(area);
        self.journal.invalidate();
        Ok(())
    }

    pub fn input(&mut self, event: Input) -> Result<()> {
        match event {
            Input::PointerMoved { position } => self.pointer = Some(position),
            Input::PointerLeft | Input::WindowFocused { focused: false } => {
                self.pointer = None;
                if matches!(event, Input::WindowFocused { .. }) {
                    self.armed = None;
                    self.key_armed = None;
                }
            }
            _ => (),
        }
        let route = self.input.apply(&mut self.scene, event);
        match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                self.armed = route.target.filter(|&target| {
                    target == self.active && self.scene.capture_owner() == Some(target)
                });
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                let armed = self.armed.take();
                if armed == Some(self.active)
                    && route.released_capture == armed
                    && self.pointer.and_then(|point| self.scene.hit_test(point)) == armed
                {
                    self.activate()?;
                }
            }
            Input::Key {
                key: key @ (Key::Enter | Key::Space),
                phase: Phase::Pressed,
            } if route.target == Some(self.active) => {
                self.key_armed.get_or_insert(key);
            }
            Input::Key {
                key: key @ (Key::Enter | Key::Space),
                phase: Phase::Released,
            } if self.key_armed == Some(key) => {
                self.key_armed = None;
                if route.target == Some(self.active) {
                    self.activate()?;
                }
            }
            _ => (),
        }
        Ok(())
    }

    pub fn activate(&mut self) -> Result<()> {
        self.enabled = !self.enabled;
        self.scene
            .set_visible(self.previous_setting, !self.enabled)?;
        self.scene.set_visible(self.next_setting, self.enabled)?;
        Ok(())
    }

    #[cfg(feature = "atspi-transport")]
    pub fn accessible_state(&self) -> (bool, bool) {
        (self.enabled, self.scene.focus() == Some(self.active))
    }

    /// The CPU backing keeps the last frame, so only one scene damage rectangle
    /// is rasterized; presenters can either copy it or seed a new native buffer.
    /// If a submitter returns an error, retain damage and do not confirm it.
    pub fn submit(
        &mut self,
        expose: Option<RectPx>,
        send: impl FnOnce(ExtentPx, &[u32], RectPx) -> Result<()>,
    ) -> Result<()> {
        for change in [self.scene.take_damage(), expose].into_iter().flatten() {
            self.unsubmitted = Some(
                self.unsubmitted
                    .map_or(change, |pending| unite(pending, change)),
            );
        }
        if self.unsubmitted.is_none() {
            return Ok(());
        }
        let extent = ExtentPx {
            width: self.viewport.right as u32,
            height: self.viewport.bottom as u32,
        };
        let stride = extent.width as usize;
        let plan = self.journal.plan(extent, 1, self.unsubmitted)?;
        if let Some(area) = plan.repaint() {
            let mut canvas = Canvas::new(&mut self.pixels, extent, stride)?;
            canvas.clear(area);
            for item in self.scene.paint_commands() {
                if let Some(rect) = intersection(item.bounds, area) {
                    canvas.fill(rect, item.color);
                }
            }
            canvas.write_xrgb(area, BACKGROUND, &mut self.words, stride)?;
            send(extent, &self.words, area)?;
            plan.confirm();
        }
        self.unsubmitted = None;
        Ok(())
    }
}

pub fn rect(width: i32, height: i32) -> RectPx {
    RectPx {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    }
}

fn unite(a: RectPx, b: RectPx) -> RectPx {
    RectPx {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

fn intersection(a: RectPx, b: RectPx) -> Option<RectPx> {
    let clipped = RectPx {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (clipped.left < clipped.right && clipped.top < clipped.bottom).then_some(clipped)
}

fn button_rect(width: i32, height: i32, scale: i32) -> RectPx {
    let left = (8 * scale).min(width.saturating_sub(1));
    let top = (8 * scale).min(height.saturating_sub(1));
    RectPx {
        left,
        top,
        right: (width / 2).max(left + 1),
        bottom: (height / 2).max(top + 1),
    }
}

fn indicator(bounds: RectPx, parent: NodeId, fill: Rgba, visible: bool) -> NodeSpec {
    NodeSpec {
        parent: Some(parent),
        bounds,
        fill,
        visible,
        focusable: false,
        hit_testable: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(frame: &mut Frame, release: PointPx) {
        frame
            .input(Input::PointerMoved {
                position: PointPx { x: 20, y: 16 },
            })
            .unwrap();
        frame
            .input(Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            })
            .unwrap();
        frame
            .input(Input::PointerMoved { position: release })
            .unwrap();
        frame
            .input(Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            })
            .unwrap();
    }

    #[test]
    fn capture_damage_scale_and_failed_present_use_the_real_retained_path() {
        let mut frame = Frame::new().unwrap();
        frame
            .submit(None, |_, words, area| {
                assert_eq!(area, rect(WIDTH, HEIGHT));
                assert!(words.contains(&0xb96955));
                Ok(())
            })
            .unwrap();
        frame.input(Input::WindowFocused { focused: true }).unwrap();
        click(&mut frame, PointPx { x: 170, y: 12 });
        frame
            .submit(None, |_, words, _| {
                assert!(!words.contains(&0x40a876));
                Ok(())
            })
            .unwrap();
        click(&mut frame, PointPx { x: 20, y: 16 });
        assert!(
            frame
                .submit(None, |_, _, _| Err("present refused".into()))
                .is_err()
        );
        frame
            .submit(None, |_, words, area| {
                assert_eq!(area, button_rect(WIDTH, HEIGHT, 1));
                assert!(words.contains(&0x40a876));
                assert!(!words.contains(&0xb96955));
                Ok(())
            })
            .unwrap();
        frame.submit(None, |_, _, _| panic!("idle frame")).unwrap();
        frame.resize(256, 128, 2).unwrap();
        frame
            .submit(None, |extent, words, area| {
                assert_eq!(
                    extent,
                    ExtentPx {
                        width: 512,
                        height: 256
                    }
                );
                assert_eq!(area, rect(512, 256));
                assert_eq!(words[16 * 512 + 16], 0x40a876);
                assert_eq!(words[15 * 512 + 15], 0x59495d);
                Ok(())
            })
            .unwrap();
    }
}
