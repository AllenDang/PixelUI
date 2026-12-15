use super::*;

fn columns() -> Vec<TableColumn> {
    [(1, "Name"), (2, "Kind")]
        .into_iter()
        .map(|(key, name)| TableColumn {
            key: ColumnKey(key),
            label: name.into(),
            width: 110,
            min_width: 45,
            max_width: 200,
        })
        .collect()
}
fn row(id: u64, name: &str) -> TableRow {
    TableRow {
        key: RowKey(id),
        cells: vec![name.into(), "Item".into()],
    }
}

#[test]
fn natural_order_is_opt_in_and_keeps_ties_selection_and_widths_through_refresh() {
    let mut table = TableModel::new(
        columns(),
        vec![row(1, "10"), row(2, "2"), row(3, "100"), row(4, "002")],
    )
    .unwrap();
    let order = |model: &TableModel| {
        model
            .visible_rows(0..u64::MAX)
            .map(|row| row.key.0)
            .collect::<Vec<_>>()
    };
    let sort = TableSort {
        column: ColumnKey(1),
        direction: SortDirection::Ascending,
    };
    table.set_sort(Some(sort)).unwrap();
    assert_eq!(order(&table), [4, 1, 3, 2]);
    table.set_selected(RowKey(2), true).unwrap();
    table
        .set_column_ordering(ColumnKey(1), TableOrdering::Natural)
        .unwrap();
    assert_eq!(order(&table), [2, 4, 1, 3]);
    table
        .set_sort(Some(TableSort {
            direction: SortDirection::Descending,
            ..sort
        }))
        .unwrap();
    assert_eq!(order(&table), [3, 1, 2, 4]);
    table.resize_column(ColumnKey(1), 150).unwrap();
    assert_eq!(
        table.replace_rows(vec![
            row(2, "章9"),
            row(9, "章99999999999999999999999999999999999")
        ]),
        Ok(true)
    );
    assert_eq!(order(&table), [9, 2]);
    assert!(table.is_selected(RowKey(2)));
    assert_eq!(table.columns()[0].width, 150);
    assert_eq!(
        table.replace_rows(vec![row(2, "章0"), row(2, "章1")]),
        Err(TableError::DuplicateRow { row: RowKey(2) })
    );
    assert_eq!(order(&table), [9, 2]);
    assert_eq!(table.set_cell(RowKey(9), ColumnKey(1), "章3"), Ok(true));
    assert_eq!(order(&table), [2, 9]);
    assert!(table.is_selected(RowKey(2)));
    assert_eq!(table.replace_rows(vec![row(9, "章3")]), Ok(true));
    assert!(!table.is_selected(RowKey(2)));
}

#[test]
fn key_validation_keeps_input_error_precedence() {
    let malformed = |id| TableRow {
        key: RowKey(id),
        cells: Vec::new(),
    };
    assert!(matches!(
        TableModel::new(columns(), vec![row(3, "A"), malformed(3), row(3, "B")]),
        Err(TableError::InvalidRow { row: RowKey(3) })
    ));
    assert!(matches!(
        TableModel::new(
            columns(),
            vec![row(u64::MAX, "A"), row(u64::MAX, "B"), malformed(0)]
        ),
        Err(TableError::DuplicateRow {
            row: RowKey(u64::MAX)
        })
    ));
}

#[test]
fn sort_uses_stable_keys_and_does_not_change_selection_or_tie_order() {
    let mut table = TableModel::new(
        columns(),
        vec![
            row(81, "Sun"),
            row(12, "Moon"),
            row(5, "Moon"),
            row(33, "Star"),
        ],
    )
    .unwrap();
    let key = RowKey(12);
    table.set_selected(key, true).unwrap();
    let ids = |table: &TableModel| {
        table
            .visible_rows(0..u64::MAX)
            .map(|r| r.key.0)
            .collect::<Vec<_>>()
    };
    for (direction, order) in [
        (SortDirection::Ascending, [12, 5, 33, 81]),
        (SortDirection::Descending, [81, 33, 12, 5]),
    ] {
        table
            .set_sort(Some(TableSort {
                column: ColumnKey(1),
                direction,
            }))
            .unwrap();
        assert_eq!(ids(&table), order);
        assert!(table.is_selected(key));
        assert_eq!(
            table.display_index(key),
            order.iter().position(|&id| id == key.0)
        );
    }
    assert_eq!(
        table
            .visible_rows(2..3)
            .map(|row| row.key)
            .collect::<Vec<_>>(),
        vec![key]
    );
    let bad = Some(TableSort {
        column: ColumnKey(99),
        direction: SortDirection::Ascending,
    });
    assert_eq!(
        table.set_sort(bad),
        Err(TableError::UnknownColumn {
            column: ColumnKey(99)
        })
    );
    assert_eq!(ids(&table), [81, 33, 12, 5]);
    table.set_sort(None).unwrap();
    assert_eq!(ids(&table), [81, 12, 5, 33]);
}

#[test]
fn row_index_and_selection_keep_the_entire_key() {
    let low = RowKey(u32::MAX.into());
    let high = RowKey(u64::MAX);
    let mut table = TableModel::new(columns(), vec![row(high.0, "前"), row(low.0, "A")]).unwrap();
    assert_eq!(table.set_selected(high, true), Ok(true));
    assert!(!table.is_selected(low));
    table
        .set_sort(Some(TableSort {
            column: ColumnKey(1),
            direction: SortDirection::Ascending,
        }))
        .unwrap();
    assert_eq!(table.display_index(low), Some(0));
    assert_eq!(table.display_index(high), Some(1));
    assert!(table.is_selected(high));
    assert_eq!(table.set_selected(high, false), Ok(true));
}

#[test]
fn large_table_keeps_source_ties_and_display_lookup_after_resorting() {
    let count = 8192;
    let names = ["Moon", "Étoile", "晨", "Sun", "星", "Moon"];
    let name = |id: usize| names[(id ^ (id >> 3)) % names.len()];
    let mut table = TableModel::new(
        columns(),
        (0..count).map(|id| row(id as u64, name(id))).collect(),
    )
    .unwrap();
    for direction in [SortDirection::Ascending, SortDirection::Descending] {
        let mut expected: Vec<_> = (0..count).collect();
        // The stable standard sort is an independent oracle for the ties.
        expected.sort_by(|&a, &b| match direction {
            SortDirection::Ascending => name(a).cmp(name(b)),
            SortDirection::Descending => name(b).cmp(name(a)),
        });
        table
            .set_sort(Some(TableSort {
                column: ColumnKey(1),
                direction,
            }))
            .unwrap();
        for (display, (&source, actual)) in expected
            .iter()
            .zip(table.visible_rows(0..u64::MAX))
            .enumerate()
        {
            assert_eq!(actual.key, RowKey(source as u64));
            assert_eq!(table.display_index(actual.key), Some(display));
        }
    }
}

#[test]
fn table_validation_and_resize_bound_virtual_reads() {
    assert!(matches!(
        TableModel::new(columns(), vec![row(2, "A"), row(2, "B")]),
        Err(TableError::DuplicateRow { row: RowKey(2) })
    ));
    let mut model =
        TableModel::new(columns(), (0..8192).map(|id| row(id, "Cell")).collect()).unwrap();
    assert_eq!(model.visible_rows(8190..u64::MAX).len(), 2);
    assert_eq!(model.visible_rows(8193..u64::MAX).len(), 0);
    assert_eq!(model.visible_rows(Range { start: 4, end: 3 }).len(), 0);
    assert!(model.resize_column(ColumnKey(1), 0).unwrap());
    assert_eq!(model.columns()[0].width, 45);
    assert!(model.resize_column(ColumnKey(1), u16::MAX).unwrap());
    assert!(!model.resize_column(ColumnKey(1), 500).unwrap());
    assert_eq!(model.columns()[0].width, 200);
    assert_eq!(model.columns()[1].width, 110);
}
