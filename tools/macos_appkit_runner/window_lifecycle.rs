//! AppKit-only probe: exercise NSWindow delegate close delivery while the
//! console is locked. Not a Gallery test mode or a foreground acceptance test.
#[path = "window_set.rs"]
pub mod window_set;

use block2::RcBlock;
use objc2::{msg_send_id, rc::Retained};
use objc2_app_kit::{NSApplication, NSView};
use objc2_foundation::{MainThreadMarker, NSArray, NSObject, NSTimer};
use pixelui::{
    desktop::run_desktop_windows,
    scene::{NodeSpec, RectPx, Rgba},
    widgets::Widget,
};
use std::{cell::Cell, error::Error, ptr::NonNull, rc::Rc};

const FIRST: &str = "Native lifecycle first";
const SURVIVOR: &str = "Native lifecycle survivor";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Both,
    Survivor,
    ClosedLast,
}

fn ax_count(view: &NSView) -> usize {
    // SAFETY: this is our runner's live (retained) NSView subclass, whose
    // accessibilityChildren override returns an autoreleased NSArray or nil.
    let children: Option<Retained<NSArray<NSObject>>> =
        unsafe { msg_send_id![view, accessibilityChildren] };
    children.as_ref().map_or(0, |children| children.count())
}

fn main() -> Result<(), Box<dyn Error>> {
    let marker = MainThreadMarker::new().ok_or("lifecycle probe needs the main thread")?;
    pixelui::text_geometry::verify()?;
    let mut first = window_set::panel(FIRST, 260)?;
    let node = first.view.scene.insert(NodeSpec {
        parent: None,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 120,
            bottom: 32,
        },
        visible: true,
        hit_testable: false,
        focusable: false,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    })?;
    first.widgets.bind(
        &first.view.scene,
        node,
        Widget::Label {
            text: "before close".into(),
        },
    )?;
    let initial = vec![first, window_set::panel(SURVIVOR, 320)?];
    let app = NSApplication::sharedApplication(marker);
    let step = Rc::new(Cell::new(Step::Both));
    let ax_counts = Rc::new(Cell::new(None));
    let tick = {
        let step = Rc::clone(&step);
        let ax_counts = Rc::clone(&ax_counts);
        RcBlock::new(move |_: NonNull<NSTimer>| {
            let windows = app.windows();
            let (mut a, mut b) = (None, None);
            for index in 0..windows.count() {
                // SAFETY: index is within this retained array's count.
                let window = unsafe { windows.objectAtIndex(index) };
                if window.isVisible() {
                    match window.title().to_string().as_str() {
                        FIRST => a = Some(window),
                        SURVIVOR => b = Some(window),
                        _ => (),
                    }
                }
            }
            match (step.get(), a, b) {
                (Step::Both, Some(first), Some(_)) => {
                    step.set(Step::Survivor);
                    if let Some(view) = first.contentView() {
                        let live = ax_count(&view);
                        first.close();
                        // Deliberately keep the view alive until after close,
                        // before the runner can remove the retired slot.
                        ax_counts.set(Some((live, ax_count(&view))));
                    } else {
                        first.close();
                    }
                }
                (Step::Survivor, None, Some(last)) => {
                    step.set(Step::ClosedLast);
                    last.close();
                }
                _ => (),
            }
        })
    };
    // SAFETY: this runs on the process main thread and the copied block owns
    // its state until the timer is invalidated. The block never unwinds.
    let timer = unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.1, true, &tick) };
    let result = run_desktop_windows(initial, |_, _, _, _| Ok(()));
    // SAFETY: invalidate the same main-thread timer we just scheduled, before
    // returning even when the runner failed.
    unsafe { timer.invalidate() };
    result?;
    if step.get() != Step::ClosedLast {
        return Err("the runner returned before closing both native windows".into());
    }
    match ax_counts.get() {
        Some((live, 0)) if live > 0 => (),
        other => {
            return Err(format!(
                "expected live AX children and none after close; observed {other:?}"
            )
            .into());
        }
    }
    println!(
        "first native close retired AX and preserved the survivor; last close returned from the public runner"
    );
    Ok(())
}
