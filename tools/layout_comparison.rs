//! Unshipped production-API layout comparison. Build as an example in a
//! disposable tree; the CLI never opens a window or changes the renderer.
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale, SplitPosition, StripAxis};
use pixelui::scene::{NodeSpec, RectPx, Rgba, Scene};
use std::{error::Error, hint::black_box, time::Instant};

const BOUNDS: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

fn leaf(scene: &mut Scene, width: u32, height: u32) -> LayoutNode<'static> {
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds: BOUNDS,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: false,
            focusable: false,
        })
        .unwrap();
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

fn mix(digest: &mut u64, value: u32) {
    *digest = (*digest ^ u64::from(value)).wrapping_mul(0x100_0000_01b3);
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, loops] = args.as_slice() else {
        return Err("usage: layout_comparison (measure|arrange) ITERATIONS".into());
    };
    let loops: u32 = loops.parse()?;
    if loops == 0 {
        return Err("ITERATIONS must be positive".into());
    }
    let mut scene = Scene::new(BOUNDS)?;
    // A partial final grid row and nested width-dependent heights exercise
    // both proportional edge rounding and reuse of the column sequence.
    let grid: Vec<_> = (0..513)
        .map(|i| leaf(&mut scene, 5 + i % 19, 4 + i % 7))
        .collect();
    let cards: Vec<_> = (0..17)
        .map(|i| leaf(&mut scene, 21 + i, 4 + i % 8))
        .collect();
    let header = [leaf(&mut scene, 25, 12), leaf(&mut scene, 31, 11)];
    let layers = [
        leaf(&mut scene, 40, 14),
        LayoutNode::Row {
            children: &header,
            gap: 2,
        },
    ];
    let panes = [
        LayoutNode::Flow {
            children: &cards,
            column_gap: 2,
            row_gap: 3,
        },
        leaf(&mut scene, 4, 5),
        LayoutNode::Grid {
            children: &grid,
            columns: 17,
            gap: 2,
        },
    ];
    let position = SplitPosition::new(4_000)?;
    let children = [
        LayoutNode::Layer { children: &layers },
        LayoutNode::Split {
            axis: StripAxis::Horizontal,
            children: &panes,
            position: &position,
            minimum: [21, 42],
        },
    ];
    let root = LayoutNode::Column {
        children: &children,
        gap: 3,
    };
    let scale = Scale::new(1.25)?;
    let mut digest = 0xcbf2_9ce4_8422_2325;
    let start = Instant::now();
    match mode.as_str() {
        "measure" => {
            for _ in 0..loops {
                let layout = MeasuredLayout::measure(black_box(&root))?;
                mix(&mut digest, layout.preferred().width);
                mix(&mut digest, layout.preferred().height);
                black_box(layout);
            }
        }
        "arrange" => {
            let layout = MeasuredLayout::measure(&root)?;
            for i in 0..loops {
                position.set_basis_points((i % 7_001 + 1_500) as u16)?;
                let viewport = LogicalSize {
                    width: i % 1_213,
                    height: i % 563,
                };
                let placements = layout.arrange(black_box(viewport), scale)?;
                mix(&mut digest, placements.len() as u32);
                for p in &placements {
                    for edge in [p.bounds.left, p.bounds.top, p.bounds.right, p.bounds.bottom] {
                        mix(&mut digest, edge as u32);
                    }
                }
                black_box(placements);
            }
        }
        _ => return Err("expected measure or arrange".into()),
    }
    println!(
        "layout {mode} loops={loops} digest={digest:016x} elapsed-ns={}",
        start.elapsed().as_nanos()
    );
    Ok(())
}
