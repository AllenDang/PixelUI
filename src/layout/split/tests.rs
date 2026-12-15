use super::*;

#[test]
fn split_gestures_match_enumerated_nonempty_divider_edges() {
    for factor in [0.11, 0.5, 0.75, 1.25, 2.] {
        for (start, length, divider, minimum) in [
            (0, 10, 1, [0, 0]),
            (1, 16, 1, [0, 0]),
            (1, 16, 5, [3, 2]),
            (5, 21, 2, [13, 10]),
            (3, 30, 2, [0, 6]),
            (9, 9, 0, [0, 0]),
        ] {
            let scale = crate::layout::Scale::new(factor).unwrap();
            let mut geometry = SplitGeometry {
                start,
                length,
                divider,
                minimum,
                scale,
                arranged_share: 0,
            };
            let mut edges = Vec::new();
            for share in 0..=TOTAL {
                let [before, grip, _] = lengths(length, divider, minimum, share);
                let left = i64::from(scale.edge(start + before).unwrap());
                let right = i64::from(scale.edge(start + before + grip).unwrap());
                if left < right && edges.last().is_none_or(|(_, edge)| *edge != left) {
                    edges.push((share, left));
                }
            }
            for &(current, x) in &edges {
                geometry.arranged_share = current;
                #[cfg(feature = "accessibility")]
                {
                    let (min, max) = geometry.accessible_range().unwrap();
                    let value = geometry.accessible_share(current);
                    assert!((min..=max).contains(&value));
                    assert!(geometry.usable(value));
                    assert_eq!(geometry.edge(value), x);
                    assert_eq!(geometry.set_visible_share(current, value), None);
                }
                for delta in [500, -500] {
                    let advances = |next| if delta > 0 { next > x } else { next < x };
                    let step = geometry.step(current, delta);
                    assert_eq!(
                        step.is_some(),
                        edges.iter().any(|&(_, edge)| advances(edge))
                    );
                    if let Some(next) = step {
                        assert!(advances(geometry.edge(next)));
                        assert!(geometry.trailing_edge(next) > geometry.edge(next));
                    }
                }
                let translated_x = x + 9;
                for goal in -1..=i64::from(scale.edge(start + length).unwrap()) + 1 {
                    let best_distance = edges
                        .iter()
                        .map(|&(_, edge)| edge.abs_diff(goal))
                        .min()
                        .unwrap();
                    let drag = geometry.drag(translated_x, goal + 9, current);
                    assert_eq!(drag.is_some(), best_distance < x.abs_diff(goal));
                    if let Some(next) = drag {
                        assert_eq!(geometry.edge(next).abs_diff(goal), best_distance);
                        assert!(geometry.trailing_edge(next) > geometry.edge(next));
                    }
                }
            }
        }
    }
}
