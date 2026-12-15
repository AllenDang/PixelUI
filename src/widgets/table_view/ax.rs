//! Native accessibility projection uses the same viewport and stable source row identity.

use super::*;
use accesskit::{Action, Node, NodeId as AxId, Rect, Role};

pub(in crate::widgets) const TABLE_TAG: u64 = (1 << 63) | (1 << 62);
pub(in crate::widgets) const MAX_OWNER: u64 = 1 << 30;
const HEADER: u32 = (1 << 26) - 1;

pub(in crate::widgets) fn owner(id: AxId) -> NodeId {
    NodeId::from_a11y_number((id.0 & !TABLE_TAG) >> 32)
}

fn id(owner: NodeId, row: u32, column: u32) -> AxId {
    AxId(TABLE_TAG | (owner.a11y_number() << 32) | (u64::from(row) << 6) | u64::from(column))
}

struct Cell<'a> {
    index: usize,
    bounds: RectPx,
    label: &'a str,
}

impl TableView {
    pub(in crate::widgets) fn ax_scroll(
        &mut self,
        bounds: RectPx,
        scale: f64,
        action: Action,
        page: bool,
    ) -> bool {
        let g = self.geometry(bounds, scale);
        let x = i64::from(if page { g.size.viewport.width } else { g.row });
        let y = i64::from(if page { g.size.viewport.height } else { g.row });
        let (x, y) = match action {
            Action::ScrollLeft => (-x, 0),
            Action::ScrollRight => (x, 0),
            Action::ScrollUp => (0, -y),
            Action::ScrollDown => (0, y),
            _ => return false,
        };
        self.scroll.scroll(g.size, x, y)
    }

    pub(in crate::widgets) fn ax_children(
        &self,
        nodes: &mut Vec<(AxId, Node)>,
        table: usize,
        owner: NodeId,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
    ) {
        let g = self.geometry(bounds, scale);
        let parent = &mut nodes[table].1;
        parent.set_row_count(self.model.row_count());
        parent.set_column_count(self.model.columns().len());
        self.scroll.ax_both(parent, g.size);
        if owner.a11y_number() >= MAX_OWNER {
            return;
        }
        let offset = self.scroll.offset(g.size);
        if let Some(area) = g.header.intersect(clip) {
            let row_id = id(owner, HEADER, 0);
            let mut row = Node::new(Role::Row);
            row.set_bounds(ax_bounds(area));
            for cell in self.header_cells(&g, area, offset.x) {
                let cell_id = id(owner, HEADER, cell.index as u32 + 1);
                let mut node = Node::new(Role::ColumnHeader);
                node.set_bounds(ax_bounds(cell.bounds));
                node.set_label(cell.label);
                node.set_column_index(cell.index);
                if let Some(sort) = self
                    .model
                    .sort()
                    .filter(|sort| sort.column == self.model.columns()[cell.index].key)
                {
                    node.set_sort_direction(match sort.direction {
                        SortDirection::Ascending => accesskit::SortDirection::Ascending,
                        SortDirection::Descending => accesskit::SortDirection::Descending,
                    });
                }
                node.add_action(Action::Click);
                row.push_child(cell_id);
                if self.keyboard_header == Some(cell.index) {
                    nodes[table].1.set_active_descendant(cell_id);
                }
                nodes.push((cell_id, node));
            }
            nodes[table].1.push_child(row_id);
            nodes.push((row_id, row));
        }
        if let Some(area) = g.body.intersect(clip) {
            self.body_rows(&g, area)
                .for_each(|(visual, index, row, bounds)| {
                    let Some(source) = self
                        .model
                        .ax_row_id(index)
                        .filter(|&source| source < HEADER)
                    else {
                        return;
                    };
                    let row_id = id(owner, source, 0);
                    let mut native_row = Node::new(Role::Row);
                    native_row.set_bounds(ax_bounds(bounds));
                    native_row.set_row_index(visual);
                    native_row.set_selected(self.model.is_source_selected(index));
                    native_row.add_action(Action::Click);
                    for (index, ([left, right], value)) in g.bands().zip(&row.cells).enumerate() {
                        let cell_bounds = g.cell_rect(bounds, left, right, offset.x);
                        if let Some(cell_bounds) = cell_bounds.intersect(bounds) {
                            let cell_id = id(owner, source, index as u32 + 1);
                            let mut cell = Node::new(Role::Cell);
                            cell.set_value(value.as_str());
                            cell.set_bounds(ax_bounds(cell_bounds));
                            cell.set_row_index(visual);
                            cell.set_column_index(index);
                            native_row.push_child(cell_id);
                            nodes.push((cell_id, cell));
                        }
                    }
                    let parent = &mut nodes[table].1;
                    parent.push_child(row_id);
                    if self.keyboard_header.is_none() && self.cursor == Some(row.key) {
                        parent.set_active_descendant(row_id);
                    }
                    nodes.push((row_id, native_row));
                });
        }
    }

    pub(in crate::widgets) fn ax_click(
        &mut self,
        node: NodeId,
        target: AxId,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
    ) -> Option<(bool, Option<WidgetMessage>)> {
        let row = ((target.0 as u32) >> 6) & HEADER;
        let column = (target.0 as u32 & 63).checked_sub(1);
        let g = self.geometry(bounds, scale);
        if row == HEADER {
            let index = column? as usize;
            let area = g.header.intersect(clip)?;
            let key = self.model.columns().get(index)?.key;
            self.header_cells(&g, area, self.scroll.offset(g.size).x)
                .any(|cell| cell.index == index)
                .then_some(())?;
            Some(self.sort_column(node, &g, key))
        } else if column.is_none() {
            let area = g.body.intersect(clip)?;
            let display = self
                .body_rows(&g, area)
                .find_map(|(visual, source, _, _)| {
                    (self.model.ax_row_id(source) == Some(row)).then_some(visual)
                })?;
            Some(self.select(node, &g, display))
        } else {
            None
        }
    }

    fn header_cells<'a>(
        &'a self,
        g: &'a Geometry,
        area: RectPx,
        offset: u64,
    ) -> impl Iterator<Item = Cell<'a>> {
        self.model
            .columns()
            .iter()
            .zip(g.bands())
            .enumerate()
            .filter_map(move |(index, (column, [left, right]))| {
                let bounds = g.cell_rect(g.header, left, right, offset).intersect(area)?;
                Some(Cell {
                    index,
                    bounds,
                    label: &column.label,
                })
            })
    }

    fn body_rows<'a>(
        &'a self,
        g: &'a Geometry,
        area: RectPx,
    ) -> impl Iterator<Item = (usize, usize, &'a super::super::TableRow, RectPx)> {
        let offset = self.scroll.offset(g.size).y;
        let rows = clipped_tracks(g.body.top, area.top..area.bottom, offset, g.row);
        let first = rows.start;
        self.model
            .visible_entries(rows)
            .enumerate()
            .filter_map(move |(i, (source, row))| {
                let visual = first + i as u64;
                let band = g.row_rect(visual, offset);
                Some((visual as usize, source, row, band.intersect(area)?))
            })
    }
}

fn ax_bounds(rect: RectPx) -> Rect {
    Rect::new(
        rect.left.into(),
        rect.top.into(),
        rect.right.into(),
        rect.bottom.into(),
    )
}
