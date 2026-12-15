//! Allocate axis tracks and distribute extra space or rounding without gaps.

use super::LayoutError;

pub(super) fn measure_axis(tracks: &[u32], gap: u32) -> Result<u32, LayoutError> {
    measure_axis_items(tracks.len(), tracks.iter().copied(), gap)
}

pub(super) fn measure_axis_items(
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
pub(super) struct AxisCursor {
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
    pub(super) fn for_tracks(
        tracks: &[u32],
        gap: u32,
        start: u32,
        end: u32,
        stretch: Option<usize>,
    ) -> Self {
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

    pub(super) fn new(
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

    pub(super) fn next(&mut self, track: u32) -> (u32, u32) {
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
