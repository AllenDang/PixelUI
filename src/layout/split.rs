//! Shared position and axis allocation of a two-pane split.

use std::sync::{
    Arc,
    atomic::{AtomicU16, Ordering},
};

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

    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) struct SplitWatch {
    position: SplitPosition,
    last: AtomicU16,
}

impl SplitWatch {
    pub(super) fn new(position: &SplitPosition) -> Self {
        Self {
            position: position.clone(),
            last: AtomicU16::new(position.basis_points()),
        }
    }
    pub(super) fn tracks(&self, position: &SplitPosition) -> bool {
        self.position.same(position)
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
