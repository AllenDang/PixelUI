//! Measure Rust allocation requests for projecting the real Gallery table.
//! Copy under `examples/` in a disposable tree and declare it as `[[example]]`.
//! On macOS, build with `--features macos-native-shell-experiment`. No windows
//! are mapped.

#[path = "panels/panel_support.rs"]
pub mod panel_support;
#[path = "panels/desktop_table.rs"]
pub mod table;

use pixelui::{desktop::NativeWidgetFrame, raster::ExtentPx};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    hint::black_box,
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Instant,
};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static REQUESTS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

fn record(size: usize) {
    if ACTIVE.load(Relaxed) {
        REQUESTS.fetch_add(1, Relaxed);
        BYTES.fetch_add(size as u64, Relaxed);
    }
}

struct Counting;

// SAFETY: Counting forwards the original allocations and layouts unchanged to
// System; the counters do not allocate and cannot recurse into the allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        // SAFETY: The caller supplies a valid allocation layout.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        // SAFETY: The caller supplies a valid allocation layout.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        // SAFETY: The caller supplies the original live allocation and new size.
        unsafe { System.realloc(ptr, layout, size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: The caller supplies the original live allocation and layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

fn main() -> Result<(), Box<dyn Error>> {
    let count = std::env::args()
        .nth(1)
        .ok_or("expected projection count")?
        .parse::<u32>()?;
    if count == 0 {
        return Err("expected a positive projection count".into());
    }
    let mut digest = DefaultHasher::new();
    let mut frames = Vec::new();
    let mut sizes = Vec::new();
    for (width, height, scale) in [(440, 291, 1.), (336, 251, 1.25), (960, 720, 1.5)] {
        let (window, _handler) = table::build()?;
        let mut frame = NativeWidgetFrame::new(window)?;
        frame.resize(ExtentPx { width, height }, scale)?;
        let initial = frame.accessibility_tree().ok_or("unarranged table")?;
        format!("{initial:?}").hash(&mut digest);
        sizes.push(initial.nodes.len());
        frames.push(frame);
    }
    let start = Instant::now();
    ACTIVE.store(true, Relaxed);
    for _ in 0..count {
        for frame in &mut frames {
            black_box(frame.accessibility_tree().ok_or("unarranged table")?);
        }
    }
    ACTIVE.store(false, Relaxed);
    println!(
        "count={} nodes={sizes:?} digest={:016x} requests={} bytes={} elapsed-ns={}",
        count as u64 * frames.len() as u64,
        digest.finish(),
        REQUESTS.load(Relaxed),
        BYTES.load(Relaxed),
        start.elapsed().as_nanos(),
    );
    Ok(())
}
