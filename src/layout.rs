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
#[cfg(feature = "widgets")]
pub(crate) use split::{SplitGeometry, SplitMetrics};

mod arrange;
mod tracks;
use tracks::{AxisCursor, measure_axis, measure_axis_items};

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

    #[cfg(feature = "widgets")]
    pub(crate) fn split_dividers(&self) -> impl Iterator<Item = (NodeId, StripAxis, &SplitWatch)> {
        self.arena.nodes.iter().filter_map(|entry| {
            let Shape::Split {
                axis,
                children,
                share,
                ..
            } = entry.shape
            else {
                return None;
            };
            let Shape::Leaf(divider) = children.items(&self.arena.nodes)[1].shape else {
                return None;
            };
            Some((divider, axis, &self.splits[share]))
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
        let geometry = self.geometry(shares);
        let (viewport, data) = choose(&|width| geometry.nodes[0].height_for(&geometry, width))?;
        let rect = LogicalRect {
            left: 0,
            top: 0,
            right: viewport.width,
            bottom: viewport.height,
        };
        geometry.nodes[0].arrange(&geometry, rect, scale, &mut placements)?;
        #[cfg(feature = "widgets")]
        for (metrics, split) in geometry.split_metrics.into_inner() {
            metrics.record(split);
        }
        for (watch, &basis_points) in self.splits.iter().zip(shares) {
            watch.observed(basis_points);
        }
        Ok((placements, data))
    }

    fn geometry<'a>(&'a self, shares: &'a [u16]) -> Geometry<'a> {
        Geometry {
            nodes: &self.arena.nodes,
            tracks: &self.arena.tracks,
            shares,
            #[cfg(feature = "widgets")]
            watches: &self.splits,
            #[cfg(feature = "widgets")]
            split_metrics: std::cell::RefCell::default(),
        }
    }
}

#[derive(Default)]
struct Arena {
    nodes: Vec<Measured>,
    tracks: Vec<u32>,
}

struct Geometry<'a> {
    nodes: &'a [Measured],
    tracks: &'a [u32],
    shares: &'a [u16],
    #[cfg(feature = "widgets")]
    watches: &'a [SplitWatch],
    #[cfg(feature = "widgets")]
    split_metrics: std::cell::RefCell<Vec<(&'a SplitMetrics, SplitGeometry)>>,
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

#[cfg(test)]
mod tests;
