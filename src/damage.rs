//! Damage tracking in physical pixels, relative to confirmed surface submissions.

use crate::{
    raster::{ExtentPx, RasterError},
    scene::RectPx,
};

const HISTORY: usize = 8;

/// Keep one journal per native surface. Record every successful submit, including
/// submits with no paint changes. Discard the journal when native buffers are lost.
#[derive(Default)]
pub struct DamageJournal {
    extent: Option<ExtentPx>,
    changes: [Option<RectPx>; HISTORY],
    next: usize,
    submissions: usize,
}

impl DamageJournal {
    pub fn invalidate(&mut self) {
        self.extent = None;
        self.next = 0;
        self.submissions = 0;
    }

    /// Computes the area needed to bring an acquired buffer up to date. `buffer_age=1`
    /// means it contains the last submitted frame; zero means its contents are unknown.
    /// `change` is the accumulated scene damage *since the last successful submit*.
    /// Supply it again after an error; merely preparing or dropping the plan records nothing.
    pub fn plan(
        &mut self,
        extent: ExtentPx,
        buffer_age: u8,
        change: Option<RectPx>,
    ) -> Result<FramePlan<'_>, RasterError> {
        let bounds = extent.bounds()?;
        let drawable = bounds.intersect(bounds);
        let change = change.and_then(|change| bounds.intersect(change));
        let age = usize::from(buffer_age);
        let area = if self.extent != Some(extent) || age == 0 || age > self.submissions {
            drawable
        } else {
            // A buffer of age N is missing the last N-1 confirmed scene changes.
            let mut area = change;
            for ago in 1..age {
                let index = (self.next + HISTORY - ago) % HISTORY;
                if let Some(past) = self.changes[index] {
                    area = Some(area.map_or(past, |rect| rect.union(past)));
                }
            }
            area
        };
        Ok(FramePlan {
            extent,
            area,
            change,
            journal: self,
        })
    }
}

/// Call `confirm` only after the repaired native buffer is successfully submitted.
/// Dropping a plan without confirmation leaves the journal unchanged.
#[must_use]
pub struct FramePlan<'a> {
    extent: ExtentPx,
    area: Option<RectPx>,
    change: Option<RectPx>,
    journal: &'a mut DamageJournal,
}

impl FramePlan<'_> {
    /// `None` means no pixel writes are required. The caller can still resubmit the buffer.
    pub fn repaint(&self) -> Option<RectPx> {
        self.area
    }

    pub fn confirm(self) {
        let journal = self.journal;
        if journal.extent != Some(self.extent) {
            journal.invalidate();
        }
        if self.extent.width == 0 || self.extent.height == 0 {
            return;
        }
        journal.extent = Some(self.extent);
        journal.changes[journal.next] = self.change;
        journal.next = (journal.next + 1) % HISTORY;
        // For age HISTORY+1 we only need HISTORY changes, plus evidence of one older submit.
        journal.submissions = (journal.submissions + 1).min(HISTORY + 1);
    }
}

#[cfg(test)]
mod tests;
