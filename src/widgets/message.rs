//! Semantic events emitted by retained widgets.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetMessage {
    Control(WidgetEvent),
    ListSelected {
        node: NodeId,
        row: RowIndex,
    },
    ListSelectionChanged {
        node: NodeId,
        row: RowIndex,
        selected: bool,
    },
    ListReordered {
        node: NodeId,
        row: super::RowKey,
        before: Option<super::RowKey>,
    },
    ListActivated {
        node: NodeId,
        row: RowIndex,
    },
    TableSelected {
        node: NodeId,
        row: super::RowKey,
    },
    TableSorted {
        node: NodeId,
        sort: super::TableSort,
    },
    TableColumnResized {
        node: NodeId,
        column: super::ColumnKey,
        width: u16,
    },
    GridSelected {
        node: NodeId,
        key: super::RowKey,
    },
    OutlineChanged {
        node: NodeId,
        change: super::OutlineChange,
    },
    SplitChanged {
        node: NodeId,
        leading_basis_points: u16,
    },
    CanvasPicked {
        node: NodeId,
        texel: Texel,
    },
    CanvasViewChanged {
        node: NodeId,
    },
    PickerChanged {
        node: NodeId,
        change: PickerChange,
    },
    #[cfg(feature = "text-widgets")]
    SelectChanged {
        node: NodeId,
    },
    Custom {
        node: NodeId,
        code: u32,
    },
    OverlayDismissed {
        node: NodeId,
        kind: OverlayKind,
    },
    DialogResolved {
        node: NodeId,
        outcome: DialogOutcome,
    },
    #[cfg(feature = "text-widgets")]
    TextChanged {
        node: NodeId,
        revision: crate::text::Revision,
    },
    #[cfg(feature = "text-widgets")]
    SearchSubmitted {
        node: NodeId,
    },
}
