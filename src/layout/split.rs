//! Shared position and axis allocation of a two-pane split.

use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};
#[cfg(feature = "widgets")]
use std::sync::{Mutex, OnceLock};

use super::LayoutError;

pub(super) const TOTAL: u16 = 10_000;

/// Desired leading-pane share of free space, in unsigned basis points. Layout
/// clamps the actual pane size to available space and the two configured minima.
#[derive(Clone)]
pub struct SplitPosition(Arc<AtomicU16>);

impl SplitPosition {
    pub fn new(leading_basis_points: u16) -> Result<Self, LayoutError> {
        if leading_basis_points > TOTAL {
            return Err(LayoutError::InvalidSplitShare);
        }
        Ok(Self(Arc::new(AtomicU16::new(leading_basis_points))))
    }

    pub fn basis_points(&self) -> u16 {
        self.0.load(Ordering::Relaxed)
    }

    /// Changes the requested ratio. A window host must request layout after a change.
    pub fn set_basis_points(&self, leading_basis_points: u16) -> Result<bool, LayoutError> {
        if leading_basis_points > TOTAL {
            return Err(LayoutError::InvalidSplitShare);
        }
        Ok(self.0.swap(leading_basis_points, Ordering::Relaxed) != leading_basis_points)
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[cfg(feature = "widgets")]
#[derive(Clone, Default)]
pub(crate) struct SplitMetrics(Arc<Mutex<Option<SplitGeometry>>>);

#[cfg(feature = "widgets")]
impl SplitMetrics {
    pub(crate) fn read(&self) -> Option<SplitGeometry> {
        *self.0.lock().expect("split geometry lock")
    }

    pub(super) fn record(&self, geometry: SplitGeometry) {
        *self.0.lock().expect("split geometry lock") = Some(geometry);
    }

    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Keep the inputs to the layout's forward mapping. The divider's snapped
/// physical position is monotone in the share, but not a linear pixel ratio.
#[cfg(feature = "widgets")]
#[derive(Clone, Copy)]
pub(crate) struct SplitGeometry {
    pub(super) start: u32,
    pub(super) length: u32,
    pub(super) divider: u32,
    pub(super) minimum: [u32; 2],
    pub(super) scale: super::Scale,
    pub(crate) arranged_share: u16,
}

#[cfg(feature = "widgets")]
impl SplitGeometry {
    fn before(self, share: u16) -> u32 {
        lengths(self.length, self.divider, self.minimum, share)[0]
    }

    fn snap(self, offset: u32) -> i64 {
        // The snapshot is published only after validating the enclosing edge.
        i64::from(
            self.scale
                .edge(self.start + offset)
                .expect("measured split edge"),
        )
    }

    fn edge(self, share: u16) -> i64 {
        self.snap(self.before(share))
    }

    fn trailing_edge(self, share: u16) -> i64 {
        self.snap(self.before(share) + self.divider.min(self.length))
    }

    fn usable(self, share: u16) -> bool {
        self.trailing_edge(share) > self.edge(share)
    }

    fn realized_share(self, share: u16) -> u16 {
        let available = self.length.saturating_sub(self.divider);
        if available == 0 {
            return 0;
        }
        ((u64::from(self.before(share)) * u64::from(TOTAL) + u64::from(available) / 2)
            / u64::from(available)) as u16
    }

    pub(crate) fn drag(self, actual_edge: i64, desired_edge: i64, requested: u16) -> Option<u16> {
        // Overlay/scroll placement may translate the arranged edges by an
        // integral pixel offset. Invert the original absolute snap grid.
        let desired = self.edge(self.arranged_share) + desired_edge - actual_edge;
        let current = self.edge(requested);
        let usable = self.usable(requested);
        if usable && desired == current {
            return None;
        }
        let nearest = self.closest_usable(desired)?;
        (!usable || self.edge(nearest).abs_diff(desired) < current.abs_diff(desired))
            .then_some(nearest)
    }

    pub(crate) fn step(self, requested: u16, delta: i32) -> Option<u16> {
        let requested = if self.usable(requested) {
            requested
        } else {
            self.arranged_share
        };
        let edge = self.edge(requested);
        let goal =
            (i32::from(self.realized_share(requested)) + delta).clamp(0, i32::from(TOTAL)) as u16;
        let forward = delta > 0;
        let limit = self.first_share(|share| {
            if forward {
                self.edge(share) > edge
            } else {
                self.edge(share) >= edge
            }
        });
        let start = if forward {
            goal.max(limit)
        } else {
            goal.min(limit.checked_sub(1)?)
        };
        // If a narrow grip cannot be drawn at the nominal step, try the next
        // usable position, or the farthest available one short of that step.
        let candidate = self
            .usable_from(start, forward)
            .or_else(|| self.usable_from(start.min(TOTAL), !forward))?;
        (if forward {
            self.edge(candidate) > edge
        } else {
            self.edge(candidate) < edge
        })
        .then_some(candidate)
    }

    /// Pick a numeric value that can be sent back to SetValue without changing
    /// the published leading edge. The rounded ratio alone need not do that
    /// at a clamped endpoint, or within a subpixel plateau.
    #[cfg(feature = "accessibility")]
    pub(crate) fn accessible_share(self, share: u16) -> u16 {
        let edge = self.edge(share);
        let rounded = self.realized_share(share);
        if self.edge(rounded) == edge && self.usable(rounded) {
            return rounded;
        }
        let first = self.first_share(|s| self.edge(s) >= edge && self.trailing_edge(s) > edge);
        let last = self.first_share(|s| self.edge(s) > edge) - 1;
        // An invisible arrangement does not advertise an AX action. Keep the
        // fallback total even if a caller projects such an unsettled frame.
        if first <= last {
            rounded.clamp(first, last)
        } else {
            rounded
        }
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn accessible_range(self) -> Option<(u16, u16)> {
        Some((
            self.accessible_share(self.usable_from(0, true)?),
            self.accessible_share(self.usable_from(TOTAL, false)?),
        ))
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn set_visible_share(self, requested: u16, desired: u16) -> Option<u16> {
        if desired > TOTAL {
            return None;
        }
        let edge = self.edge(desired);
        let candidate = if self.trailing_edge(desired) > edge {
            desired
        } else {
            self.closest_usable(edge)?
        };
        (!self.usable(requested) || self.edge(candidate) != self.edge(requested))
            .then_some(candidate)
    }

    fn closest_usable(self, edge: i64) -> Option<u16> {
        let above = self.usable_from(self.first_share(|share| self.edge(share) >= edge), true);
        let below = self
            .first_share(|share| self.edge(share) > edge)
            .checked_sub(1)
            .and_then(|share| self.usable_from(share, false));
        [below, above]
            .into_iter()
            .flatten()
            .min_by_key(|&share| self.edge(share).abs_diff(edge))
    }

    // A subpixel divider may round to empty at some shares. Its leading
    // and trailing edges are both monotone; jump over entire empty plateaus.
    fn usable_from(self, mut share: u16, forward: bool) -> Option<u16> {
        if self.divider == 0 || self.length == 0 {
            return None;
        }
        while share <= TOTAL {
            let edge = self.edge(share);
            if self.trailing_edge(share) > edge {
                return Some(share);
            }
            share = if forward {
                self.first_share(|share| self.trailing_edge(share) > edge)
            } else {
                self.first_share(|share| self.edge(share) >= edge)
                    .checked_sub(1)?
            };
        }
        None
    }

    fn first_share(self, accepts: impl Fn(u16) -> bool) -> u16 {
        let (mut lo, mut hi) = (0, TOTAL + 1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if accepts(mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo
    }
}

pub(crate) struct SplitWatch {
    position: SplitPosition,
    last: AtomicU16,
    #[cfg(feature = "widgets")]
    pub(crate) metrics: OnceLock<SplitMetrics>,
}

impl SplitWatch {
    pub(super) fn new(position: &SplitPosition) -> Self {
        Self {
            position: position.clone(),
            last: AtomicU16::new(position.basis_points()),
            #[cfg(feature = "widgets")]
            metrics: OnceLock::new(),
        }
    }
    pub(super) fn tracks(&self, position: &SplitPosition) -> bool {
        self.position.same(position)
    }
    #[cfg(feature = "widgets")]
    pub(crate) fn position(&self) -> &SplitPosition {
        &self.position
    }
    pub(super) fn current(&self) -> u16 {
        self.position.basis_points()
    }
    pub(super) fn pending(&self) -> bool {
        self.last.load(Ordering::Relaxed) != self.current()
    }
    pub(super) fn observed(&self, basis_points: u16) {
        self.last.store(basis_points, Ordering::Relaxed);
    }
}

impl std::fmt::Debug for SplitPosition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SplitPosition")
            .field(&self.basis_points())
            .finish()
    }
}

pub(super) fn lengths(length: u32, divider: u32, minimum: [u32; 2], share: u16) -> [u32; 3] {
    let grip = divider.min(length);
    let available = length - grip;
    let min_total = u64::from(minimum[0]) + u64::from(minimum[1]);
    let before = if u64::from(available) >= min_total {
        let desired = ((u64::from(available) * u64::from(share) + u64::from(TOTAL) / 2)
            / u64::from(TOTAL)) as u32;
        desired.clamp(minimum[0], available - minimum[1])
    } else {
        (u64::from(available) * u64::from(minimum[0]) / min_total) as u32
    };
    [before, grip, available - before]
}

#[cfg(all(test, feature = "widgets"))]
mod tests;
