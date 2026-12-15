//! Opt-in S1 prototype; no new public pixelui API.

#![forbid(unsafe_code)]

mod editor;
mod raster;

use std::{error::Error, num::NonZeroU32};

use softbuffer::{Context, Surface};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseButton, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle},
    keyboard::{Key, ModifiersState, NamedKey},
    window::{Window, WindowId},
};

use editor::{Editor, Field, ImeRequest};
use raster::{Frame, Layout, TextPainter};

type ErrorBox = Box<dyn Error>;

fn main() -> Result<(), ErrorBox> {
    let mut app = App {
        panels: Vec::new(),
        painter: TextPainter::new(),
        error: None,
    };
    EventLoop::new()?.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    panels: Vec<Panel>,
    painter: TextPainter,
    error: Option<ErrorBox>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if !self.panels.is_empty() {
            return;
        }
        for title in ["pixelui S1 — A", "pixelui S1 — B"] {
            match Panel::new(event_loop, title) {
                Ok(panel) => self.panels.push(panel),
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                    break;
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(index) = self
            .panels
            .iter()
            .position(|panel| panel.window().id() == id)
        else {
            return;
        };
        if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) {
            self.panels.swap_remove(index);
            if self.panels.is_empty() {
                event_loop.exit();
            }
        } else if let Err(error) = self.panels[index].handle(event, &mut self.painter) {
            self.error = Some(error);
            event_loop.exit();
        }
    }
}

struct Panel {
    surface: Surface<OwnedDisplayHandle, Window>,
    editor: Editor,
    selected: Option<Field>,
    focused: bool,
    pointer: Option<PhysicalPosition<f64>>,
    modifiers: ModifiersState,
    native_anchor: Option<raster::Rect>,
}

impl Panel {
    fn new(event_loop: &ActiveEventLoop, title: &str) -> Result<Self, ErrorBox> {
        let window = event_loop.create_window(
            Window::default_attributes()
                .with_title(title)
                .with_inner_size(LogicalSize::new(510, 325))
                .with_min_inner_size(LogicalSize::new(240, 230)),
        )?;
        let context = Context::new(event_loop.owned_display_handle())?;
        let surface = Surface::new(&context, window)?;
        surface.window().request_redraw();
        Ok(Self {
            surface,
            editor: Editor::default(),
            selected: Some(Field::First),
            focused: false,
            pointer: None,
            modifiers: ModifiersState::empty(),
            native_anchor: None,
        })
    }

    fn window(&self) -> &Window {
        self.surface.window()
    }

    fn layout(&self, size: PhysicalSize<u32>) -> Result<Layout, ErrorBox> {
        Ok(Layout::new(
            i32::try_from(size.width)?,
            i32::try_from(size.height)?,
            self.window().scale_factor(),
        ))
    }

    fn handle(&mut self, event: WindowEvent, painter: &mut TextPainter) -> Result<(), ErrorBox> {
        match event {
            WindowEvent::RedrawRequested => self.present(painter)?,
            WindowEvent::Resized(_) => self.window().request_redraw(),
            WindowEvent::ScaleFactorChanged { .. } => {
                self.native_anchor = None;
                self.window().request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused {
                    self.modifiers = ModifiersState::empty();
                }
                self.update_routing();
            }
            WindowEvent::CursorMoved { position, .. } => self.pointer = Some(position),
            WindowEvent::CursorLeft { .. } => self.pointer = None,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(pointer) = self.pointer {
                    self.selected = self
                        .layout(self.window().inner_size())?
                        .hit_field(pointer.x, pointer.y);
                    self.update_routing();
                }
            }
            WindowEvent::Ime(event) => {
                let request = self.editor.ime(event);
                self.apply(request);
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed
                && self.focused
                && !self.editor.keyboard_blocked()
                && !self.modifiers.control_key()
                && !self.modifiers.super_key() =>
            {
                let changed = match event.logical_key {
                    Key::Named(NamedKey::Tab) if !event.repeat => {
                        self.selected = Some(match self.selected {
                            Some(Field::First) => Field::Second,
                            Some(Field::Second) | None => Field::First,
                        });
                        self.update_routing();
                        false
                    }
                    Key::Named(NamedKey::Backspace) => self.editor.backspace(),
                    _ => event
                        .text
                        .as_deref()
                        .is_some_and(|text| self.editor.type_text(text)),
                };
                if changed {
                    self.window().request_redraw();
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn update_routing(&mut self) {
        let request = self
            .editor
            .focus(if self.focused { self.selected } else { None });
        self.apply(request);
    }

    fn apply(&mut self, request: Option<ImeRequest>) {
        if let Some(request) = request {
            self.native_anchor = None;
            self.window().set_ime_allowed(request == ImeRequest::Enable);
        }
        self.window().request_redraw();
    }

    fn present(&mut self, painter: &mut TextPainter) -> Result<(), ErrorBox> {
        let size = self.window().inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let layout = self.layout(size)?;
        self.surface.resize(width, height)?;
        self.window().pre_present_notify();
        let mut buffer = self.surface.buffer_mut()?;
        let mut frame = Frame::new(
            &mut buffer,
            i32::try_from(size.width)?,
            i32::try_from(size.height)?,
        );
        let anchor = painter.paint(&mut frame, &layout, &self.editor);
        buffer.present()?;
        if let Some(caret) = anchor.filter(|caret| Some(*caret) != self.native_anchor) {
            self.window().set_ime_cursor_area(
                PhysicalPosition::new(caret.x, caret.y),
                PhysicalSize::new(caret.width as u32, caret.height as u32),
            );
        }
        self.native_anchor = anchor;
        Ok(())
    }
}
