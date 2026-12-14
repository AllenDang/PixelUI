//! Desktop window seed and backend-independent retained scene primitives.

#![deny(unsafe_code)]

pub mod controls;
pub mod damage;
pub mod desktop;
pub mod input;
pub mod layout;
mod node_map;
pub mod raster;
pub mod scene;
#[cfg(feature = "text-edit")]
pub mod text;
#[cfg(feature = "widgets")]
pub mod widgets;

use std::{error::Error, num::NonZeroU32};

use softbuffer::{Context, Surface};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, OwnedDisplayHandle},
    window::{Window, WindowId},
};

/// Settings for the S0 window. Dimensions are in logical pixels.
#[derive(Debug)]
pub struct WindowOptions {
    pub title: String,
    pub width: u32,
    pub height: u32,
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self {
            title: "pixelui".into(),
            width: 640,
            height: 400,
        }
    }
}

/// Run a native event loop on the main thread and present a solid CPU-rendered surface.
/// Call at most once per process.
pub fn run_blank_window(options: WindowOptions) -> Result<(), Box<dyn Error>> {
    if options.width == 0 || options.height == 0 {
        return Err("window dimensions must be nonzero".into());
    }
    let event_loop = EventLoop::new()?;
    let mut app = App {
        options,
        surface: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    options: WindowOptions,
    surface: Option<Surface<OwnedDisplayHandle, Window>>,
    error: Option<Box<dyn Error>>,
}

impl App {
    fn create_surface(
        &self,
        event_loop: &ActiveEventLoop,
    ) -> Result<Surface<OwnedDisplayHandle, Window>, Box<dyn Error>> {
        let window = event_loop.create_window(
            Window::default_attributes()
                .with_title(self.options.title.as_str())
                .with_inner_size(LogicalSize::new(self.options.width, self.options.height)),
        )?;
        let context = Context::new(event_loop.owned_display_handle())?;
        Ok(Surface::new(&context, window)?)
    }

    fn fail(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        self.error = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.surface.is_none() {
            match self.create_surface(event_loop) {
                Ok(surface) => {
                    surface.window().request_redraw();
                    self.surface = Some(surface);
                }
                Err(error) => self.fail(event_loop, error),
            }
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.surface = None;
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(surface) = &mut self.surface else {
            return;
        };
        if window_id != surface.window().id() {
            return;
        }
        match event {
            WindowEvent::CloseRequested | WindowEvent::Destroyed => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                surface.window().request_redraw();
            }
            WindowEvent::RedrawRequested => {
                let Some((width, height)) = buffer_extent(surface.window().inner_size()) else {
                    return;
                };
                let result = (|| {
                    surface.resize(width, height)?;
                    surface.window().pre_present_notify();
                    let mut buffer = surface.buffer_mut()?;
                    buffer.fill(0x0023_2529);
                    buffer.present()
                })();
                if let Err(error) = result {
                    self.fail(event_loop, error.into());
                }
            }
            _ => {}
        }
    }
}

fn buffer_extent(size: PhysicalSize<u32>) -> Option<(NonZeroU32, NonZeroU32)> {
    Some((NonZeroU32::new(size.width)?, NonZeroU32::new(size.height)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_sized_buffer_is_not_presentable() {
        assert_eq!(buffer_extent(PhysicalSize::new(0, 400)), None);
        assert_eq!(buffer_extent(PhysicalSize::new(640, 0)), None);
        let (width, height) = buffer_extent(PhysicalSize::new(640, 400)).unwrap();
        assert_eq!((width.get(), height.get()), (640, 400));
    }

    #[test]
    fn invalid_options_are_rejected_without_opening_a_display() {
        let options = WindowOptions {
            width: 0,
            ..WindowOptions::default()
        };
        assert_eq!(
            run_blank_window(options).unwrap_err().to_string(),
            "window dimensions must be nonzero"
        );
    }
}
