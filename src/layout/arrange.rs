//! Resolve measured rows, columns, flow and splits against an actual viewport.

use super::*;

impl Measured {
    pub(super) fn arrange(
        &self,
        geometry: &Geometry<'_>,
        rect: LogicalRect,
        scale: Scale,
        output: &mut Vec<Placement>,
    ) -> Result<(), LayoutError> {
        match &self.shape {
            Shape::Leaf(node) => output.push(Placement {
                node: *node,
                bounds: scale.pixel_rect(rect)?,
            }),
            Shape::Split {
                axis,
                children,
                minimum,
                share,
            } => {
                let children = children.items(geometry.nodes);
                let (mut start, length, divider) = match axis {
                    StripAxis::Horizontal => (
                        rect.left,
                        rect.right - rect.left,
                        children[1].preferred.width,
                    ),
                    StripAxis::Vertical => (
                        rect.top,
                        rect.bottom - rect.top,
                        children[1].preferred.height,
                    ),
                };
                let sizes = split::lengths(length, divider, *minimum, geometry.shares[*share]);
                #[cfg(feature = "widgets")]
                if let Some(metrics) = geometry.watches[*share].metrics.get() {
                    // The inverse drag mapping may probe any reachable edge,
                    // not only the one placed in this arrangement.
                    scale.edge(start + length)?;
                    geometry.split_metrics.borrow_mut().push((
                        metrics,
                        SplitGeometry {
                            start,
                            length,
                            divider,
                            minimum: *minimum,
                            scale,
                            arranged_share: geometry.shares[*share],
                        },
                    ));
                }
                for (child, size) in children.iter().zip(sizes) {
                    let end = start + size;
                    let span = match axis {
                        StripAxis::Horizontal => LogicalRect {
                            left: start,
                            right: end,
                            ..rect
                        },
                        StripAxis::Vertical => LogicalRect {
                            top: start,
                            bottom: end,
                            ..rect
                        },
                    };
                    child.arrange(geometry, span, scale, output)?;
                    start = end;
                }
            }
            Shape::Layer(children) => {
                for child in children.items(geometry.nodes) {
                    child.arrange(geometry, rect, scale, output)?;
                }
            }
            Shape::Flow {
                children,
                column_gap,
                row_gap,
            } => {
                let width = rect.right - rect.left;
                let children = children.items(geometry.nodes);
                let rows = flow_rows(geometry, children, width, *column_gap)?;
                let total =
                    measure_axis_items(rows.len(), rows.iter().map(|row| row.height), *row_gap)?;
                let count = rows.len() as u32;
                let desired = total - row_gap * count.saturating_sub(1);
                let bottom = rect.top + total.min(rect.bottom - rect.top);
                let mut spans = AxisCursor::new(count, desired, *row_gap, rect.top, bottom, None);
                for row in rows {
                    let (top, bottom) = spans.next(row.height);
                    let mut left = rect.left;
                    for (i, child) in children[row.from..row.to].iter().enumerate() {
                        if i != 0 {
                            left += column_gap;
                        }
                        let right = left + child.preferred.width.min(width);
                        child.arrange(
                            geometry,
                            LogicalRect {
                                left,
                                top,
                                right,
                                bottom,
                            },
                            scale,
                            output,
                        )?;
                        left = right;
                    }
                }
            }
            Shape::Tracks {
                children,
                tracks,
                columns,
                gap,
                stretch,
            } => {
                let children = children.items(geometry.nodes);
                let (widths, heights) = tracks.items(geometry.tracks).split_at(*columns);
                if widths.is_empty() {
                    return Ok(());
                }
                let stretch_index = |axis| {
                    stretch
                        .filter(|(kind, _)| *kind == axis)
                        .map(|(_, index)| index)
                };
                let columns = AxisCursor::for_tracks(
                    widths,
                    *gap,
                    rect.left,
                    rect.right,
                    stretch_index(StripAxis::Horizontal),
                );
                let responsive;
                let heights = if self.adaptive_height {
                    responsive =
                        heights_for_columns(geometry, children, widths, columns, heights.len())?;
                    measure_axis(&responsive, *gap)?;
                    &responsive
                } else {
                    heights
                };
                let mut rows = AxisCursor::for_tracks(
                    heights,
                    *gap,
                    rect.top,
                    rect.bottom,
                    stretch_index(StripAxis::Vertical),
                );
                for (row, &height) in children.chunks(widths.len()).zip(heights) {
                    let (top, bottom) = rows.next(height);
                    let mut columns = columns;
                    for (child, &width) in row.iter().zip(widths) {
                        let (left, right) = columns.next(width);
                        child.arrange(
                            geometry,
                            LogicalRect {
                                left,
                                top,
                                right,
                                bottom,
                            },
                            scale,
                            output,
                        )?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn height_for(
        &self,
        geometry: &Geometry<'_>,
        width: u32,
    ) -> Result<u32, LayoutError> {
        if !self.adaptive_height {
            return Ok(self.preferred.height);
        }
        match &self.shape {
            Shape::Split {
                axis: StripAxis::Horizontal,
                children,
                minimum,
                share,
            } => {
                let children = children.items(geometry.nodes);
                let widths = split::lengths(
                    width,
                    children[1].preferred.width,
                    *minimum,
                    geometry.shares[*share],
                );
                children
                    .iter()
                    .zip(widths)
                    .try_fold(0, |height, (child, w)| {
                        Ok(height.max(child.height_for(geometry, w)?))
                    })
            }
            Shape::Split {
                axis: StripAxis::Vertical,
                children,
                minimum,
                ..
            } => {
                let children = children.items(geometry.nodes);
                measure_axis(
                    &[
                        children[0].height_for(geometry, width)?.max(minimum[0]),
                        children[1].height_for(geometry, width)?,
                        children[2].height_for(geometry, width)?.max(minimum[1]),
                    ],
                    0,
                )
            }
            Shape::Layer(children) => children
                .items(geometry.nodes)
                .iter()
                .try_fold(0, |height, child| {
                    Ok(height.max(child.height_for(geometry, width)?))
                }),
            Shape::Flow {
                children,
                column_gap,
                row_gap,
            } => {
                let rows = flow_rows(geometry, children.items(geometry.nodes), width, *column_gap)?;
                measure_axis_items(rows.len(), rows.iter().map(|row| row.height), *row_gap)
            }
            Shape::Tracks {
                children,
                tracks,
                columns,
                gap,
                stretch,
            } => {
                let children = children.items(geometry.nodes);
                let (widths, heights) = tracks.items(geometry.tracks).split_at(*columns);
                let stretch = stretch
                    .filter(|(axis, _)| *axis == StripAxis::Horizontal)
                    .map(|(_, index)| index);
                let columns = AxisCursor::for_tracks(widths, *gap, 0, width, stretch);
                let heights =
                    heights_for_columns(geometry, children, widths, columns, heights.len())?;
                measure_axis(&heights, *gap)
            }
            Shape::Leaf(_) => Ok(self.preferred.height),
        }
    }
}

struct FlowRow {
    from: usize,
    to: usize,
    height: u32,
}

fn flow_rows(
    geometry: &Geometry<'_>,
    children: &[Measured],
    width: u32,
    gap: u32,
) -> Result<Vec<FlowRow>, LayoutError> {
    let mut rows = Vec::new();
    let mut from = 0;
    let mut used = 0u64;
    let mut height = 0;
    for (i, child) in children.iter().enumerate() {
        let child_width = child.preferred.width.min(width);
        let next = used + u64::from(gap) + u64::from(child_width);
        if i == from {
            used = u64::from(child_width);
        } else if next > u64::from(width) {
            rows.push(FlowRow {
                from,
                to: i,
                height,
            });
            from = i;
            height = 0;
            used = u64::from(child_width);
        } else {
            used = next;
        }
        height = height.max(child.height_for(geometry, child_width)?);
    }
    if from < children.len() {
        rows.push(FlowRow {
            from,
            to: children.len(),
            height,
        });
    }
    Ok(rows)
}

fn heights_for_columns(
    geometry: &Geometry<'_>,
    children: &[Measured],
    widths: &[u32],
    columns: AxisCursor,
    rows: usize,
) -> Result<Vec<u32>, LayoutError> {
    let mut heights = vec![0; rows];
    if !widths.is_empty() {
        for (row, height) in children.chunks(widths.len()).zip(&mut heights) {
            let mut columns = columns;
            for (child, &width) in row.iter().zip(widths) {
                let (left, right) = columns.next(width);
                *height = (*height).max(child.height_for(geometry, right - left)?);
            }
        }
    }
    Ok(heights)
}
