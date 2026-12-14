use super::*;

fn item(key: u64, parent: Option<u64>, expanded: bool) -> OutlineItem {
    OutlineItem {
        key: RowKey(key),
        parent: parent.map(RowKey),
        label: format!("Node {key}"),
        expanded,
    }
}

#[test]
fn collapsed_branch_retains_expansion_below_it_and_restores_selection_to_parent() {
    let mut tree = OutlineModel::new(vec![
        item(10, None, true),
        item(3, Some(10), true),
        item(5, Some(3), false),
        item(9, None, false),
    ])
    .unwrap();
    assert_eq!(
        tree.visible_rows(0..4)
            .map(|row| (row.key, row.depth))
            .collect::<Vec<_>>(),
        vec![
            (RowKey(10), 0),
            (RowKey(3), 1),
            (RowKey(5), 2),
            (RowKey(9), 0)
        ]
    );
    tree.apply(OutlineAction::Select(RowKey(5))).unwrap();
    let toggle = |expanded| OutlineAction::SetExpanded {
        key: RowKey(10),
        expanded,
    };
    assert_eq!(
        tree.apply(toggle(false)),
        Ok(OutlineChange::Expanded {
            key: RowKey(10),
            expanded: false,
            selection: Some(RowKey(10))
        })
    );
    assert_eq!(tree.visible_count(), 2);
    assert_eq!(
        tree.apply(OutlineAction::Select(RowKey(5))),
        Err(OutlineError::HiddenKey(RowKey(5)))
    );
    tree.apply(toggle(true)).unwrap();
    assert_eq!(tree.visible_index(RowKey(5)), Some(2));
}

#[test]
fn validates_cycles_and_handles_deep_parents_without_recursive_walks() {
    let cycle = vec![
        item(1, Some(2), false),
        item(2, Some(1), false),
        item(3, None, false),
    ];
    assert!(matches!(OutlineModel::new(cycle), Err(OutlineError::Cycle)));
    let depth = 30_000u64;
    let items = (0..depth)
        .rev()
        .map(|n| item(n, n.checked_sub(1), true))
        .collect();
    let tree = OutlineModel::new(items).unwrap();
    let last = tree.visible_rows(depth - 1..u64::MAX).next().unwrap();
    assert_eq!(last.key, RowKey(depth - 1));
    assert_eq!(u64::from(last.depth), depth - 1);
    assert_eq!(last.expanded, None);
}

#[test]
fn forest_does_not_reorder_siblings_or_drop_pending_branches() {
    let mut tree = OutlineModel::new(vec![
        item(31, Some(40), true),
        item(50, None, true),
        item(10, Some(31), true),
        item(40, None, true),
        item(21, Some(40), true),
        item(11, Some(31), true),
        item(12, Some(10), false),
        item(22, Some(21), false),
        item(2, None, false),
    ])
    .unwrap();
    let rows = |tree: &OutlineModel| {
        tree.visible_rows(0..u64::MAX)
            .map(|row| (row.key.0, row.depth))
            .collect::<Vec<_>>()
    };
    assert_eq!(tree.forest.0.len(), 10);
    assert_eq!(
        rows(&tree),
        [
            (50, 0),
            (40, 0),
            (31, 1),
            (10, 2),
            (12, 3),
            (11, 2),
            (21, 1),
            (22, 2),
            (2, 0)
        ]
    );
    tree.apply(OutlineAction::SetExpanded {
        key: RowKey(31),
        expanded: false,
    })
    .unwrap();
    assert_eq!(
        rows(&tree),
        [(50, 0), (40, 0), (31, 1), (21, 1), (22, 2), (2, 0)]
    );
}
