//! Separate consumer of the real table's retained AX updates; no OS window.
#[path = "desktop_table.rs"]
pub mod table;

use accesskit_consumer::{NodeRef, Tree, TreeChangeHandler as ChangeHandler};
use pixelui::{desktop::NativeWidgetFrame, raster::ExtentPx};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    error::Error,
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
// SAFETY: Counter updates do not allocate and forward the original layout and
// pointer to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}
#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn summary(node: &NodeRef) -> u64 {
    let id = u128::from(node.id());
    let rect = node.data().bounds().unwrap_or_default();
    ((id >> 64) as u64).wrapping_mul(7351)
        ^ id as u64
        ^ rect.x0.to_bits()
        ^ rect.y0.to_bits().rotate_left(11)
        ^ rect.x1.to_bits().rotate_left(23)
        ^ rect.y1.to_bits().rotate_left(37)
        ^ node.data().label().map_or(0, |text| text.len() as u64)
}

#[derive(Default)]
struct Observe {
    count: [u64; 4],
    sum: u64,
}

impl Observe {
    fn add(&mut self, event: usize, mark: u64) {
        self.count[event] += 1;
        // HashMap callback traversal order is not a public contract.
        self.sum = self
            .sum
            .wrapping_add(mark.wrapping_mul(0x517c_c1b7_2722_0a95_u64 + event as u64 * 2));
    }
}
impl ChangeHandler for Observe {
    fn node_added(&mut self, node: &NodeRef) {
        self.add(0, summary(node));
    }
    fn node_updated(&mut self, old: &NodeRef, new: &NodeRef) {
        self.add(1, summary(old).rotate_left(3) ^ summary(new));
    }
    fn focus_moved(&mut self, old: Option<&NodeRef>, new: Option<&NodeRef>) {
        self.add(
            2,
            old.map_or(0, summary).rotate_left(3) ^ new.map_or(0, summary),
        );
    }
    fn node_removed(&mut self, node: &NodeRef) {
        self.add(3, summary(node));
    }
}

fn step(frame: &mut NativeWidgetFrame, index: usize, changing: bool) -> Result<(), Box<dyn Error>> {
    const SIZES: [(u32, u32, f64); 3] = [(440, 291, 1.), (336, 251, 1.25), (960, 720, 1.5)];
    let (width, height, scale) = SIZES[if changing { index % SIZES.len() } else { 0 }];
    frame.resize(ExtentPx { width, height }, scale)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let changing = match args.next().as_deref() {
        Some("stable") => false,
        Some("vary") => true,
        _ => return Err("mode must be stable or vary".into()),
    };
    let count: usize = args.next().ok_or("missing trial count")?.parse()?;
    let (window, _) = table::build()?;
    let mut frame = NativeWidgetFrame::new(window)?;
    step(&mut frame, 0, changing)?;
    let mut tree = Tree::new(frame.accessibility_tree().ok_or("missing tree")?, true);
    let retained = tree.state().clone();
    let anchor = summary(&retained.root());
    let mut observe = Observe::default();
    let start = Instant::now();
    ACTIVE.store(true, Relaxed);
    for i in 0..count {
        step(&mut frame, i, changing)?;
        let update = frame.accessibility_tree().ok_or("missing updated tree")?;
        tree.update_and_process_changes(black_box(update), &mut observe);
    }
    ACTIVE.store(false, Relaxed);
    assert_eq!(summary(&retained.root()), anchor);
    println!(
        "steps={count} changed={:?} digest={:016x} requests={} bytes={} elapsed-ns={}",
        observe.count,
        black_box(observe.sum ^ summary(&tree.state().root())),
        REQUESTS.load(Relaxed),
        BYTES.load(Relaxed),
        start.elapsed().as_nanos()
    );
    Ok(())
}
