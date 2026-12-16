use super::*;
use std::collections::BTreeMap;

struct Tree {
    fixture: Fixture,
    table: u64,
    root: i32,
}

impl Tree {
    fn new(root: i32) -> Self {
        Self::from_fixture(Fixture::new(), root)
    }

    fn from_fixture(fixture: Fixture, root: i32) -> Self {
        let table =
            engine::open_table(fixture.handle, root, 7, &[4], Some(2)).unwrap_or_else(|code| {
                let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
                panic!("open table {root}: {code}: {}", message.to_string_lossy())
            });
        Self {
            fixture,
            table,
            root,
        }
    }

    fn delete(&mut self, key: i64, deleted: bool) {
        let (root, actual_deleted) =
            engine::delete_key(self.table, key).unwrap_or_else(|code| {
                let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
                panic!("delete key {key}: {code}: {}", message.to_string_lossy())
            });
        assert_eq!(actual_deleted, deleted, "deleting {key}");
        self.root = root;
    }

    fn leaf(&self, id: i32) -> (Vec<i64>, i32, i32) {
        let mut cache = OpJournal::new(Arc::clone(&self.fixture.bm));
        let node = cache.get(id).unwrap();
        let leaf = node.as_fixed_leaf(2).unwrap();
        let result = (
            (0..leaf.key_count()).map(|index| leaf.key(index)).collect(),
            leaf.previous_leaf(),
            leaf.next_leaf(),
        );
        for index in 0..leaf.key_count() {
            assert_eq!(leaf.body(index), body_for(leaf.key(index)));
        }
        cache.release_all().unwrap();
        assert_eq!(self.fixture.bm.lock().unwrap().lock_count(), 0);
        result
    }

    fn children_of(&self, id: i32) -> Vec<(i64, i32)> {
        let mut cache = OpJournal::new(Arc::clone(&self.fixture.bm));
        let node = cache.get(id).unwrap();
        let interior = node.as_interior().unwrap();
        let result = (0..interior.key_count())
            .map(|index| (interior.key(index), interior.child(index)))
            .collect();
        cache.release_all().unwrap();
        result
    }

    fn children(&self) -> Vec<(i64, i32)> {
        self.children_of(self.root)
    }

    fn check_no_pins(&self) {
        assert_eq!(self.fixture.bm.lock().unwrap().lock_count(), 0);
        assert!(self.fixture.bm.lock().unwrap().checkpoint().is_ok());
    }

    // Check separator agreement, occupancy bounds, leaf ordering/links and bodies.
    fn check_model(&self, model: &BTreeMap<i64, Vec<u8>>) {
        self.check_no_pins();
        assert_eq!(self.root < 0, model.is_empty());
        if model.is_empty() {
            return;
        }
        let mut leaves = Vec::new();
        let mut seen = std::collections::HashSet::new();
        self.walk(self.root, model, &mut leaves, &mut seen);
        let mut leaf_ids = std::collections::HashSet::new();
        for (_, _, _, id) in &leaves {
            assert!(leaf_ids.insert(*id), "duplicate leaf {id}");
        }
        assert_eq!(
            leaves
                .iter()
                .map(|(keys, _, _, _)| keys.clone())
                .flatten()
                .collect::<Vec<_>>(),
            model.keys().copied().collect::<Vec<_>>()
        );
        for (index, (_, previous, next, _)) in leaves.iter().enumerate() {
            assert_eq!(*previous, if index == 0 { -1 } else { leaves[index - 1].3 });
            assert_eq!(*next, leaves.get(index + 1).map_or(-1, |entry| entry.3));
        }
    }

    fn walk(
        &self,
        id: i32,
        model: &BTreeMap<i64, Vec<u8>>,
        leaves: &mut Vec<(Vec<i64>, i32, i32, i32)>,
        seen: &mut std::collections::HashSet<i32>,
    ) {
        assert!(seen.insert(id), "cycle or duplicate child {id}");
        let mut cache = OpJournal::new(Arc::clone(&self.fixture.bm));
        let node = cache.get(id).unwrap();
        if let Some(interior) = node.as_interior() {
            assert!(interior.key_count() >= 2);
            assert!(interior.key_count() <= 84);
            let mut first = true;
            let mut children = Vec::new();
            for index in 0..interior.key_count() {
                let child_id = interior.child(index);
                let child = cache.get(child_id).unwrap();
                let child_min = child.as_interior().map_or_else(
                    || child.as_fixed_leaf(2).unwrap().key(0),
                    |node| node.key(0),
                );
                assert_eq!(interior.key(index), child_min);
                if first && id != self.root {
                    assert!(interior.key_count() > 42);
                }
                first = false;
                children.push(child_id);
            }
            // A nested verifier cache must not re-get a child still pinned by
            // this cache. Parent validation is complete, so release it first.
            cache.release_all().unwrap();
            drop(node);
            for child_id in children {
                self.walk(child_id, model, leaves, seen);
            }
        } else {
            let leaf = node.as_fixed_leaf(2).unwrap();
            assert!(leaf.key_count() <= 100);
            let keys = (0..leaf.key_count()).map(|index| leaf.key(index)).collect();
            leaves.push((keys, leaf.previous_leaf(), leaf.next_leaf(), id));
            cache.release_all().unwrap();
        }
    }
}

fn linked_leaves(fixture: &Fixture, groups: &[&[i64]]) -> (Vec<i32>, Vec<(i64, i32)>) {
    let mut ids = Vec::new();
    let mut children = Vec::new();
    for (index, keys) in groups.iter().enumerate() {
        let previous = if index == 0 { -1 } else { ids[index - 1] };
        let id = fixture.install(&fixed_leaf_keys(keys, previous, -1));
        if index > 0 {
            let bytes = fixed_leaf_keys(
                groups[index - 1],
                if index == 1 { -1 } else { ids[index - 2] },
                id,
            );
            fixture.replace(ids[index - 1], &bytes);
        }
        ids.push(id);
        children.push((keys[0], id));
    }
    (ids, children)
}

fn interior_fixture(fixture: &Fixture, counts: &[usize]) -> (i32, Vec<i32>) {
    let mut ids = Vec::new();
    let mut root_children = Vec::new();
    for (group, &count) in counts.iter().enumerate() {
        let mut leaves = Vec::new();
        let mut children = Vec::new();
        for index in 0..count {
            let base = (group * 1000 + index * 10) as i64;
            let id = fixture.install(&fixed_leaf_keys(&[base], -1, -1));
            leaves.push(id);
            children.push((base, id));
        }
        let id = fixture.install(&interior_children(&children));
        ids.push(id);
        root_children.push((children[0].0, id));
    }
    // Keep the tested parent above half-full so the assertions isolate
    // child rebalancing rather than triggering a second-level merge.
    if counts.len() > 2 {
        for index in counts.len()..44 {
            let base = 100_000 + index * 1000;
            let id = fixture.install(&interior_children(&[
                (
                    base as i64,
                    fixture.install(&fixed_leaf_keys(&[base as i64], -1, -1)),
                ),
                (
                    base as i64 + 10,
                    fixture.install(&fixed_leaf_keys(&[base as i64 + 10], -1, -1)),
                ),
            ]));
            root_children.push((base as i64, id));
        }
    }
    let parent = fixture.install(&interior_children(&root_children));
    let other = fixture.install(&interior_children(&[
        (
            1_000_000,
            fixture.install(&fixed_leaf_keys(&[1_000_000, 1_000_001], -1, -1)),
        ),
        (
            1_000_010,
            fixture.install(&fixed_leaf_keys(&[1_000_010, 1_000_011], -1, -1)),
        ),
    ]));
    let extra = fixture.install(&interior_children(&[
        (
            2_000_000,
            fixture.install(&fixed_leaf_keys(&[2_000_000, 2_000_001], -1, -1)),
        ),
        (
            2_000_010,
            fixture.install(&fixed_leaf_keys(&[2_000_010, 2_000_011], -1, -1)),
        ),
    ]));
    let root = fixture.install(&interior_children(&[
        (root_children[0].0, parent),
        (1_000_000, other),
        (2_000_000, extra),
    ]));
    (root, ids)
}

#[test]
fn deletes_first_middle_and_last_key_and_shifts_bodies() {
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&[10, 20, 30], -1, -1));
    let mut tree = Tree::from_fixture(fixture, root);
    tree.delete(20, true);
    assert_eq!(tree.leaf(root).0, [10, 30]);
    tree.delete(10, true);
    assert_eq!(tree.leaf(root).0, [30]);
    tree.delete(30, true);
    assert_eq!(engine::get_body(tree.table, 30), Ok(None));
    tree.check_no_pins();
}

#[test]
fn missing_key_is_a_noop_even_in_single_record_leaf() {
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&[10], -1, -1));
    let mut tree = Tree::from_fixture(fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    tree.delete(9, false);
    tree.delete(11, false);
    assert_eq!(tree.leaf(root).0, [10]);
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count);
    tree.check_no_pins();
}

#[test]
fn empty_leaf_unlinks_both_siblings_and_deletes_buffer() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10], &[20], &[30]]);
    let root = fixture.install(&interior_children(&children));
    let mut tree = Tree::from_fixture(fixture, root);
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.delete(20, true);
    assert_eq!(tree.leaf(ids[0]), (vec![10], -1, ids[2]));
    assert_eq!(tree.leaf(ids[2]), (vec![30], ids[0], -1));
    assert_eq!(
        tree.children()
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [10, 30]
    );
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(ids[1]).is_err());
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 1);
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
    tree.check_no_pins();
}

#[test]
fn first_key_change_updates_all_ancestor_separators() {
    let fixture = Fixture::new();
    let (leaves, children) = linked_leaves(&fixture, &[&[10, 11], &[20, 21]]);
    let middle = fixture.install(&interior_children(&children));
    let other = fixture.install(&fixed_leaf_keys(&[1000], -1, -1));
    let root = fixture.install(&interior_children(&[(10, middle), (1000, other)]));
    let mut tree = Tree::from_fixture(fixture, root);
    tree.delete(10, true);
    assert_eq!(tree.children_of(middle)[0].0, 11);
    assert_eq!(tree.children()[0].0, 11);
    assert_eq!(tree.leaf(leaves[0]).0, [11]);
    assert_eq!(engine::get_body(tree.table, 10), Ok(None));
    assert_eq!(engine::get_body(tree.table, 11), Ok(Some(body_for(11))));
    tree.check_no_pins();
}

#[test]
fn two_child_root_collapses_to_surviving_leaf() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10, 11], &[20, 21]]);
    let root = fixture.install(&interior_children(&children));
    let mut tree = Tree::from_fixture(fixture, root);
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.delete(10, true);
    tree.delete(11, true);
    assert_eq!(tree.root, ids[1]);
    assert_eq!(tree.leaf(ids[1]), (vec![20, 21], -1, -1));
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(root).is_err());
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 2);
    tree.check_no_pins();
}

#[test]
fn delete_to_empty_publishes_root_minus_one_and_frees_all_buffers() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10, 11], &[20, 21]]);
    let root = fixture.install(&interior_children(&children));
    let mut tree = Tree::from_fixture(fixture, root);
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.delete(20, true);
    assert_eq!(
        tree.children()
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [10, 21]
    );
    tree.delete(21, true);
    assert_eq!(tree.root, ids[0]);
    tree.delete(10, true);
    tree.delete(11, true);
    assert_eq!(tree.root, -1);
    assert_eq!(engine::get_body(tree.table, 10), Ok(None));
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 3);
    tree.check_no_pins();
    let mut tree = tree;
    tree.put_reinsert_smoke();
}

impl Tree {
    fn put_reinsert_smoke(&mut self) {
        let (root, inserted) = engine::put_body(self.table, 42, &body_for(42)).unwrap();
        assert!(inserted);
        self.root = root;
        assert_eq!(self.leaf(root).0, [42]);
        self.delete(42, true);
        assert_eq!(self.root, -1);
        self.check_no_pins();
    }
}

#[test]
fn interior_merge_prefers_right_sibling_and_deletes_it() {
    let fixture = Fixture::new();
    let (root, ids) = interior_fixture(&fixture, &[43, 42, 3, 2]);
    let mut tree = Tree::from_fixture(fixture, root);
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.delete(0, true);
    assert_eq!(tree.root, root);
    let parent = tree.children()[0].1;
    assert_eq!(tree.children_of(parent)[0].1, ids[0]);
    let merged = tree.children_of(ids[0]);
    assert_eq!(merged.len(), 84);
    assert_eq!(merged[0].0, 10);
    assert_eq!(merged[1].0, 20);
    assert_eq!(merged[42].0, 1000);
    assert_eq!(merged[83].0, 1410);
    assert_eq!(tree.children_of(parent)[1].1, ids[2]);
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(ids[1]).is_err());
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 2);
    tree.check_no_pins();
}

#[test]
fn interior_redistribution_prefers_right_sibling_over_left() {
    let fixture = Fixture::new();
    let (root, ids) = interior_fixture(&fixture, &[42, 43, 82]);
    let mut tree = Tree::from_fixture(fixture, root);
    tree.delete(1000, true);
    assert_eq!(tree.root, root);
    let parent = tree.children()[0].1;
    assert_eq!(tree.children_of(parent)[1].0, 1010);
    assert_eq!(tree.children_of(parent)[2].0, tree.children_of(ids[2])[0].0);
    assert_eq!(tree.children_of(ids[0]).len(), 42);
    assert_eq!(tree.children_of(ids[1]).len(), 62);
    tree.check_no_pins();
}

#[test]
fn rightmost_interior_redistributes_with_left_sibling() {
    let fixture = Fixture::new();
    let (root, ids) = interior_fixture(&fixture, &[82, 43]);
    let mut tree = Tree::from_fixture(fixture, root);
    tree.delete(1000, true);
    assert_eq!(tree.root, root);
    assert_eq!(tree.children_of(ids[0]).len(), 62);
    assert_eq!(tree.children_of(ids[1]).len(), 62);
    let parent = tree.children()[0].1;
    assert_eq!(tree.children_of(parent)[1].0, tree.children_of(ids[1])[0].0);
    tree.check_no_pins();
}

#[test]
fn interior_merge_at_threshold_eliminates_right_child() {
    let fixture = Fixture::new();
    let (root, ids) = interior_fixture(&fixture, &[42, 43, 42, 2]);
    let mut tree = Tree::from_fixture(fixture, root);
    tree.delete(1000, true);
    assert_eq!(tree.root, root);
    let parent = tree.children()[0].1;
    assert_eq!(tree.children_of(parent)[1].1, ids[1]);
    let merged = tree.children_of(ids[1]);
    assert_eq!(merged.len(), 84);
    assert_eq!(merged[0].0, 1010);
    assert_eq!(merged[83].0, 2410);
    assert_eq!(tree.children_of(tree.children()[0].1)[1].0, 1010);
    assert_eq!(tree.children_of(parent)[2].1, ids[3]);
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(ids[2]).is_err());
    tree.check_no_pins();
}

#[test]
fn error_during_sibling_repair_aborts_leaf_mutation_and_preserves_root() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10], &[20]]);
    let malformed = fixture.install(&[9; 64]);
    let bytes = fixed_leaf_keys(&[10], -1, malformed);
    fixture.replace(ids[0], &bytes);
    let root = fixture.install(&interior_children(&children));
    let tree = Tree::from_fixture(fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    assert_eq!(engine::delete_key(tree.table, 10), Err(GN_E_INTERNAL));
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count);
    assert_eq!(tree.leaf(ids[0]).0, [10]);
    assert_eq!(tree.leaf(ids[1]).0, [20]);
    assert_eq!(tree.children()[0].1, ids[0]);
    tree.check_no_pins();
}

#[test]
fn error_after_staging_leaf_deletion_restores_root_links_and_counts() {
    let fixture = Fixture::new();
    let mut children = Vec::new();
    let mut ids = Vec::new();
    for key in 0..43 {
        let id = fixture.install(&fixed_leaf_keys(&[key], -1, -1));
        ids.push(id);
        children.push((key, id));
    }
    let middle = fixture.install(&interior_children(&children));
    // Root-open validation accepts this shape, but balancing the deficient
    // middle node fails after the leaf deletion has been staged.
    let missing = fixture.bm.lock().unwrap().index_count() + 1;
    let root = fixture.install(&interior_children(&[(0, middle), (1000, missing)]));
    let tree = Tree::from_fixture(fixture, root);
    let root_before = bm_bytes(&tree.fixture, root);
    let middle_before = bm_bytes(&tree.fixture, middle);
    let leaf_before = bm_bytes(&tree.fixture, ids[42]);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    assert_eq!(engine::delete_key(tree.table, 42), Err(GN_E_INTERNAL));
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count);
    assert_eq!(bm_bytes(&tree.fixture, root), root_before);
    assert_eq!(bm_bytes(&tree.fixture, middle), middle_before);
    assert_eq!(bm_bytes(&tree.fixture, ids[42]), leaf_before);
    assert_eq!(tree.leaf(ids[42]), (vec![42], -1, -1));
    assert_eq!(engine::get_body(tree.table, 42), Ok(Some(body_for(42))));
    tree.check_no_pins();
}

fn bm_bytes(fixture: &Fixture, id: i32) -> Vec<u8> {
    let mut bm = fixture.bm.lock().unwrap();
    let bytes = bm.get_buffer(id).unwrap();
    bm.release_buffer(id, &bytes, false, false).unwrap();
    bytes
}

fn assert_recovery_error(result: Result<impl std::fmt::Debug, i32>) {
    assert!(matches!(result, Err(GN_E_INTERNAL)));
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
    assert!(
        message.to_string_lossy().contains("recover"),
        "unexpected error: {}",
        message.to_string_lossy()
    );
}

fn assert_failed_table_is_fail_closed(tree: &Tree) {
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(!tree.fixture.bm.lock().unwrap().is_corrupted());
    assert_recovery_error(engine::get_body(tree.table, 10));
    assert_recovery_error(engine::get_body(tree.table, 20));
    assert_recovery_error(engine::has_key(tree.table, 10));
    assert_recovery_error(engine::put_body(tree.table, 30, &body_for(30)));
    assert_recovery_error(engine::delete_key(tree.table, 20));
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn dirty_release_failure_during_delete_commit_is_fail_closed() {
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&[10, 20], -1, -1));
    let tree = Tree::from_fixture(fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.fixture
        .bm
        .lock()
        .unwrap()
        .fail_next_dirty_release_after_io();
    assert_eq!(engine::delete_key(tree.table, 10), Err(GN_E_INTERNAL));
    // Bm flushed the dirty leaf before reporting failure. The engine cannot
    // roll those bytes back and must quarantine the table instead.
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count + 1);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count);
    assert_failed_table_is_fail_closed(&tree);
}

#[test]
fn dirty_release_failure_skips_staged_physical_deletes_and_is_fail_closed() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10], &[20, 21]]);
    let root = fixture.install(&interior_children(&children));
    let tree = Tree::from_fixture(fixture, root);
    let root_before = bm_bytes(&tree.fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.fixture
        .bm
        .lock()
        .unwrap()
        .fail_next_dirty_release_after_io();
    assert_eq!(engine::delete_key(tree.table, 10), Err(GN_E_INTERNAL));
    // The surviving leaf's repaired link was flushed, but neither the
    // emptied leaf nor the old root may be physically deleted afterwards.
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count + 1);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count);
    assert_eq!(bm_bytes(&tree.fixture, root), root_before);
    assert_eq!(tree.leaf(ids[1]), (vec![20, 21], -1, -1));
    assert_failed_table_is_fail_closed(&tree);
}

#[test]
fn physical_delete_failure_during_delete_commit_is_fail_closed() {
    let fixture = Fixture::new();
    let (ids, children) = linked_leaves(&fixture, &[&[10], &[20], &[30]]);
    let root = fixture.install(&interior_children(&children));
    let tree = Tree::from_fixture(fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.fixture.bm.lock().unwrap().fail_next_delete_after_io();
    assert_eq!(engine::delete_key(tree.table, 20), Err(GN_E_INTERNAL));
    // Both sibling-link writes, the root separator update, and the
    // physical leaf free completed.
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count + 4);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 1);
    assert_failed_table_is_fail_closed(&tree);
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(ids[1]).is_err());
}

#[test]
fn physical_delete_failure_of_old_root_is_fail_closed() {
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&[10], -1, -1));
    let tree = Tree::from_fixture(fixture, root);
    let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
    let free_count = tree.fixture.bm.lock().unwrap().free_count();
    tree.fixture.bm.lock().unwrap().fail_next_delete_after_io();
    assert_eq!(engine::delete_key(tree.table, 10), Err(GN_E_INTERNAL));
    assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count + 1);
    assert_eq!(tree.fixture.bm.lock().unwrap().free_count(), free_count + 1);
    assert_failed_table_is_fail_closed(&tree);
    assert!(tree.fixture.bm.lock().unwrap().get_buffer(root).is_err());
}

#[test]
fn deterministic_random_put_delete_matches_sorted_model() {
    let mut tree = Tree::new(-1);
    let mut model = BTreeMap::new();
    let mut state = 0x5eed_c0de_1234_5678u64;
    for step in 0..1200 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let key = (state % 401) as i64 - 200;
        if state & 0x8000_0000_0000_0000 != 0 {
            let existed = model.insert(key, body_for(key)).is_some();
            let (root, inserted) = engine::put_body(tree.table, key, &body_for(key)).unwrap();
            tree.root = root;
            assert_eq!(inserted, !existed, "put step {step}, key {key}");
        } else {
            let deleted = model.remove(&key).is_some();
            tree.delete(key, deleted);
        }
        assert_eq!(
            engine::get_body(tree.table, key),
            Ok(model.get(&key).cloned()),
            "lookup step {step}, key {key}"
        );
        if step % 40 == 0 {
            tree.check_model(&model);
        }
    }
    tree.check_model(&model);
    // A deterministic reverse drain forces repeated merges and multi-level collapse.
    let keys: Vec<i64> = model.keys().rev().copied().collect();
    for key in keys {
        assert!(model.remove(&key).is_some());
        tree.delete(key, true);
        tree.check_model(&model);
    }
    assert_eq!(tree.root, -1);
}
