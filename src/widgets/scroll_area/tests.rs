use super::*;
use crate::{
    layout::LayoutNode,
    raster::ExtentPx,
    scene::{NodeSpec, Rgba},
};

fn rect(width: i32, height: i32) -> RectPx {
    RectPx {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    }
}

fn fixture() -> (Scene, NodeId, ScrollArea, Vec<NodeId>) {
    let mut scene = Scene::new(rect(400, 400)).unwrap();
    let mut add = |parent, bounds| {
        scene
            .insert(NodeSpec {
                parent,
                bounds,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 255,
                },
                visible: true,
                hit_testable: true,
                focusable: false,
            })
            .unwrap()
    };
    let pane = add(None, rect(99, 35));
    let clip = add(Some(pane), rect(0, 0));
    let nodes: Vec<_> = (0..3).map(|_| add(Some(clip), rect(0, 0))).collect();
    let leaves: Vec<_> = nodes
        .iter()
        .map(|&node| LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 32,
                height: 18,
            },
        })
        .collect();
    let layout = MeasuredLayout::measure(&LayoutNode::Flow {
        children: &leaves,
        column_gap: 4,
        row_gap: 4,
    })
    .unwrap();
    (scene, pane, ScrollArea::new(clip, layout), nodes)
}

#[test]
fn wider_body_unwraps_content_and_discards_the_old_scroll_offset() {
    let (mut scene, pane, area, nodes) = fixture();
    let mut area = area.with_width_reflow(64);
    area.arrange(&mut scene, pane, 1.).unwrap();
    let narrow = area.tracks(rect(99, 35), 1.);
    assert_eq!(
        narrow.size.viewport,
        ExtentPx {
            width: 92,
            height: 35
        }
    );
    assert_eq!(
        [narrow.size.content_width, narrow.size.content_height],
        [92, 40]
    );
    assert!(narrow.bars[0].is_some() && narrow.bars[1].is_none());
    assert_eq!(scene.widget_bounds(nodes[2]).unwrap().top, 22);
    assert!(area.offset.scroll(narrow.size, 0, 5));
    area.arrange(&mut scene, pane, 1.).unwrap();
    assert_eq!(scene.widget_bounds(nodes[2]).unwrap().top, 17);

    scene.set_bounds(pane, rect(120, 35)).unwrap();
    area.arrange(&mut scene, pane, 1.).unwrap();
    let wide = area.tracks(rect(120, 35), 1.);
    assert!(wide.bars.iter().all(Option::is_none));
    assert_eq!(scene.widget_bounds(nodes[2]).unwrap().top, 0);

    scene.set_bounds(pane, rect(99, 35)).unwrap();
    area.arrange(&mut scene, pane, 1.).unwrap();
    assert_eq!(scene.widget_bounds(nodes[2]).unwrap().top, 22);
}

#[test]
fn a_vertical_bar_can_trigger_the_minimum_width_bar() {
    let (mut scene, pane, area, _) = fixture();
    let mut area = area.with_width_reflow(104).with_stretched_height();
    scene.set_bounds(pane, rect(107, 15)).unwrap();
    area.arrange(&mut scene, pane, 1.).unwrap();
    let tracks = area.tracks(rect(107, 15), 1.);
    assert_eq!(
        tracks.size.viewport,
        ExtentPx {
            width: 100,
            height: 8
        }
    );
    assert_eq!(
        [tracks.size.content_width, tracks.size.content_height],
        [104, 18]
    );
    assert!(tracks.bars.iter().all(Option::is_some));
}

#[test]
fn fractional_scale_does_not_turn_fitted_rounding_into_an_overflow_bar() {
    let (mut scene, pane, area, _) = fixture();
    let mut area = area.with_width_reflow(64).with_stretched_height();
    let bounds = rect(102, 202);
    scene.set_bounds(pane, bounds).unwrap();
    area.arrange(&mut scene, pane, 1.25).unwrap();
    let tracks = area.tracks(bounds, 1.25);
    // Rounding the logical viewport back to physical pixels gives 103 × 203.
    // The scrollbar negotiation uses the actual allocated physical body.
    assert_eq!(tracks.body, bounds);
    assert_eq!(
        [tracks.size.content_width, tracks.size.content_height],
        [102, 202]
    );
    assert!(tracks.bars.iter().all(Option::is_none));
}

#[test]
fn programmatic_offset_clamps_and_moves_the_real_children() {
    let (mut scene, pane, area, nodes) = fixture();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    widgets
        .bind(
            &scene,
            pane,
            Widget::ScrollArea(Box::new(area.with_width_reflow(64))),
        )
        .unwrap();
    assert_eq!(widgets.scroll_area_offset(&scene, pane), None);
    let request = crate::widgets::ScrollOffsetPx {
        x: u64::MAX,
        y: u64::MAX,
    };
    assert!(
        widgets
            .set_scroll_area_offset(&mut scene, pane, request)
            .unwrap()
    );
    assert_eq!(
        widgets.scroll_area_offset(&scene, pane),
        Some(crate::widgets::ScrollOffsetPx { x: 0, y: 5 })
    );
    widgets.reflow_scroll_areas(&mut scene, 1.).unwrap();
    assert_eq!(scene.widget_bounds(nodes[2]).unwrap().top, 17);
    let _ = scene.take_damage();
    assert!(
        !widgets
            .set_scroll_area_offset(&mut scene, pane, request)
            .unwrap()
    );
    assert!(!scene.has_damage());
}
