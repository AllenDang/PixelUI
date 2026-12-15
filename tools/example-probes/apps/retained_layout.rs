use pixelui::layout::{LayoutNode, LogicalRect, LogicalSize, MeasuredLayout, Scale};
use pixelui::raster::ExtentPx;
use pixelui::scene::{NodeSpec, RectPx, Rgba, Scene};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scale = Scale::new(1.25)?;
    let viewport = scale.logical_size(ExtentPx {
        width: 100,
        height: 50,
    })?;
    let pixels = scale.pixel_rect(LogicalRect {
        left: 0,
        top: 0,
        right: viewport.width,
        bottom: viewport.height,
    })?;
    let mut scene = Scene::new(pixels)?;
    let spec = NodeSpec {
        parent: None,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fill: Rgba {
            red: 27,
            green: 110,
            blue: 245,
            alpha: 255,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    };
    let preferred = LogicalSize {
        width: 30,
        height: 20,
    };
    let children = [
        LayoutNode::Leaf {
            node: scene.insert(spec)?,
            preferred,
        },
        LayoutNode::Leaf {
            node: scene.insert(spec)?,
            preferred,
        },
    ];
    let measured = MeasuredLayout::measure(&LayoutNode::Row {
        children: &children,
        gap: 0,
    })?;
    assert_eq!(measured.preferred().width, 60);
    let placements = measured.arrange(viewport, scale)?;
    assert_eq!(placements[0].bounds.right, placements[1].bounds.left);
    for placement in placements {
        scene.set_bounds(placement.node, placement.bounds)?;
    }
    assert_eq!(scene.paint_commands().len(), 2);
    Ok(())
}
