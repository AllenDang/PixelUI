//! Per-column ordering without changing existing column literals.

use super::{ColumnKey, TableError, TableModel};
use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableOrdering {
    /// Compare UTF-8 strings lexically, without locale rules.
    #[default]
    Lexical,
    /// Compare runs of ASCII digits as nonnegative integers (no overflow).
    /// Leading zeros are ignored; if the rest also ties, insertion order wins.
    /// The remaining text compares lexically. Not a decimal or locale parser.
    Natural,
}

impl TableModel {
    pub fn column_ordering(&self, column: ColumnKey) -> Result<TableOrdering, TableError> {
        let index = self.column_index(column)?;
        Ok(if self.natural_columns & (1 << index) == 0 {
            TableOrdering::Lexical
        } else {
            TableOrdering::Natural
        })
    }

    /// Set ordering for a column, immediately resorting if that column is
    /// active. Call before binding, or keep it across later row refreshes.
    pub fn set_column_ordering(
        &mut self,
        column: ColumnKey,
        ordering: TableOrdering,
    ) -> Result<bool, TableError> {
        let mask = 1 << self.column_index(column)?;
        let old = self.natural_columns;
        self.natural_columns = match ordering {
            TableOrdering::Lexical => old & !mask,
            TableOrdering::Natural => old | mask,
        };
        let changed = old != self.natural_columns;
        if changed && self.sort.is_some_and(|sort| sort.column == column) {
            self.apply_sort(self.sort)?;
        }
        Ok(changed)
    }
}

pub(super) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while let (Some(&left), Some(&right)) = (a.first(), b.first()) {
        if left.is_ascii_digit() && right.is_ascii_digit() {
            let next_a = a.iter().take_while(|ch| ch.is_ascii_digit()).count();
            let next_b = b.iter().take_while(|ch| ch.is_ascii_digit()).count();
            let number = |bytes: &[u8]| bytes.iter().take_while(|&&ch| ch == b'0').count();
            let lhs = &a[number(&a[..next_a])..next_a];
            let rhs = &b[number(&b[..next_b])..next_b];
            let order = lhs.len().cmp(&rhs.len()).then_with(|| lhs.cmp(rhs));
            if order != Ordering::Equal {
                return order;
            }
            a = &a[next_a..];
            b = &b[next_b..];
        } else {
            let order = left.cmp(&right);
            if order != Ordering::Equal {
                return order;
            }
            a = &a[1..];
            b = &b[1..];
        }
    }
    a.len().cmp(&b.len())
}
