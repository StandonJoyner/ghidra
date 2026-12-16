use super::*;

struct Tree {
    fixture: Fixture,
    table: u64,
    root: i32,
    leaves: Vec<i32>,
}

impl Tree {
    fn fixed(groups: &[&[i64]]) -> Self {
        let fixture = Fixture::new();
        let leaves: Vec<i32> = groups
            .iter()
            .map(|keys| fixture.install(&fixed_leaf_keys(keys, -1, -1)))
            .collect();
        for (index, id) in leaves.iter().enumerate() {
            fixture.replace(
                *id,
                &fixed_leaf_keys(
                    groups[index],
                    if index == 0 { -1 } else { leaves[index - 1] },
                    leaves.get(index + 1).copied().unwrap_or(-1),
                ),
            );
        }
        let root = if leaves.is_empty() {
            -1
        } else if leaves.len() == 1 {
            leaves[0]
        } else {
            let children = groups
                .iter()
                .zip(&leaves)
                .map(|(keys, id)| (keys[0], *id))
                .collect::<Vec<_>>();
            fixture.install(&interior_children(&children))
        };
        let table = fixture.open(root);
        Self {
            fixture,
            table,
            root,
            leaves,
        }
    }

    fn variable() -> Self {
        let fixture = Fixture::new();
        let table = fixture.open_variable(-1);
        Self {
            fixture,
            table,
            root: -1,
            leaves: Vec::new(),
        }
    }

    fn put(&mut self, key: i64, body: &[u8]) {
        let (root, inserted) = engine::put_body(self.table, key, body).expect("put body");
        assert!(inserted);
        self.root = root;
    }

    fn raw(&self, id: i32) -> Vec<u8> {
        let mut bm = self.fixture.bm.lock().unwrap();
        let bytes = bm.get_buffer(id).unwrap();
        bm.release_buffer(id, &bytes, false, false).unwrap();
        bytes
    }

    fn replace(&self, id: i32, bytes: &[u8]) {
        self.fixture.replace(id, bytes);
    }

    fn assert_no_pins(&self) {
        let mut bm = self.fixture.bm.lock().unwrap();
        assert_eq!(bm.lock_count(), 0);
        assert!(bm.checkpoint().is_ok());
    }

    fn assert_stats(&self, expected: (i32, i32, i32, i32, i32)) {
        let stats = engine::statistics(self.table).expect("tree statistics");
        assert_eq!(
            (
                stats.buffer_count,
                stats.size,
                stats.interior_node_count,
                stats.record_node_count,
                stats.chained_buffer_count,
            ),
            expected
        );
        self.assert_no_pins();
    }

    fn assert_consistent(&self, expected: bool) {
        assert_eq!(engine::is_consistent(self.table), Ok(expected));
        self.assert_no_pins();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = engine::dispose_table(self.table);
    }
}

fn patterned(length: usize, seed: u8) -> Vec<u8> {
    (0..length)
        .map(|index| seed.wrapping_add((index as u8).wrapping_mul(37)))
        .collect()
}

#[test]
fn empty_tree_has_zero_statistics_and_is_consistent() {
    let tree = Tree::fixed(&[]);
    tree.assert_stats((0, 0, 0, 0, 0));
    tree.assert_consistent(true);
}

#[test]
fn single_leaf_statistics_count_one_tree_buffer() {
    let tree = Tree::fixed(&[&[-8, 99]]);
    tree.assert_stats((1, 1019, 0, 1, 0));
    tree.assert_consistent(true);
}

#[test]
fn multiple_leaves_statistics_classify_interior_and_record_nodes() {
    let tree = Tree::fixed(&[&[-8, -4], &[0, 10], &[20, 99]]);
    tree.assert_stats((4, 4076, 1, 3, 0));
    tree.assert_consistent(true);
}

/// `gn_table_get_shape` answers "how many rows", which the node counters in
/// `assert_stats` cannot: three leaves of two keys each is six rows, not three
/// record nodes. One traversal produces both answers (`LS-4` 缺口②).
#[test]
fn shape_counts_rows_across_leaves_while_statistics_count_nodes() {
    let tree = Tree::fixed(&[&[-8, -4], &[0, 10], &[20, 99]]);
    let (stats, rows) = engine::shape(tree.table).expect("tree shape");
    assert_eq!(rows, 6, "three leaves of two keys each");
    assert_eq!(stats.record_node_count, 3, "three leaves, not six rows");
    assert_eq!(
        (
            stats.buffer_count,
            stats.size,
            stats.interior_node_count,
            stats.chained_buffer_count
        ),
        (4, 4076, 1, 0),
        "shape reports the same node counters as statistics"
    );
    tree.assert_no_pins();
}

/// The signal Java compares is the row count itself, so it has to move with
/// every insert and delete, including inside a single leaf (where every node
/// counter stays put).
#[test]
fn shape_row_count_follows_insert_and_delete_inside_one_leaf() {
    let mut tree = Tree::variable();
    assert_eq!(
        engine::shape(tree.table).expect("empty shape").1,
        0,
        "an empty tree has no rows"
    );
    for key in 1..=3 {
        tree.put(key, &patterned(8, key as u8));
    }
    let (stats, rows) = engine::shape(tree.table).expect("after inserts");
    assert_eq!(rows, 3);
    assert_eq!(stats.record_node_count, 1, "still one leaf");

    assert_eq!(engine::delete_key(tree.table, 2).expect("delete").1, true);
    let (stats, rows) = engine::shape(tree.table).expect("after delete");
    assert_eq!(rows, 2, "the deleted row is gone from the count");
    assert_eq!(
        stats.record_node_count, 1,
        "the node counter is blind to a row disappearing inside a leaf"
    );
    tree.assert_no_pins();
}

#[test]
fn indirect_statistics_count_every_chained_buffer_slot() {
    let mut tree = Tree::variable();
    tree.put(1, &patterned(1100, 1));
    tree.put(2, &patterned(2200, 2));
    tree.assert_stats((8, 8152, 0, 1, 7));
    tree.assert_consistent(true);
}

#[test]
fn fixed_leaf_rejects_duplicate_keys() {
    let tree = Tree::fixed(&[&[1, 2]]);
    let mut bytes = tree.raw(tree.root);
    put_i64(&mut bytes, LEAF_HEADER + 10, 1);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn fixed_leaf_out_of_order_keys_fail_consistency() {
    let tree = Tree::fixed(&[&[1, 2]]);
    let mut bytes = tree.raw(tree.root);
    put_i64(&mut bytes, LEAF_HEADER + 10, 0);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn variable_leaf_rejects_duplicate_keys() {
    let mut tree = Tree::variable();
    tree.put(1, b"a");
    tree.put(2, b"b");
    let mut bytes = tree.raw(tree.root);
    put_i64(&mut bytes, LEAF_HEADER + 13, 1);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn interior_rejects_equal_separators() {
    let tree = Tree::fixed(&[&[1], &[2], &[3]]);
    let mut bytes = tree.raw(tree.root);
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 1);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn interior_rejects_separator_that_differs_from_child_minimum() {
    let tree = Tree::fixed(&[&[1, 2], &[3, 4]]);
    let mut bytes = tree.raw(tree.root);
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 99);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn nested_interior_rejects_bad_child_minimum() {
    let fixture = Fixture::new();
    let leaves = [
        fixture.install(&fixed_leaf_keys(&[0, 1], -1, -1)),
        fixture.install(&fixed_leaf_keys(&[2, 3], -1, -1)),
        fixture.install(&fixed_leaf_keys(&[4, 5], -1, -1)),
        fixture.install(&fixed_leaf_keys(&[6, 7], -1, -1)),
    ];
    let left = fixture.install(&interior_children(&[(0, leaves[0]), (99, leaves[1])]));
    let right = fixture.install(&interior_children(&[(4, leaves[2]), (6, leaves[3])]));
    let root = fixture.install(&interior_children(&[(0, left), (4, right)]));
    let table = fixture.open(root);
    assert_eq!(engine::is_consistent(table), Ok(false));
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
    engine::dispose_table(table).unwrap();
}

#[test]
fn interior_rejects_overlapping_child_ranges() {
    let tree = Tree::fixed(&[&[0, 100], &[50, 150]]);
    tree.assert_consistent(false);
}

#[test]
fn first_leaf_rejects_invalid_previous_sibling_id() {
    let tree = Tree::fixed(&[&[1]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, 5, -2);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn initial_leaf_rejects_invalid_next_sibling_id() {
    let tree = Tree::fixed(&[&[1]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, 9, -2);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn initial_leaf_rejects_an_unexpected_valid_sibling() {
    let tree = Tree::fixed(&[&[1]]);
    let orphan = tree.fixture.install(&fixed_leaf_keys(&[2], -1, -1));
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, 9, orphan);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn sibling_links_must_agree_with_parent_traversal_in_both_directions() {
    let tree = Tree::fixed(&[&[1], &[2], &[3]]);
    let mut first = tree.raw(tree.leaves[0]);
    put_i32(&mut first, 9, -1);
    tree.replace(tree.leaves[0], &first);
    tree.assert_consistent(false);

    tree.replace(tree.leaves[0], &fixed_leaf_keys(&[1], -1, tree.leaves[1]));
    let mut middle = tree.raw(tree.leaves[1]);
    put_i32(&mut middle, 5, -1);
    tree.replace(tree.leaves[1], &middle);
    tree.assert_consistent(false);
}

#[test]
fn valid_underfull_leaves_are_not_rejected_or_merged() {
    let tree = Tree::fixed(&[&[-10], &[0], &[10]]);
    tree.assert_consistent(true);
    tree.assert_stats((4, 4076, 1, 3, 0));
}

#[test]
fn corrupt_node_type_returns_false_without_panicking() {
    let tree = Tree::fixed(&[&[1], &[2]]);
    let mut bytes = tree.raw(tree.leaves[0]);
    bytes[TYPE_OFFSET] = 3;
    tree.replace(tree.leaves[0], &bytes);
    tree.assert_consistent(false);
}

#[test]
fn fixed_leaf_capacity_overflow_returns_false_without_panicking() {
    let tree = Tree::fixed(&[&[1]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, COUNT_OFFSET, i32::MAX);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn variable_record_offset_overlap_returns_false_without_panicking() {
    let mut tree = Tree::variable();
    tree.put(1, b"a");
    tree.put(2, b"b");
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, LEAF_HEADER + KEY_SIZE, 0);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn interior_child_cycle_returns_false_without_pins() {
    let tree = Tree::fixed(&[&[1], &[2]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, tree.root);
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn duplicate_child_ownership_returns_false_without_pins() {
    let tree = Tree::fixed(&[&[1], &[2]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(
        &mut bytes,
        INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE,
        tree.leaves[0],
    );
    tree.replace(tree.root, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn chained_buffer_index_cycle_returns_false_without_pins() {
    let mut tree = Tree::variable();
    tree.put(1, &patterned(1100, 1));
    let leaf = tree.raw(tree.root);
    let record_offset = i32::from_be_bytes(leaf[21..25].try_into().unwrap());
    let chain = i32::from_be_bytes(
        leaf[record_offset as usize..record_offset as usize + 4]
            .try_into()
            .unwrap(),
    );
    let mut bytes = tree.raw(chain);
    put_i32(&mut bytes, 5, chain);
    tree.replace(chain, &bytes);
    tree.assert_consistent(false);
}

#[test]
fn statistics_cycle_is_an_abi_error_and_releases_every_pin() {
    let tree = Tree::fixed(&[&[1], &[2]]);
    let mut bytes = tree.raw(tree.root);
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, tree.root);
    tree.replace(tree.root, &bytes);
    assert!(matches!(engine::statistics(tree.table), Err(code) if code == GN_E_INTERNAL));
    tree.assert_no_pins();
}

#[test]
fn pre_cancelled_consistency_returns_cancelled_with_zero_pins() {
    let tree = Tree::fixed(&[&[1], &[2]]);
    let checks = std::cell::Cell::new(0);
    let result = engine::is_consistent_with_cancel(tree.table, || {
        checks.set(checks.get() + 1);
        true
    });
    assert!(matches!(result, Err(code) if code == -6));
    assert_eq!(checks.get(), 1);
    tree.assert_no_pins();
}

#[test]
fn cancellation_during_node_traversal_releases_zero_pins() {
    let tree = Tree::fixed(&[&[1], &[2], &[3]]);
    let checks = std::cell::Cell::new(0);
    let result = engine::is_consistent_with_cancel(tree.table, || {
        checks.set(checks.get() + 1);
        checks.get() >= 4
    });
    assert!(matches!(result, Err(code) if code == -6));
    assert!(checks.get() >= 4);
    tree.assert_no_pins();
}

#[test]
fn cancellation_during_chained_buffer_work_releases_zero_pins() {
    let mut tree = Tree::variable();
    tree.put(1, &patterned(1100, 1));
    let checks = std::cell::Cell::new(0);
    let result = engine::is_consistent_with_cancel(tree.table, || {
        checks.set(checks.get() + 1);
        checks.get() >= 6
    });
    assert!(matches!(result, Err(code) if code == -6));
    assert!(checks.get() >= 6);
    tree.assert_no_pins();
}

#[test]
fn cancellation_inside_chained_index_open_returns_cancelled_not_false() {
    let mut tree = Tree::variable();
    let indexes_per_buffer = (tree.fixture.bm.lock().unwrap().buffer_size() as usize - 9) / 4;
    let data_space = tree.fixture.bm.lock().unwrap().buffer_size() - 1;
    let size = data_space * (indexes_per_buffer as i32 + 1) + 1;
    tree.put(1, &patterned(size as usize, 1));

    let leaf = tree.raw(tree.root);
    let record_offset = i32::from_be_bytes(leaf[21..25].try_into().unwrap());
    let chain = i32::from_be_bytes(
        leaf[record_offset as usize..record_offset as usize + 4]
            .try_into()
            .unwrap(),
    );
    let first_index = tree.raw(chain);
    let second_index = i32::from_be_bytes(first_index[5..9].try_into().unwrap());
    let mut corrupt_successor = tree.raw(second_index);
    corrupt_successor[0] = 9;
    put_i32(&mut corrupt_successor, 1, 1);
    tree.replace(second_index, &corrupt_successor);

    let checks = std::cell::Cell::new(0);
    let result = engine::is_consistent_with_cancel(tree.table, || {
        checks.set(checks.get() + 1);
        // A failed try-lock means the callback is running inside
        // ChainedBuffer::open while an index buffer is still pinned.
        tree.fixture.bm.try_lock().is_err()
    });
    assert_eq!(result, Err(-6));
    assert!(checks.get() > 0);
    tree.assert_no_pins();
    assert!(tree.fixture.bm.lock().unwrap().checkpoint().is_ok());
}

#[test]
fn invalid_and_closed_table_handles_keep_abi_errors() {
    assert!(matches!(
        engine::statistics(u64::MAX),
        Err(code) if code == crate::db::table::GN_E_BAD_HANDLE
    ));
    assert!(matches!(
        engine::is_consistent(u64::MAX),
        Err(code) if code == crate::db::table::GN_E_BAD_HANDLE
    ));

    let tree = Tree::fixed(&[&[1]]);
    engine::close_table(tree.table).unwrap();
    assert!(matches!(
        engine::statistics(tree.table),
        Err(code) if code == crate::db::table::GN_E_CLOSED
    ));
    assert!(matches!(
        engine::is_consistent(tree.table),
        Err(code) if code == crate::db::table::GN_E_CLOSED
    ));
    tree.assert_no_pins();
}
