//! User-selected screen colors only; no screenshot or global input interception.
use super::DialogId;
use crate::scene::Rgba;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScreenColorChoice {
    Picked(Rgba),
    /// The OS supplied no color (for example, cancellation or denial).
    NoSelection,
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::desktop) struct ScreenAccess {
    pub(in crate::desktop) available: bool,
    pub(in crate::desktop) busy: bool,
    pub(in crate::desktop) request: Option<DialogId>,
}

#[cfg(any(test, all(target_os = "macos", feature = "screen-color")))]
fn opaque_srgb(rgb: [f64; 3]) -> ScreenColorChoice {
    if !rgb.iter().all(|value| value.is_finite()) {
        return ScreenColorChoice::NoSelection;
    }
    let [red, green, blue] = rgb.map(|value| (value.clamp(0., 1.) * 255.).round() as u8);
    ScreenColorChoice::Picked(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

#[cfg(all(target_os = "macos", feature = "screen-color"))]
#[allow(unsafe_code)]
pub(in crate::desktop) mod macos {
    use super::{DialogId, ScreenColorChoice, opaque_srgb};
    use crate::desktop::NativeEvent;
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};
    use std::sync::atomic::{AtomicBool, Ordering};
    use winit::{event_loop::EventLoopProxy, window::WindowId};

    pub(in crate::desktop) struct Active {
        pub(in crate::desktop) window: WindowId,
        pub(in crate::desktop) id: DialogId,
        _sampler: Retained<NSColorSampler>,
    }

    impl Active {
        pub(in crate::desktop) fn start(
            window: WindowId,
            id: DialogId,
            proxy: EventLoopProxy<NativeEvent>,
        ) -> Option<Self> {
            objc2_foundation::MainThreadMarker::new()?;
            let delivered = AtomicBool::new(false);
            let handler = RcBlock::new(move |color: *mut NSColor| {
                if delivered.swap(true, Ordering::Relaxed) {
                    return;
                }
                // The borrowed NSColor is valid for this callback. Convert to an
                // owned Rust value here; no AppKit object crosses the event queue.
                let choice = unsafe { convert(color) };
                let _ = proxy.send_event(NativeEvent::ScreenColorComplete(window, id, choice));
            });
            // AppKit is called on the winit main thread. showSampler copies the
            // block; the runner retains the sampler until completion.
            let sampler = unsafe { NSColorSampler::new() };
            unsafe { sampler.showSamplerWithSelectionHandler(&handler) };
            Some(Self {
                window,
                id,
                _sampler: sampler,
            })
        }
    }

    unsafe fn convert(color: *mut NSColor) -> ScreenColorChoice {
        let Some(color) = (unsafe { color.as_ref() }) else {
            return ScreenColorChoice::NoSelection;
        };
        let srgb = unsafe { NSColorSpace::sRGBColorSpace() };
        let Some(color) = (unsafe { color.colorUsingColorSpace(&srgb) }) else {
            return ScreenColorChoice::NoSelection;
        };
        // colorUsingColorSpace succeeded with the RGB color space, so RGB
        // component accessors are valid for this value.
        opaque_srgb(unsafe {
            [
                color.redComponent(),
                color.greenComponent(),
                color.blueComponent(),
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_color_for_invalid_channels_and_srgb_is_opaque() {
        assert_eq!(
            opaque_srgb([0.5, 1., 0.]),
            ScreenColorChoice::Picked(Rgba {
                red: 128,
                green: 255,
                blue: 0,
                alpha: 255
            })
        );
        assert_eq!(
            opaque_srgb([f64::NAN, 0., 0.]),
            ScreenColorChoice::NoSelection
        );
    }
}
