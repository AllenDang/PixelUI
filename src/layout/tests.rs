use super::*;
use crate::scene::{NodeSpec, Rgba, Scene};

fn node(scene: &mut Scene) -> NodeId {
    scene
        .insert(NodeSpec {
            parent: None,
            bounds: RectPx {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 255,
            },
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap()
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

fn scene() -> Scene {
    Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    })
    .unwrap()
}

#[test]
fn mixed_layout_preserves_preorder_and_edges_after_source_is_gone() {
    let mut scene = scene();
    let [back, title, tool, first, second, divider, a, b, c] =
        std::array::from_fn(|_| node(&mut scene));
    let position = SplitPosition::new(5_000).unwrap();
    let layout = {
        let header = [leaf(title, 4, 4), leaf(tool, 3, 4)];
        let layers = [
            leaf(back, 8, 4),
            LayoutNode::Row {
                children: &header,
                gap: 1,
            },
        ];
        let cards = [leaf(first, 5, 3), leaf(second, 4, 2)];
        let grid = [leaf(a, 3, 2), leaf(b, 2, 2), leaf(c, 3, 1)];
        let panes = [
            LayoutNode::Flow {
                children: &cards,
                column_gap: 1,
                row_gap: 1,
            },
            leaf(divider, 2, 2),
            LayoutNode::Grid {
                children: &grid,
                columns: 2,
                gap: 1,
            },
        ];
        let children = [
            LayoutNode::Layer { children: &layers },
            LayoutNode::Split {
                children: &panes,
                axis: StripAxis::Horizontal,
                position: &position,
                minimum: [3, 3],
            },
        ];
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &children,
            gap: 2,
        })
        .unwrap()
    };
    assert_eq!(
        layout.preferred(),
        LogicalSize {
            width: 18,
            height: 10
        }
    );
    let viewport = LogicalSize {
        width: 14,
        height: 15,
    };
    let scale = Scale::new(1.25).unwrap();
    let placements = layout.arrange(viewport, scale).unwrap();
    let expected = [
        (back, [0, 0, 18, 8]),
        (title, [0, 0, 9, 8]),
        (tool, [10, 0, 18, 8]),
        (first, [0, 10, 6, 14]),
        (second, [0, 15, 5, 18]),
        (divider, [8, 10, 10, 19]),
        (a, [10, 10, 14, 15]),
        (b, [15, 10, 18, 15]),
        (c, [10, 16, 14, 19]),
    ];
    assert_eq!(placements.len(), expected.len());
    for (actual, (node, [left, top, right, bottom])) in placements.iter().zip(expected) {
        assert_eq!(
            *actual,
            Placement {
                node,
                bounds: RectPx {
                    left,
                    top,
                    right,
                    bottom
                }
            }
        );
    }
    position.set_basis_points(7_000).unwrap();
    assert!(layout.needs_arrangement());
    // A newer desired position must not change a previous sample during
    // recursive reflow, nor should placing that sample acknowledge the change.
    let sampled = layout.arena.geometry(&[5_000]);
    let mut previous = Vec::new();
    sampled.nodes[0]
        .arrange(
            &sampled,
            LogicalRect {
                left: 0,
                top: 0,
                right: viewport.width,
                bottom: viewport.height,
            },
            scale,
            &mut previous,
        )
        .unwrap();
    assert_eq!(previous, placements);
    let oversized = LogicalSize {
        width: u32::MAX,
        ..viewport
    };
    assert_eq!(
        layout.arrange(oversized, scale),
        Err(LayoutError::GeometryOverflow)
    );
    assert!(layout.needs_arrangement());
    let resized = layout.arrange(viewport, scale).unwrap();
    assert_eq!(resized[5].node, divider);
    assert!(resized[5].bounds.left > placements[5].bounds.left);
    assert!(!layout.needs_arrangement());
}

#[test]
fn more_than_four_split_samples_keep_their_distinct_order() {
    let mut scene = scene();
    let panes: [_; 5] =
        std::array::from_fn(|_| std::array::from_fn(|_| leaf(node(&mut scene), 2, 3)));
    let positions =
        [1_000, 2_000, 3_000, 4_000, 5_000].map(|share| SplitPosition::new(share).unwrap());
    let splits: Vec<_> = panes
        .iter()
        .zip(&positions)
        .map(|(children, position)| LayoutNode::Split {
            axis: StripAxis::Horizontal,
            children,
            position,
            minimum: [0, 0],
        })
        .collect();
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &splits,
        gap: 0,
    })
    .unwrap();
    let viewport = LogicalSize {
        width: 102,
        height: 30,
    };
    let scale = Scale::new(1.0).unwrap();
    let before = layout.arrange(viewport, scale).unwrap();
    assert_eq!(
        before
            .chunks_exact(3)
            .map(|panes| panes[1].bounds.left)
            .collect::<Vec<_>>(),
        [10, 20, 30, 40, 50]
    );
    positions[4].set_basis_points(6_000).unwrap();
    assert!(layout.needs_arrangement());
    let after = layout.arrange(viewport, scale).unwrap();
    assert_eq!(&after[..12], &before[..12]);
    assert_eq!(after[13].bounds.left, 60);
    assert!(!layout.needs_arrangement());
}

#[test]
fn split_rearranges_on_shared_changes_and_respects_minimums_at_fractional_dpi() {
    let mut scene = scene();
    let children = [
        leaf(node(&mut scene), 60, 40),
        leaf(node(&mut scene), 8, 40),
        leaf(node(&mut scene), 40, 40),
    ];
    let position = SplitPosition::new(2_500).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Split {
        axis: StripAxis::Horizontal,
        children: &children,
        position: &position,
        minimum: [50, 40],
    })
    .unwrap();
    let viewport = LogicalSize {
        width: 200,
        height: 50,
    };
    let scale = Scale::new(1.25).unwrap();
    let arrange = || layout.arrange(viewport, scale).unwrap();
    let first = arrange();
    assert_eq!(
        (
            first[0].bounds.right,
            first[1].bounds.left,
            first[1].bounds.right
        ),
        (63, 63, 73)
    );
    assert!(!layout.needs_arrangement());
    assert!(position.set_basis_points(7_500).unwrap());
    assert!(layout.needs_arrangement());
    assert!(layout.arrange(viewport, Scale::new(1e12).unwrap()).is_err());
    assert!(layout.needs_arrangement());
    let last = arrange();
    assert_eq!(
        (
            last[1].bounds.left,
            last[2].bounds.left,
            last[2].bounds.right
        ),
        (180, 190, 250)
    );
    assert!(!layout.needs_arrangement());
    assert!(position.set_basis_points(10_001).is_err());
    let cramped = layout
        .arrange(
            LogicalSize {
                width: 40,
                height: 50,
            },
            Scale::new(1.).unwrap(),
        )
        .unwrap();
    assert_eq!(
        (
            cramped[1].bounds.left,
            cramped[2].bounds.left,
            cramped[2].bounds.right
        ),
        (17, 25, 40)
    );
}

#[test]
fn viewport_negotiation_and_placement_share_one_split_sample() {
    let mut scene = scene();
    let cards = [
        leaf(node(&mut scene), 30, 20),
        leaf(node(&mut scene), 30, 20),
    ];
    let children = [
        LayoutNode::Flow {
            children: &cards,
            column_gap: 2,
            row_gap: 2,
        },
        leaf(node(&mut scene), 4, 0),
        leaf(node(&mut scene), 16, 16),
    ];
    let position = SplitPosition::new(7_500).unwrap();
    let layout = MeasuredLayout::measure(&LayoutNode::Split {
        axis: StripAxis::Horizontal,
        children: &children,
        position: &position,
        minimum: [0, 0],
    })
    .unwrap();
    let scale = Scale::new(1.).unwrap();
    let (first, ()) = layout
        .arrange_in(scale, |height_for| {
            assert_eq!(height_for(100)?, 20);
            assert!(position.set_basis_points(2_500)?);
            assert_eq!(height_for(100)?, 20);
            Ok((
                LogicalSize {
                    width: 100,
                    height: 20,
                },
                (),
            ))
        })
        .unwrap();
    assert_eq!(first[0].bounds.top, first[1].bounds.top);
    assert!(layout.needs_arrangement());
    let (next, ()) = layout
        .arrange_in(scale, |height_for| {
            Ok((
                LogicalSize {
                    width: 100,
                    height: height_for(100)?,
                },
                (),
            ))
        })
        .unwrap();
    assert_eq!(next[1].bounds.top, 22);
    assert!(!layout.needs_arrangement());
}

#[test]
fn flow_wraps_a_nested_column_at_fractional_scales_without_losing_focus() {
    let mut scene = scene();
    let ids = [
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
    ];
    let cards = [leaf(ids[0], 6, 4), leaf(ids[1], 6, 7), leaf(ids[2], 5, 5)];
    let children = [
        LayoutNode::Flow {
            children: &cards,
            column_gap: 1,
            row_gap: 2,
        },
        leaf(ids[3], 4, 3),
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 2,
    })
    .unwrap();
    assert_eq!(
        layout.preferred(),
        LogicalSize {
            width: 19,
            height: 12
        }
    );
    for factor in [1., 1.25, 2.] {
        let scale = Scale::new(factor).unwrap();
        let px = |left, top, right, bottom| {
            scale
                .pixel_rect(LogicalRect {
                    left,
                    top,
                    right,
                    bottom,
                })
                .unwrap()
        };
        let wide = layout
            .arrange(
                LogicalSize {
                    width: 20,
                    height: 12,
                },
                scale,
            )
            .unwrap();
        assert_eq!(wide[2].bounds, px(14, 0, 19, 7));
        assert_eq!(wide[3].bounds, px(0, 9, 20, 12));
        scene
            .apply_arrangement(px(0, 0, 20, 12), wide.iter().map(|p| (p.node, p.bounds)))
            .unwrap();
        scene.set_focus(Some(ids[2])).unwrap();
        let thin = layout
            .arrange(
                LogicalSize {
                    width: 12,
                    height: 18,
                },
                scale,
            )
            .unwrap();
        assert_eq!(thin.iter().map(|p| p.node).collect::<Vec<_>>(), ids);
        assert_eq!(thin[0].bounds, px(0, 0, 6, 4));
        assert_eq!(thin[1].bounds, px(0, 6, 6, 13));
        assert_eq!(thin[2].bounds, px(7, 6, 12, 13));
        assert_eq!(thin[3].bounds, px(0, 15, 12, 18));
        scene
            .apply_arrangement(px(0, 0, 12, 18), thin.iter().map(|p| (p.node, p.bounds)))
            .unwrap();
        assert_eq!(scene.focus(), Some(ids[2]));
    }
}

#[test]
fn flow_shrinks_oversize_cards_and_handles_zero_space() {
    let mut scene = scene();
    let cards = [
        leaf(node(&mut scene), 70, 10),
        leaf(node(&mut scene), 4, 10),
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Flow {
        children: &cards,
        column_gap: 4,
        row_gap: 3,
    })
    .unwrap();
    let scale = Scale::new(1.).unwrap();
    let fitted = layout
        .arrange(
            LogicalSize {
                width: 8,
                height: 30,
            },
            scale,
        )
        .unwrap();
    assert_eq!(
        fitted[0].bounds,
        RectPx {
            left: 0,
            top: 0,
            right: 8,
            bottom: 10
        }
    );
    assert_eq!(
        fitted[1].bounds,
        RectPx {
            left: 0,
            top: 13,
            right: 4,
            bottom: 23
        }
    );
    let empty = layout
        .arrange(
            LogicalSize {
                width: 0,
                height: 0,
            },
            scale,
        )
        .unwrap();
    assert!(empty.iter().all(|p| p.bounds
        == RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0
        }));
}

#[test]
fn fractional_dpi_uses_shared_edges_and_safe_round_trips() {
    let scale = Scale::new(1.25).unwrap();
    let left = scale
        .pixel_rect(LogicalRect {
            left: 0,
            top: 0,
            right: 3,
            bottom: 4,
        })
        .unwrap();
    let right = scale
        .pixel_rect(LogicalRect {
            left: 3,
            top: 0,
            right: 6,
            bottom: 4,
        })
        .unwrap();
    assert_eq!((left.right, right.left, right.right), (4, 4, 8));
    assert_eq!(
        scale
            .logical_size(ExtentPx {
                width: 8,
                height: 5
            })
            .unwrap(),
        LogicalSize {
            width: 6,
            height: 4
        }
    );
    assert_eq!(Scale::new(f64::NAN), Err(LayoutError::InvalidScale));
    assert_eq!(Scale::new(-1.0), Err(LayoutError::InvalidScale));
    assert_eq!(
        Scale::new(2.0).unwrap().pixel_rect(LogicalRect {
            right: i32::MAX as u32,
            ..LogicalRect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0
            }
        }),
        Err(LayoutError::GeometryOverflow)
    );
}

#[test]
fn strips_keep_toolbars_and_sidebar_preferred_while_workspace_grows() {
    let mut scene = scene();
    let (top, canvas, shelf, footer) = (
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
    );
    let body = [leaf(canvas, 100, 80), leaf(shelf, 52, 80)];
    let children = [
        leaf(top, 156, 24),
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            children: &body,
            gap: 4,
            stretch_child: 0,
        },
        leaf(footer, 156, 16),
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children: &children,
        gap: 4,
        stretch_child: 1,
    })
    .unwrap();
    for factor in [1., 1.25, 2.] {
        let pixels = |logical: f64| (logical * factor).round() as i32;
        let scale = Scale::new(factor).unwrap();
        let arranged = layout
            .arrange(
                LogicalSize {
                    width: 300,
                    height: 260,
                },
                scale,
            )
            .unwrap();
        let [header, canvas, sidebar, footer] = arranged.as_slice() else {
            panic!("expected four arranged nodes");
        };
        assert_eq!(header.bounds.bottom, pixels(24.));
        assert_eq!(
            (canvas.bounds.top, canvas.bounds.right, canvas.bounds.bottom),
            (pixels(28.), pixels(244.), pixels(240.))
        );
        assert_eq!(
            (sidebar.bounds.left, sidebar.bounds.right),
            (pixels(248.), pixels(300.))
        );
        assert_eq!(
            (footer.bounds.top, footer.bounds.bottom),
            (pixels(244.), pixels(260.))
        );
        let tiny = layout
            .arrange(
                LogicalSize {
                    width: 1,
                    height: 1,
                },
                scale,
            )
            .unwrap();
        assert!(
            tiny.iter().all(|item| item.bounds.left <= item.bounds.right
                && item.bounds.top <= item.bounds.bottom)
        );
    }
    assert!(matches!(
        MeasuredLayout::measure(&LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &children,
            gap: 4,
            stretch_child: 3
        }),
        Err(LayoutError::InvalidStretchChild {
            index: 3,
            children: 3
        })
    ));
}

#[test]
fn measures_row_then_shrinks_and_expands_without_losing_pixels() {
    let mut scene = scene();
    let a = node(&mut scene);
    let b = node(&mut scene);
    let children = [leaf(a, 20, 13), leaf(b, 30, 7)];
    let layout = MeasuredLayout::measure(&LayoutNode::Row {
        children: &children,
        gap: 2,
    })
    .unwrap();
    assert_eq!(
        layout.preferred(),
        LogicalSize {
            width: 52,
            height: 13
        }
    );
    let scale = Scale::new(1.0).unwrap();
    let small = layout
        .arrange(
            LogicalSize {
                width: 27,
                height: 10,
            },
            scale,
        )
        .unwrap();
    assert_eq!(
        (
            small[0].bounds.right,
            small[1].bounds.left,
            small[1].bounds.right
        ),
        (10, 12, 27)
    );
    let large = layout
        .arrange(
            LogicalSize {
                width: 57,
                height: 10,
            },
            scale,
        )
        .unwrap();
    assert_eq!(
        (
            large[0].bounds.right,
            large[1].bounds.left,
            large[1].bounds.right
        ),
        (23, 25, 57)
    );
    let tiny = layout
        .arrange(
            LogicalSize {
                width: 1,
                height: 0,
            },
            scale,
        )
        .unwrap();
    assert_eq!(
        (
            tiny[0].bounds.right,
            tiny[1].bounds.left,
            tiny[1].bounds.right
        ),
        (0, 1, 1)
    );
}

#[test]
fn nested_grid_tracks_measure_column_and_row_maxima() {
    let mut scene = scene();
    let ids = [
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
        node(&mut scene),
    ];
    let column = [leaf(ids[1], 6, 7), leaf(ids[2], 8, 3)];
    let children = [
        leaf(ids[0], 10, 6),
        LayoutNode::Column {
            children: &column,
            gap: 1,
        },
        leaf(ids[3], 12, 4),
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Grid {
        children: &children,
        columns: 2,
        gap: 2,
    })
    .unwrap();
    assert_eq!(
        layout.preferred(),
        LogicalSize {
            width: 22,
            height: 17
        }
    );
    let placements = layout
        .arrange(layout.preferred(), Scale::new(1.0).unwrap())
        .unwrap();
    assert_eq!(
        placements
            .iter()
            .map(|placement| placement.node)
            .collect::<Vec<_>>(),
        ids
    );
    assert_eq!(
        placements[1].bounds,
        RectPx {
            left: 14,
            top: 0,
            right: 22,
            bottom: 7
        }
    );
    assert_eq!(
        placements[2].bounds,
        RectPx {
            left: 14,
            top: 8,
            right: 22,
            bottom: 11
        }
    );
    assert_eq!(placements[3].bounds.top, 13);
}

#[test]
fn validates_duplicates_columns_and_preferred_overflow() {
    let mut scene = scene();
    let a = node(&mut scene);
    let b = node(&mut scene);
    assert!(matches!(
        MeasuredLayout::measure(&LayoutNode::Grid {
            children: &[],
            columns: 0,
            gap: 0
        }),
        Err(LayoutError::ZeroGridColumns)
    ));
    assert!(
        matches!(MeasuredLayout::measure(&LayoutNode::Row { children: &[leaf(a, 1, 1), leaf(a, 2, 2)], gap: 0 }), Err(LayoutError::DuplicateNode { node }) if node == a)
    );
    assert!(matches!(
        MeasuredLayout::measure(&LayoutNode::Row {
            children: &[leaf(a, u32::MAX, 1), leaf(b, 2, 2)],
            gap: 0
        }),
        Err(LayoutError::GeometryOverflow)
    ));
    let empty = MeasuredLayout::measure(&LayoutNode::Grid {
        children: &[],
        columns: 5,
        gap: 100,
    })
    .unwrap();
    assert_eq!(empty.preferred(), LogicalSize::default());
    assert!(
        empty
            .arrange(
                LogicalSize {
                    width: 100,
                    height: 100
                },
                Scale::new(1.0).unwrap()
            )
            .unwrap()
            .is_empty()
    );
}
