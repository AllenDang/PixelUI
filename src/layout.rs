//! Deterministic logical measurement and physical arrangement of retained node IDs.

use std::fmt;

use crate::{
    node_map::NumericIndex,
    raster::ExtentPx,
    scene::{NodeId, RectPx},
};

mod split;
pub use split::SplitPosition;
use split::SplitWatch;

const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogicalSize {
    pub width: u32,
    pub height: u32,
}

/// Half-open logical coordinates relative to the window's content origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogicalRect {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale(f64);

impl Scale {
    pub fn new(factor: f64) -> Result<Self, LayoutError> {
        if factor.is_finite() && factor > 0.0 {
            Ok(Self(factor))
        } else {
            Err(LayoutError::InvalidScale)
        }
    }

    /// Rounds each absolute edge, not each width. Adjacent rects share a pixel edge.
    pub fn pixel_rect(self, rect: LogicalRect) -> Result<RectPx, LayoutError> {
        if rect.left > rect.right || rect.top > rect.bottom {
            return Err(LayoutError::InvertedRect);
        }
        Ok(RectPx {
            left: self.edge(rect.left)?,
            top: self.edge(rect.top)?,
            right: self.edge(rect.right)?,
            bottom: self.edge(rect.bottom)?,
        })
    }

    /// Nearest logical dimensions for a native content area. The scene viewport clips
    /// any rounding difference between the arranged result and the actual surface.
    pub fn logical_size(self, extent: ExtentPx) -> Result<LogicalSize, LayoutError> {
        let dimension = |px| {
            let logical = (f64::from(px) / self.0).round();
            if logical <= f64::from(u32::MAX) {
                Ok(logical as u32)
            } else {
                Err(LayoutError::GeometryOverflow)
            }
        };
        Ok(LogicalSize {
            width: dimension(extent.width)?,
            height: dimension(extent.height)?,
        })
    }

    fn edge(self, value: u32) -> Result<i32, LayoutError> {
        let value = (f64::from(value) * self.0).round();
        if value <= f64::from(i32::MAX) {
            Ok(value as i32)
        } else {
            Err(LayoutError::GeometryOverflow)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripAxis {
    Horizontal,
    Vertical,
}

pub enum LayoutNode<'a> {
    Leaf {
        node: NodeId,
        preferred: LogicalSize,
    },
    Row {
        children: &'a [Self],
        gap: u32,
    },
    Column {
        children: &'a [Self],
        gap: u32,
    },
    /// A row or column whose surplus goes only to `stretch_child` (zero-based).
    /// Useful for keeping toolbars narrow while a canvas or list gets more room.
    Strip {
        axis: StripAxis,
        children: &'a [Self],
        gap: u32,
        stretch_child: usize,
    },
    /// Children fill tracks row-first; one gap size is used on both axes.
    Grid {
        children: &'a [Self],
        columns: u32,
        gap: u32,
    },
    /// Greedy, left-to-right rows at preferred child widths, reflowed on resize.
    /// Oversize children occupy a row by themselves and shrink to fit it.
    Flow {
        children: &'a [Self],
        column_gap: u32,
        row_gap: u32,
    },
    /// Assign the same rectangle to independent children; their scene parents
    /// and visibility determine clipping, paint order, and input eligibility.
    Layer {
        children: &'a [Self],
    },
    /// Leading pane, divider, trailing pane, in that order. The divider retains
    /// its preferred thickness; minimums and positions are measured on `axis`.
    Split {
        axis: StripAxis,
        children: &'a [Self; 3],
        position: &'a SplitPosition,
        minimum: [u32; 2],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    InvalidScale,
    InvertedRect,
    GeometryOverflow,
    ZeroGridColumns,
    InvalidStretchChild { index: usize, children: usize },
    InvalidSplitShare,
    InvalidSplitDivider,
    SharedSplitPosition,
    TooDeep,
    DuplicateNode { node: NodeId },
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for LayoutError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub node: NodeId,
    pub bounds: RectPx,
}

/// The measurement is independent of window size and is reusable on resize/scale changes.
pub struct MeasuredLayout {
    arena: Arena,
    leaf_count: usize,
    splits: Vec<SplitWatch>,
}

impl MeasuredLayout {
    pub fn measure(root: &LayoutNode<'_>) -> Result<Self, LayoutError> {
        let mut measure = Measure::default();
        measure.siblings(std::slice::from_ref(root), 0)?;
        Ok(Self {
            arena: measure.arena,
            leaf_count: measure.ids.len(),
            splits: measure.splits,
        })
    }

    pub fn preferred(&self) -> LogicalSize {
        self.arena.nodes[0].preferred
    }

    pub(crate) fn leaf_nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.arena.nodes.iter().filter_map(|node| match node.shape {
            Shape::Leaf(id) => Some(id),
            _ => None,
        })
    }

    /// Whether a shared split position changed since the last successful arrangement.
    pub fn needs_arrangement(&self) -> bool {
        self.splits.iter().any(SplitWatch::pending)
    }

    /// Stretch into surplus space; when constrained, shrink tracks proportionally.
    /// Gaps are reduced only if the available extent is smaller than the gap budget.
    pub fn arrange(
        &self,
        viewport: LogicalSize,
        scale: Scale,
    ) -> Result<Vec<Placement>, LayoutError> {
        self.arrange_in(scale, |_| Ok((viewport, ())))
            .map(|(placements, ())| placements)
    }

    /// Size a viewport and place its nodes using one sample of the split
    /// positions. Only a successful placement acknowledges that sample.
    pub(crate) fn arrange_in<T>(
        &self,
        scale: Scale,
        choose: impl FnOnce(
            &dyn Fn(u32) -> Result<u32, LayoutError>,
        ) -> Result<(LogicalSize, T), LayoutError>,
    ) -> Result<(Vec<Placement>, T), LayoutError> {
        let mut placements = Vec::with_capacity(self.leaf_count);
        // A shared split may move on another thread. Measure responsive rows,
        // place panes, and acknowledge only the same sampled positions.
        let mut inline = [0; 4];
        let overflow;
        let shares = if self.splits.len() > inline.len() {
            overflow = self
                .splits
                .iter()
                .map(SplitWatch::current)
                .collect::<Vec<_>>();
            &overflow[..]
        } else {
            let shares = &mut inline[..self.splits.len()];
            for (sample, watch) in shares.iter_mut().zip(&self.splits) {
                *sample = watch.current();
            }
            &*shares
        };
        let geometry = self.arena.geometry(shares);
        let (viewport, data) = choose(&|width| geometry.nodes[0].height_for(&geometry, width))?;
        let rect = LogicalRect {
            left: 0,
            top: 0,
            right: viewport.width,
            bottom: viewport.height,
        };
        geometry.nodes[0].arrange(&geometry, rect, scale, &mut placements)?;
        for (watch, &basis_points) in self.splits.iter().zip(shares) {
            watch.observed(basis_points);
        }
        Ok((placements, data))
    }
}

#[derive(Default)]
struct Arena {
    nodes: Vec<Measured>,
    tracks: Vec<u32>,
}

impl Arena {
    fn geometry<'a>(&'a self, shares: &'a [u16]) -> Geometry<'a> {
        Geometry {
            nodes: &self.nodes,
            tracks: &self.tracks,
            shares,
        }
    }
}

struct Geometry<'a> {
    nodes: &'a [Measured],
    tracks: &'a [u32],
    shares: &'a [u16],
}

// Only immediate siblings are contiguous; their subtrees may be anywhere
// later in the arena. No self-references survive growth during measurement.
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    len: usize,
}

impl Span {
    fn items<T>(self, arena: &[T]) -> &[T] {
        &arena[self.start..self.start + self.len]
    }
}

struct Measured {
    preferred: LogicalSize,
    adaptive_height: bool,
    shape: Shape,
}

enum Shape {
    Leaf(NodeId),
    Tracks {
        children: Span,
        tracks: Span,
        columns: usize,
        gap: u32,
        stretch: Option<(StripAxis, usize)>,
    },
    Flow {
        children: Span,
        column_gap: u32,
        row_gap: u32,
    },
    Layer(Span),
    Split {
        axis: StripAxis,
        children: Span,
        minimum: [u32; 2],
        share: usize,
    },
}

#[derive(Default)]
struct Measure {
    arena: Arena,
    ids: NumericIndex,
    splits: Vec<SplitWatch>,
}

impl Measure {
    fn siblings(&mut self, nodes: &[LayoutNode<'_>], depth: usize) -> Result<Span, LayoutError> {
        let span = Span {
            start: self.arena.nodes.len(),
            len: nodes.len(),
        };
        self.arena
            .nodes
            .resize_with(span.start + span.len, || Measured {
                preferred: LogicalSize::default(),
                adaptive_height: false,
                shape: Shape::Layer(Span { start: 0, len: 0 }),
            });
        for (index, node) in nodes.iter().enumerate() {
            let measured = self.node(node, depth)?;
            self.arena.nodes[span.start + index] = measured;
        }
        Ok(span)
    }

    fn node(&mut self, node: &LayoutNode<'_>, depth: usize) -> Result<Measured, LayoutError> {
        if depth > MAX_DEPTH {
            return Err(LayoutError::TooDeep);
        }
        let (children, columns, gap, stretch) = match *node {
            LayoutNode::Leaf { node, preferred } => {
                if self
                    .ids
                    .insert(node.storage_key(), self.ids.len())
                    .is_some()
                {
                    return Err(LayoutError::DuplicateNode { node });
                }
                return Ok(Measured {
                    preferred,
                    adaptive_height: false,
                    shape: Shape::Leaf(node),
                });
            }
            LayoutNode::Row { children, gap } => (children, children.len().max(1), gap, None),
            LayoutNode::Column { children, gap } => (children, 1, gap, None),
            LayoutNode::Split {
                axis,
                children,
                position,
                minimum,
            } => {
                if self.splits.iter().any(|watch| watch.tracks(position)) {
                    return Err(LayoutError::SharedSplitPosition);
                }
                let share = self.splits.len();
                self.splits.push(SplitWatch::new(position));
                let span = self.siblings(children, depth + 1)?;
                let children = span.items(&self.arena.nodes);
                let axis_size = |size: LogicalSize| {
                    if axis == StripAxis::Horizontal {
                        size.width
                    } else {
                        size.height
                    }
                };
                let thickness = axis_size(children[1].preferred);
                if thickness == 0 {
                    return Err(LayoutError::InvalidSplitDivider);
                }
                let length = measure_axis(
                    &[
                        axis_size(children[0].preferred).max(minimum[0]),
                        thickness,
                        axis_size(children[2].preferred).max(minimum[1]),
                    ],
                    0,
                )?;
                let mut preferred = LogicalSize {
                    width: children
                        .iter()
                        .map(|c| c.preferred.width)
                        .max()
                        .unwrap_or(0),
                    height: children
                        .iter()
                        .map(|c| c.preferred.height)
                        .max()
                        .unwrap_or(0),
                };
                match axis {
                    StripAxis::Horizontal => preferred.width = length,
                    StripAxis::Vertical => preferred.height = length,
                }
                return Ok(Measured {
                    preferred,
                    adaptive_height: children.iter().any(|c| c.adaptive_height),
                    shape: Shape::Split {
                        axis,
                        children: span,
                        minimum,
                        share,
                    },
                });
            }
            LayoutNode::Layer { children } => {
                let span = self.siblings(children, depth + 1)?;
                let children = span.items(&self.arena.nodes);
                let preferred = children
                    .iter()
                    .fold(LogicalSize::default(), |mut size, child| {
                        size.width = size.width.max(child.preferred.width);
                        size.height = size.height.max(child.preferred.height);
                        size
                    });
                return Ok(Measured {
                    preferred,
                    adaptive_height: children.iter().any(|child| child.adaptive_height),
                    shape: Shape::Layer(span),
                });
            }
            LayoutNode::Flow {
                children,
                column_gap,
                row_gap,
            } => {
                let span = self.siblings(children, depth + 1)?;
                let children = span.items(&self.arena.nodes);
                return Ok(Measured {
                    preferred: LogicalSize {
                        width: measure_axis_items(
                            children.len(),
                            children.iter().map(|child| child.preferred.width),
                            column_gap,
                        )?,
                        height: children
                            .iter()
                            .map(|child| child.preferred.height)
                            .max()
                            .unwrap_or(0),
                    },
                    adaptive_height: true,
                    shape: Shape::Flow {
                        children: span,
                        column_gap,
                        row_gap,
                    },
                });
            }
            LayoutNode::Strip {
                axis,
                children,
                gap,
                stretch_child,
            } => {
                if stretch_child >= children.len() {
                    return Err(LayoutError::InvalidStretchChild {
                        index: stretch_child,
                        children: children.len(),
                    });
                }
                let columns = match axis {
                    StripAxis::Horizontal => children.len(),
                    StripAxis::Vertical => 1,
                };
                (children, columns, gap, Some((axis, stretch_child)))
            }
            LayoutNode::Grid {
                children,
                columns,
                gap,
            } => {
                if columns == 0 {
                    return Err(LayoutError::ZeroGridColumns);
                }
                (children, columns as usize, gap, None)
            }
        };
        let cols = columns.min(children.len());
        let rows = children.len().div_ceil(columns);
        let children = self.siblings(children, depth + 1)?;
        let measured = children.items(&self.arena.nodes);
        let tracks = Span {
            start: self.arena.tracks.len(),
            len: cols + rows,
        };
        self.arena.tracks.resize(tracks.start + tracks.len, 0);
        let (widths, heights) = self.arena.tracks[tracks.start..].split_at_mut(cols);
        for (index, child) in measured.iter().enumerate() {
            widths[index % cols] = widths[index % cols].max(child.preferred.width);
            heights[index / cols] = heights[index / cols].max(child.preferred.height);
        }
        let preferred = LogicalSize {
            width: measure_axis(widths, gap)?,
            height: measure_axis(heights, gap)?,
        };
        Ok(Measured {
            preferred,
            adaptive_height: measured.iter().any(|child| child.adaptive_height),
            shape: Shape::Tracks {
                children,
                tracks,
                columns: cols,
                gap,
                stretch,
            },
        })
    }
}

impl Measured {
    fn arrange(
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

    fn height_for(&self, geometry: &Geometry<'_>, width: u32) -> Result<u32, LayoutError> {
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

fn measure_axis(tracks: &[u32], gap: u32) -> Result<u32, LayoutError> {
    measure_axis_items(tracks.len(), tracks.iter().copied(), gap)
}

fn measure_axis_items(
    count: usize,
    mut tracks: impl Iterator<Item = u32>,
    gap: u32,
) -> Result<u32, LayoutError> {
    let count = u32::try_from(count).map_err(|_| LayoutError::GeometryOverflow)?;
    let gaps = count.saturating_sub(1);
    let gap_budget = gap.checked_mul(gaps).ok_or(LayoutError::GeometryOverflow)?;
    tracks.try_fold(gap_budget, |size, track| {
        size.checked_add(track).ok_or(LayoutError::GeometryOverflow)
    })
}

// A grid reuses the same column plan per row. Stream each pair of edges
// instead of allocating a temporary coordinate table on every arrangement.
#[derive(Clone, Copy)]
struct AxisCursor {
    count: u32,
    index: u32,
    gap: u32,
    budget: u32,
    desired: u32,
    prefix: u32,
    used: u32,
    edge: u32,
    stretch: Option<usize>,
}

impl AxisCursor {
    fn for_tracks(tracks: &[u32], gap: u32, start: u32, end: u32, stretch: Option<usize>) -> Self {
        // Track count and sum have already passed measure_axis.
        Self::new(
            tracks.len() as u32,
            tracks.iter().sum(),
            gap,
            start,
            end,
            stretch,
        )
    }

    fn new(
        count: u32,
        desired: u32,
        wanted_gap: u32,
        start: u32,
        end: u32,
        stretch: Option<usize>,
    ) -> Self {
        let gaps = count.saturating_sub(1);
        let length = end - start;
        let gap = wanted_gap.min(length.checked_div(gaps).unwrap_or(0));
        Self {
            count,
            index: 0,
            gap,
            budget: length - gap * gaps,
            desired,
            prefix: 0,
            used: 0,
            edge: start,
            stretch,
        }
    }

    fn next(&mut self, track: u32) -> (u32, u32) {
        debug_assert!(self.index < self.count);
        let right = if self.budget >= self.desired {
            let extra = self.budget - self.desired;
            let share = match self.stretch {
                Some(child) if child == self.index as usize => extra,
                Some(_) => 0,
                None => extra / self.count + u32::from(self.index < extra % self.count),
            };
            self.edge + track + share
        } else {
            self.prefix += track;
            let next =
                (u64::from(self.prefix) * u64::from(self.budget) / u64::from(self.desired)) as u32;
            let size = next - self.used;
            self.used = next;
            self.edge + size
        };
        let span = (self.edge, right);
        self.index += 1;
        self.edge = right
            + if self.index == self.count {
                0
            } else {
                self.gap
            };
        span
    }
}

#[cfg(test)]
mod tests;
