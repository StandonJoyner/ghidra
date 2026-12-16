use super::*;
use crate::db::chained::{NODE_TYPE_DATA, NODE_TYPE_INDEX};
use std::collections::{BTreeMap, HashSet};

const VAR_ENTRY: usize = 13;
const BUFFER_SIZE: usize = 1019;
const INDIRECT_THRESHOLD: usize = 238;

// Hand-encoded Java VarRecNode: entries grow forward, Rec1 then Rec0
// occupy the tail, and offsets point at each record's first byte.
fn variable_leaf_golden() -> Vec<u8> {
    let mut bytes = vec![0xa5; BUFFER_SIZE];
    bytes[0] = 1;
    put_i32(&mut bytes, 1, 2);
    put_i32(&mut bytes, 5, 6);
    put_i32(&mut bytes, 9, 10);
    put_i64(&mut bytes, 13, -8);
    put_i32(&mut bytes, 21, (BUFFER_SIZE - 2) as i32);
    bytes[25] = 0;
    put_i64(&mut bytes, 26, 99);
    put_i32(&mut bytes, 34, (BUFFER_SIZE - 5) as i32);
    bytes[38] = 0;
    bytes[BUFFER_SIZE - 5..BUFFER_SIZE - 2].copy_from_slice(b"cde");
    bytes[BUFFER_SIZE - 2..].copy_from_slice(b"ab");
    bytes
}

fn variable_leaf(records: &[(i64, Vec<u8>)], previous: i32, next: i32) -> Vec<u8> {
    let mut bytes = vec![0; BUFFER_SIZE];
    bytes[0] = 1;
    put_i32(&mut bytes, 1, records.len() as i32);
    put_i32(&mut bytes, 5, previous);
    put_i32(&mut bytes, 9, next);
    let mut offset = BUFFER_SIZE;
    for (index, (key, body)) in records.iter().enumerate() {
        offset -= body.len();
        let entry = LEAF_HEADER + index * VAR_ENTRY;
        put_i64(&mut bytes, entry, *key);
        put_i32(&mut bytes, entry + KEY_SIZE, offset as i32);
        bytes[offset..offset + body.len()].copy_from_slice(body);
    }
    bytes
}

fn patterned(length: usize, seed: u8) -> Vec<u8> {
    (0..length)
        .map(|index| (seed as usize).wrapping_mul(37).wrapping_add(index) as u8)
        .collect()
}

struct Tree {
    fixture: Fixture,
    table: u64,
    root: i32,
}

impl Tree {
    fn new() -> Self {
        let fixture = Fixture::new();
        let table = fixture.open_variable(-1);
        Self {
            fixture,
            table,
            root: -1,
        }
    }

    fn from_fixture(fixture: Fixture, root: i32) -> Self {
        let table = fixture.open_variable(root);
        Self {
            fixture,
            table,
            root,
        }
    }

    fn put(&mut self, key: i64, body: &[u8], inserted: bool) {
        let (root, actual) = engine::put_body(self.table, key, body).expect("variable put");
        assert_eq!(actual, inserted, "insert flag for {key}");
        self.root = root;
    }

    fn delete(&mut self, key: i64, deleted: bool) {
        let (root, actual) = engine::delete_key(self.table, key).expect("variable delete");
        assert_eq!(actual, deleted, "delete flag for {key}");
        self.root = root;
    }

    fn cache_engine(&self) -> engine::Engine {
        engine::Engine {
            bm: Arc::clone(&self.fixture.bm),
            images: Arc::new(Mutex::new(NodeImageStore::new())),
            scoped_cache: false,
            max_key_dirty: false,
            bmgr: self.fixture.handle,
            root: self.root,
            commit_failed: false,
            key_type: crate::db::btree::fieldkey::LONG_KEY_TYPE,
            fixed_length: None,
            schema_version: 7,
            field_types: vec![4],
            view_epoch: 0,
            root_image: None,
            max_key: i64::MIN,
            master: None,
            stored_schema_version: None,
        }
    }

    fn raw(&self, id: i32) -> Vec<u8> {
        let mut bm = self.fixture.bm.lock().unwrap();
        let bytes = bm.get_buffer(id).expect("get raw node");
        let result = bytes.clone();
        bm.release_buffer(id, &bytes, false, false).unwrap();
        result
    }

    fn entries(&self, id: i32) -> Vec<(i64, i32, u8)> {
        let bytes = self.raw(id);
        (0..i32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize)
            .map(|index| {
                let offset = LEAF_HEADER + index * VAR_ENTRY;
                (
                    i64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap()),
                    i32::from_be_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
                    bytes[offset + 12],
                )
            })
            .collect()
    }

    fn children_of(&self, id: i32) -> Vec<(i64, i32)> {
        let bytes = self.raw(id);
        let count = i32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize;
        (0..count)
            .map(|index| {
                let offset = INTERIOR_HEADER + index * INTERIOR_ENTRY;
                (
                    i64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap()),
                    i32::from_be_bytes(bytes[offset + 8..offset + 12].try_into().unwrap()),
                )
            })
            .collect()
    }

    fn check_no_pins(&self) {
        let mut bm = self.fixture.bm.lock().unwrap();
        assert_eq!(bm.lock_count(), 0);
        assert!(bm.checkpoint().is_ok());
    }

    fn check_model(&self, model: &BTreeMap<i64, Vec<u8>>) {
        self.check_no_pins();
        assert_eq!(self.root < 0, model.is_empty());
        if model.is_empty() {
            assert_eq!(self.fixture.bm.lock().unwrap().allocated_count(), 0);
            return;
        }
        let mut leaves = Vec::new();
        let mut seen = HashSet::new();
        self.walk(self.root, model, &mut leaves, &mut seen);
        assert_eq!(
            leaves
                .iter()
                .flat_map(|entry| entry.0.clone())
                .collect::<Vec<_>>(),
            model.keys().copied().collect::<Vec<_>>()
        );
        let mut leaf_ids = HashSet::new();
        for (index, (_, previous, next, id)) in leaves.iter().enumerate() {
            assert_eq!(*previous, if index == 0 { -1 } else { leaves[index - 1].3 });
            assert_eq!(*next, leaves.get(index + 1).map_or(-1, |entry| entry.3));
            assert!(leaf_ids.insert(*id), "duplicate leaf {id}");
        }
        for (key, body) in model {
            assert_eq!(engine::get_body(self.table, *key), Ok(Some(body.clone())));
        }
    }

    fn walk(
        &self,
        id: i32,
        model: &BTreeMap<i64, Vec<u8>>,
        leaves: &mut Vec<(Vec<i64>, i32, i32, i32)>,
        seen: &mut HashSet<i32>,
    ) {
        assert!(seen.insert(id), "cycle or duplicate node {id}");
        let bytes = self.raw(id);
        if bytes[0] == 0 {
            let children = self.children_of(id);
            assert!(children.len() >= 2);
            for (key, child) in children {
                let child_bytes = self.raw(child);
                let child_min = if child_bytes[0] == 0 {
                    i64::from_be_bytes(child_bytes[5..13].try_into().unwrap())
                } else {
                    i64::from_be_bytes(child_bytes[13..21].try_into().unwrap())
                };
                assert_eq!(key, child_min);
                assert!(model.contains_key(&key));
                self.walk(child, model, leaves, seen);
            }
        } else {
            assert_eq!(bytes[0], 1);
            let entries = self.entries(id);
            assert!(!entries.is_empty());
            let keys = entries.iter().map(|entry| entry.0).collect();
            leaves.push((
                keys,
                i32::from_be_bytes(bytes[5..9].try_into().unwrap()),
                i32::from_be_bytes(bytes[9..13].try_into().unwrap()),
                id,
            ));
        }
    }
}

#[test]
fn empty_variable_delete_reports_not_found() {
    // A rootless variable tree is not corrupt: deleting from it is an
    // ordinary "not found", matching the fixed-length path, `has_key` and
    // the Java storage contract. The old `record_length` probe raised an
    // internal error for a legal operation.
    let tree = Tree::new();
    assert_eq!(engine::delete_key(tree.table, 1), Ok((-1, false)));
    tree.check_no_pins();
}

#[test]
fn golden_type1_bytes_and_reverse_payload_round_trip() {
    let golden = variable_leaf_golden();
    let fixture = Fixture::new();
    let root = fixture.install(&golden);
    let table = fixture.open_variable(root);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let node = cache.get(root).unwrap();
    let leaf = node.as_var_leaf(&cache).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert_eq!((leaf.key(0), leaf.key(1)), (-8, 99));
    assert_eq!(leaf.body(0).unwrap(), b"ab");
    assert_eq!(leaf.body(1).unwrap(), b"cde");
    assert_eq!((leaf.previous_leaf(), leaf.next_leaf()), (6, 10));
    assert_eq!(&node.buffer()[..golden.len()], golden.as_slice());
    cache.release_all().unwrap();
    assert_eq!(engine::get_body(table, -8), Ok(Some(b"ab".to_vec())));
    assert_eq!(engine::get_body(table, 99), Ok(Some(b"cde".to_vec())));
    assert_eq!(engine::get_body(table, 0), Ok(None));
}

#[test]
fn threshold_238_is_direct_and_239_uses_a_chain() {
    let mut tree = Tree::new();
    let direct = patterned(INDIRECT_THRESHOLD, 1);
    let indirect = patterned(INDIRECT_THRESHOLD + 1, 2);
    tree.put(7, &direct, true);
    assert_eq!(tree.entries(tree.root)[0].2, 0);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 1);
    tree.put(7, &indirect, false);
    let entry = tree.entries(tree.root)[0];
    assert_eq!(entry.2, 1);
    assert!(entry.1 >= BUFFER_SIZE as i32 - 4);
    let chain_id = i32::from_be_bytes(
        tree.raw(tree.root)[entry.1 as usize..][..4]
            .try_into()
            .unwrap(),
    );
    assert!(chain_id >= 0);
    assert_eq!(tree.raw(chain_id)[0], NODE_TYPE_DATA);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 2);
    assert_eq!(engine::get_body(tree.table, 7), Ok(Some(indirect)));
    tree.check_no_pins();
}

#[test]
fn direct_indirect_updates_replace_storage_and_delete_the_old_chain() {
    let mut tree = Tree::new();
    tree.put(1, b"tiny", true);
    tree.put(1, &patterned(239, 3), false);
    let first_chain = i32::from_be_bytes({
        let entry = tree.entries(tree.root)[0];
        let raw = tree.raw(tree.root);
        raw[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap()
    });
    tree.put(1, &patterned(240, 4), false);
    let second_chain = i32::from_be_bytes({
        let entry = tree.entries(tree.root)[0];
        let raw = tree.raw(tree.root);
        raw[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap()
    });
    assert_ne!(first_chain, second_chain);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 2);
    assert!(tree
        .fixture
        .bm
        .lock()
        .unwrap()
        .get_buffer(first_chain)
        .is_err());
    tree.put(1, &patterned(238, 5), false);
    assert_eq!(tree.entries(tree.root)[0].2, 0);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 1);
    assert!(tree
        .fixture
        .bm
        .lock()
        .unwrap()
        .get_buffer(second_chain)
        .is_err());
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(patterned(238, 5))));
    tree.check_model(&BTreeMap::from([(1, patterned(238, 5))]));
}

#[test]
fn removing_records_and_the_last_leaf_deletes_every_indirect_chain() {
    let mut tree = Tree::new();
    let first = patterned(700, 6);
    let second = patterned(1100, 7);
    tree.put(1, &first, true);
    tree.put(2, &second, true);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 5);
    tree.delete(1, true);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 4);
    assert_eq!(
        tree.raw({
            let entry = tree.entries(tree.root)[0];
            let raw = tree.raw(tree.root);
            i32::from_be_bytes(
                raw[entry.1 as usize..entry.1 as usize + 4]
                    .try_into()
                    .unwrap(),
            )
        })[0],
        NODE_TYPE_INDEX
    );
    assert_eq!(engine::get_body(tree.table, 2), Ok(Some(second)));
    tree.delete(2, true);
    assert_eq!(tree.root, -1);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 0);
    tree.check_no_pins();
}

#[test]
fn sparse_and_empty_bodies_are_opaque_in_direct_and_indirect_storage() {
    let mut tree = Tree::new();
    let sparse = b"\x02\x07sparse\x00\xff\x03value".to_vec();
    let large_sparse = patterned(600, 8);
    tree.put(-1, &[], true);
    tree.put(4, &sparse, true);
    tree.put(9, &large_sparse, true);
    assert_eq!(engine::get_body(tree.table, -1), Ok(Some(vec![])));
    assert_eq!(engine::get_body(tree.table, 4), Ok(Some(sparse.clone())));
    assert_eq!(
        engine::get_body(tree.table, 9),
        Ok(Some(large_sparse.clone()))
    );
    tree.put(4, &[], false);
    tree.put(9, &sparse, false);
    assert_eq!(engine::get_body(tree.table, 4), Ok(Some(vec![])));
    assert_eq!(engine::get_body(tree.table, 9), Ok(Some(sparse)));
    tree.check_no_pins();
}

#[test]
fn split_uses_payload_midpoint_and_corrects_right_offsets() {
    let records: Vec<_> = [(10, 80), (20, 20), (30, 40), (40, 60)]
        .into_iter()
        .map(|(key, len)| (key, patterned(len, key as u8)))
        .collect();
    let fixture = Fixture::new();
    let left_id = fixture.install(&variable_leaf(&records, -1, -1));
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let left = cache.get(left_id).unwrap();
    let right = cache.create(1, left_id, -1).unwrap();
    let mut left_leaf = left.as_var_leaf(&cache).unwrap();
    let mut right_leaf = right.as_var_leaf(&cache).unwrap();
    assert_eq!(left_leaf.split(&mut right_leaf).unwrap(), 1);
    assert_eq!(left_leaf.key_count(), 1);
    assert_eq!(right_leaf.key_count(), 3);
    assert_eq!(
        (0..3)
            .map(|index| right_leaf.key(index))
            .collect::<Vec<_>>(),
        [20, 30, 40]
    );
    for (index, (_, body)) in records.iter().enumerate() {
        let actual = if index == 0 {
            left_leaf.body(0).unwrap()
        } else {
            right_leaf.body(index - 1).unwrap()
        };
        assert_eq!(actual, *body);
    }
    let right_bytes = right.buffer();
    let offsets: Vec<_> = (0..3)
        .map(|index| {
            i32::from_be_bytes(
                right_bytes[21 + index * VAR_ENTRY..25 + index * VAR_ENTRY]
                    .try_into()
                    .unwrap(),
            )
        })
        .collect();
    assert_eq!(offsets, [999, 959, 899]);
    drop(right_bytes);
    cache.release_all().unwrap();
}

#[test]
fn root_split_propagates_the_new_lower_minimum_and_preserves_bodies() {
    let records: Vec<_> = (0..10).map(|key| (key, patterned(80, key as u8))).collect();
    let fixture = Fixture::new();
    let old_root = fixture.install(&variable_leaf(&records, -1, -1));
    let mut tree = Tree::from_fixture(fixture, old_root);
    let new_body = patterned(80, 99);
    tree.put(-1, &new_body, true);
    let children = tree.children_of(tree.root);
    assert_eq!(
        children.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [-1, 4]
    );
    assert_eq!(
        tree.entries(children[0].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        (-1..4).collect::<Vec<_>>()
    );
    assert_eq!(
        tree.entries(children[1].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        (4..10).collect::<Vec<_>>()
    );
    assert_eq!(engine::get_body(tree.table, -1), Ok(Some(new_body)));
    let mut model: BTreeMap<_, _> = records.into_iter().collect();
    for (key, body) in &model {
        assert_eq!(engine::get_body(tree.table, *key), Ok(Some(body.clone())));
    }
    model.insert(-1, patterned(80, 99));
    tree.check_model(&model);
}

#[test]
fn oversized_update_reinserts_and_splits_without_losing_neighbors() {
    let records: Vec<_> = (0..10).map(|key| (key, patterned(80, key as u8))).collect();
    let fixture = Fixture::new();
    let root = fixture.install(&variable_leaf(&records, -1, -1));
    let mut tree = Tree::from_fixture(fixture, root);
    let replacement = patterned(238, 55);
    {
        let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
        let node = cache.get(root).unwrap();
        let leaf = node.as_var_leaf(&cache).unwrap();
        assert!(!leaf.can_update(5, replacement.len()));
        cache.release_all().unwrap();
    }
    tree.put(5, &replacement, false);
    let children = tree.children_of(tree.root);
    assert_eq!(
        children.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 3]
    );
    assert_eq!(
        tree.entries(children[0].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert_eq!(
        tree.entries(children[1].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [3, 4, 5, 6, 7, 8, 9]
    );
    assert_eq!(
        engine::get_body(tree.table, 5),
        Ok(Some(replacement.clone()))
    );
    for (key, body) in &records {
        if *key != 5 {
            assert_eq!(engine::get_body(tree.table, *key), Ok(Some(body.clone())));
        }
    }
    let mut model: BTreeMap<_, _> = records.into_iter().collect();
    model.insert(5, replacement);
    tree.check_model(&model);
}

#[test]
fn oversized_update_in_left_half_reinserts_without_losing_neighbors() {
    let records: Vec<_> = (0..10).map(|key| (key, patterned(80, key as u8))).collect();
    let fixture = Fixture::new();
    let root = fixture.install(&variable_leaf(&records, -1, -1));
    let mut tree = Tree::from_fixture(fixture, root);
    let replacement = patterned(238, 55);
    {
        let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
        let node = cache.get(root).unwrap();
        let leaf = node.as_var_leaf(&cache).unwrap();
        assert!(!leaf.can_update(1, replacement.len()));
        cache.release_all().unwrap();
    }
    tree.put(1, &replacement, false);
    let children = tree.children_of(tree.root);
    assert_eq!(
        children.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 4]
    );
    assert_eq!(
        tree.entries(children[0].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    assert_eq!(
        engine::get_body(tree.table, 1),
        Ok(Some(replacement.clone()))
    );
    let mut model: BTreeMap<_, _> = records.into_iter().collect();
    model.insert(1, replacement);
    tree.check_model(&model);
}

#[test]
fn failed_chain_creation_rolls_back_node_bytes_and_allocation() {
    let mut tree = Tree::new();
    let original = patterned(70, 11);
    tree.put(1, &original, true);
    let root_before = tree.raw(tree.root);
    let allocated_before = tree.fixture.bm.lock().unwrap().allocated_count();
    let mut cache_engine = tree.cache_engine();
    let error = engine::with_node_cache(&mut cache_engine, false, |cache| {
        cache.fail_next_chain_put();
        let node = cache.get(tree.root)?;
        let mut leaf = node.as_var_leaf(cache).unwrap();
        leaf.update(0, &patterned(239, 12))?;
        Ok(())
    })
    .expect_err("put failure");
    assert_eq!(error, GN_E_INTERNAL);
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
    assert_eq!(
        message.to_string_lossy(),
        "injected dirty release failure after I/O"
    );
    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(original)));
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before
    );
    tree.check_no_pins();
}

#[test]
fn failed_chain_creation_preserves_existing_indirect_record_without_leaks() {
    let mut tree = Tree::new();
    let original = patterned(239, 13);
    tree.put(1, &original, true);
    let root_before = tree.raw(tree.root);
    let entry = tree.entries(tree.root)[0];
    let old_chain = i32::from_be_bytes(
        root_before[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap(),
    );
    let chain_before = tree.raw(old_chain);
    let allocated_before = tree.fixture.bm.lock().unwrap().allocated_count();
    let mut cache_engine = tree.cache_engine();
    let error = engine::with_node_cache(&mut cache_engine, false, |cache| {
        cache.fail_next_chain_put();
        let node = cache.get(tree.root)?;
        let mut leaf = node.as_var_leaf(cache).unwrap();
        leaf.update(0, &patterned(700, 14))?;
        Ok(())
    })
    .expect_err("put failure");
    assert_eq!(error, GN_E_INTERNAL);
    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(tree.raw(old_chain), chain_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(original)));
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before
    );
    tree.check_no_pins();
}

#[test]
fn aborted_operation_reclaims_a_successfully_created_chain() {
    let mut tree = Tree::new();
    let original = patterned(70, 24);
    tree.put(1, &original, true);
    let root_before = tree.raw(tree.root);
    let allocated_before = tree.fixture.bm.lock().unwrap().allocated_count();
    let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
    let node = cache.get(tree.root).unwrap();
    let mut leaf = node.as_var_leaf(&cache).unwrap();
    assert!(leaf.insert(1, 2, &patterned(239, 25)).unwrap());
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before + 1
    );
    assert!(cache.get(i32::MAX).is_err());
    cache.abort().unwrap();

    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(original)));
    assert_eq!(engine::get_body(tree.table, 2), Ok(None));
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before
    );
    tree.check_no_pins();
}

#[test]
fn aborted_remove_preserves_the_retired_chain_until_publication() {
    let mut tree = Tree::new();
    let first = patterned(239, 15);
    let second = patterned(239, 16);
    tree.put(1, &first, true);
    tree.put(2, &second, true);
    let root_before = tree.raw(tree.root);
    let entry = tree.entries(tree.root)[0];
    let old_chain = i32::from_be_bytes(
        root_before[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap(),
    );
    let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
    let node = cache.get(tree.root).unwrap();
    let mut leaf = node.as_var_leaf(&cache).unwrap();
    leaf.remove(0).unwrap();
    assert!(tree.fixture.bm.lock().unwrap().is_allocated(old_chain));
    cache.abort().unwrap();

    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(first)));
    assert_eq!(engine::get_body(tree.table, 2), Ok(Some(second)));
    tree.check_no_pins();
}

#[test]
fn aborted_update_preserves_the_retired_chain_until_publication() {
    let mut tree = Tree::new();
    let original = patterned(239, 17);
    tree.put(1, &original, true);
    let root_before = tree.raw(tree.root);
    let entry = tree.entries(tree.root)[0];
    let old_chain = i32::from_be_bytes(
        root_before[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap(),
    );
    let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
    let node = cache.get(tree.root).unwrap();
    let mut leaf = node.as_var_leaf(&cache).unwrap();
    assert!(leaf.update(0, b"direct").unwrap());
    assert!(tree.fixture.bm.lock().unwrap().is_allocated(old_chain));
    cache.abort().unwrap();

    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(original)));
    tree.check_no_pins();
}

#[test]
fn aborted_leaf_deletion_preserves_all_chains_until_publication() {
    let mut tree = Tree::new();
    let first = patterned(239, 18);
    let second = patterned(700, 19);
    tree.put(1, &first, true);
    tree.put(2, &second, true);
    let root_before = tree.raw(tree.root);
    let chains: Vec<_> = tree
        .entries(tree.root)
        .iter()
        .map(|entry| {
            i32::from_be_bytes(
                root_before[entry.1 as usize..entry.1 as usize + 4]
                    .try_into()
                    .unwrap(),
            )
        })
        .collect();
    let allocated_before = tree.fixture.bm.lock().unwrap().allocated_count();
    let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
    let node = cache.get(tree.root).unwrap();
    let leaf = node.as_var_leaf(&cache).unwrap();
    leaf.delete_chains().unwrap();
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before
    );
    cache.abort().unwrap();

    assert_eq!(tree.raw(tree.root), root_before);
    for id in chains {
        assert!(tree.fixture.bm.lock().unwrap().is_allocated(id));
    }
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(first)));
    assert_eq!(engine::get_body(tree.table, 2), Ok(Some(second)));
    tree.check_no_pins();
}

#[test]
fn failed_node_publication_preserves_retired_chains_and_quarantines_table() {
    let mut tree = Tree::new();
    let original = patterned(239, 20);
    tree.put(1, &original, true);
    let entry = tree.entries(tree.root)[0];
    let old_chain = i32::from_be_bytes({
        let raw = tree.raw(tree.root);
        raw[entry.1 as usize..entry.1 as usize + 4]
            .try_into()
            .unwrap()
    });
    tree.fixture
        .bm
        .lock()
        .unwrap()
        .fail_next_dirty_release_after_io();

    let error = engine::put_body(tree.table, 1, b"direct").expect_err("publication failure");
    assert_eq!(error, GN_E_INTERNAL);
    assert!(tree.fixture.bm.lock().unwrap().is_allocated(old_chain));
    let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
    let node = cache.get(tree.root).unwrap();
    let leaf = node.as_var_leaf(&cache).unwrap();
    assert_eq!(leaf.body(0).unwrap(), b"direct");
    cache.release_all().unwrap();
    let error = engine::get_body(tree.table, 1).expect_err("quarantined table");
    assert_eq!(error, GN_E_INTERNAL);
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
    assert_eq!(
        message.to_string_lossy(),
        "table commit failed; recover BufferMgr and reopen the table"
    );
    tree.check_no_pins();
}

#[test]
fn retired_chain_cleanup_failure_occurs_after_publication_and_quarantines_table() {
    let mut tree = Tree::new();
    tree.put(1, &patterned(239, 21), true);
    tree.fixture.bm.lock().unwrap().fail_next_delete_after_io();

    let error = engine::put_body(tree.table, 1, b"direct").expect_err("cleanup failure");
    assert_eq!(error, GN_E_INTERNAL);
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
    assert_eq!(
        message.to_string_lossy(),
        "injected physical delete failure after I/O"
    );
    assert_eq!(
        tree.entries(tree.root)[0].2,
        0,
        "node publication preceded cleanup"
    );
    assert_eq!(engine::get_body(tree.table, 1), Err(GN_E_INTERNAL));
    tree.check_no_pins();
}

#[test]
fn abort_cleanup_failure_does_not_replace_the_operation_error_or_leak_buffers() {
    let mut tree = Tree::new();
    let original = patterned(70, 22);
    tree.put(1, &original, true);
    let root_before = tree.raw(tree.root);
    let allocated_before = tree.fixture.bm.lock().unwrap().allocated_count();
    tree.fixture.bm.lock().unwrap().fail_next_delete_after_io();
    let mut cache_engine = tree.cache_engine();
    let error = engine::with_node_cache(&mut cache_engine, false, |cache| {
        cache.fail_next_chain_put();
        let node = cache.get(tree.root)?;
        let mut leaf = node.as_var_leaf(cache).unwrap();
        leaf.update(0, &patterned(239, 23))?;
        Ok(())
    })
    .expect_err("put failure");
    assert_eq!(error, GN_E_INTERNAL);
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
    assert_eq!(
        message.to_string_lossy(),
        "injected dirty release failure after I/O"
    );
    assert_eq!(tree.raw(tree.root), root_before);
    assert_eq!(engine::get_body(tree.table, 1), Ok(Some(original)));
    assert_eq!(
        tree.fixture.bm.lock().unwrap().allocated_count(),
        allocated_before
    );
    tree.check_no_pins();
}

#[test]
fn deterministic_random_variable_operations_match_model_and_reopen() {
    let mut tree = Tree::new();
    let mut model = BTreeMap::new();
    let mut state = 0x7a11_0dd0_5eed_1234u64;
    for step in 0..900 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let key = (state % 181) as i64 - 90;
        if state & 1 == 0 {
            let length = [0, 3, 40, 238, 239, 513, 1015, 2000][(state >> 16) as usize % 8];
            let body = patterned(length, state as u8);
            let existed = model.insert(key, body.clone()).is_some();
            let (root, inserted) = engine::put_body(tree.table, key, &body).unwrap();
            tree.root = root;
            assert_eq!(inserted, !existed, "put step {step}, key {key}");
        } else {
            let was_empty = model.is_empty();
            let deleted = model.remove(&key).is_some();
            if was_empty {
                assert_eq!(engine::delete_key(tree.table, key), Err(GN_E_INTERNAL));
            } else {
                tree.delete(key, deleted);
            }
        }
        assert_eq!(
            engine::get_body(tree.table, key),
            Ok(model.get(&key).cloned()),
            "step {step}"
        );
        if step % 75 == 0 {
            tree.check_model(&model);
        }
    }
    tree.check_model(&model);
    let old_table = tree.table;
    let reopened = tree.fixture.open_variable(tree.root);
    for (key, body) in &model {
        assert_eq!(engine::get_body(reopened, *key), Ok(Some(body.clone())));
    }
    engine::close_table(old_table).unwrap();
    engine::dispose_table(old_table).unwrap();
    engine::close_table(reopened).unwrap();
    engine::dispose_table(reopened).unwrap();
    tree.check_no_pins();
}

// LS-1 D4 npp 4-page diff regression: Java `VarRecNode.updateRecord`
// (`db/VarRecNode.java:326-330`) deletes a record that cannot grow in place
// and re-adds it by descending from the root the removal returned. When the
// record is its leaf's leftmost key, the removal advances the leaf's
// separator, so the re-add descends into the *previous* leaf and fills
// (here: appends a new leaf after) that leaf instead of splitting the old
// one. The native engine used to remove and re-insert inside the same leaf.
#[test]
fn oversized_update_redescends_into_the_previous_leaf() {
    let left_records: Vec<_> = (0..68).map(|key| (key, vec![key as u8])).collect();
    let right_records: Vec<_> = (1000..1070).map(|key| (key, vec![0xaa])).collect();
    let fixture = Fixture::new();
    let left_id = fixture.install(&variable_leaf(&left_records, -1, -1));
    let right_id = fixture.install(&variable_leaf(&right_records, -1, -1));
    fixture.replace(left_id, &variable_leaf(&left_records, -1, right_id));
    fixture.replace(right_id, &variable_leaf(&right_records, left_id, -1));
    let root = fixture.install(&interior_children(&[(0, left_id), (1000, right_id)]));
    let mut tree = Tree::from_fixture(fixture, root);
    let replacement = patterned(50, 9);
    {
        let mut cache = OpJournal::new(Arc::clone(&tree.fixture.bm));
        let right = cache.get(right_id).unwrap();
        let leaf = right.as_var_leaf(&cache).unwrap();
        assert!(!leaf.can_update(0, replacement.len()));
        cache.release_all().unwrap();
    }

    tree.put(1000, &replacement, false);

    let children = tree.children_of(tree.root);
    assert_eq!(
        children.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 1000, 1001]
    );
    assert_eq!(
        tree.entries(children[0].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        (0..68).collect::<Vec<_>>()
    );
    assert_eq!(
        tree.entries(children[1].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        [1000]
    );
    assert_eq!(
        tree.entries(children[2].1)
            .iter()
            .map(|entry| entry.0)
            .collect::<Vec<_>>(),
        (1001..1070).collect::<Vec<_>>()
    );
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(
        engine::get_body(tree.table, 1000),
        Ok(Some(replacement.clone()))
    );
    let mut model: BTreeMap<_, _> = left_records
        .iter()
        .chain(right_records.iter())
        .map(|(key, body)| (*key, body.clone()))
        .collect();
    model.insert(1000, replacement);
    tree.check_model(&model);
}

fn tree_height(tree: &Tree, id: i32) -> usize {
    if tree.raw(id)[0] != 0 {
        return 1;
    }
    1 + tree
        .children_of(id)
        .iter()
        .map(|entry| tree_height(tree, entry.1))
        .max()
        .unwrap()
}

fn entry_keys(tree: &Tree, id: i32) -> Vec<i64> {
    tree.entries(id).iter().map(|entry| entry.0).collect()
}

fn child_keys(tree: &Tree, id: i32) -> Vec<i64> {
    tree.children_of(id).iter().map(|entry| entry.0).collect()
}

fn build_leaf_chain(fixture: &Fixture, leaves: &[Vec<(i64, Vec<u8>)>]) -> Vec<i32> {
    let ids: Vec<i32> = leaves
        .iter()
        .map(|records| fixture.install(&variable_leaf(records, -1, -1)))
        .collect();
    for (index, records) in leaves.iter().enumerate() {
        let previous = if index == 0 { -1 } else { ids[index - 1] };
        let next = ids.get(index + 1).copied().unwrap_or(-1);
        fixture.replace(ids[index], &variable_leaf(records, previous, next));
    }
    ids
}

// Java `LongKeyRecordNode.deleteRecord`/`removeLeaf` only unlinks a leaf
// that becomes empty; it never balances or merges variable leaves. The
// interior parent repairs the separator and, when the root drops to one
// child, collapses to that leaf. Rust matches; this pins the behavior.
#[test]
fn variable_leaf_delete_only_removes_empty_leaves_and_repairs_separators() {
    let fixture = Fixture::new();
    let leaves = build_leaf_chain(
        &fixture,
        &[vec![(10, vec![1]), (11, vec![2])], vec![(20, vec![3])]],
    );
    let root = fixture.install(&interior_children(&[(10, leaves[0]), (20, leaves[1])]));
    let mut tree = Tree::from_fixture(fixture, root);
    let mut model = BTreeMap::from([(10, vec![1]), (11, vec![2]), (20, vec![3])]);
    tree.check_model(&model);

    // Removing a leaf minimum repairs the separator but keeps both records'
    // leaf in place: no leaf-level redistribution or merge happens.
    tree.delete(10, true);
    model.remove(&10);
    assert_eq!(child_keys(&tree, tree.root), [11, 20]);
    assert_eq!(entry_keys(&tree, leaves[0]), [11]);
    tree.check_model(&model);

    tree.delete(11, true);
    model.remove(&11);
    assert_eq!(tree.root, leaves[1]);
    assert_eq!(entry_keys(&tree, tree.root), [20]);
    assert_eq!(tree_height(&tree, tree.root), 1);
    tree.check_model(&model);
}

// Java `LongKeyInteriorNode.balanceChild`/`deleteChild`: exact-half-full
// boundary, redistribution with one moved child and parent separator
// repair, a no-op redistribution, a full merge, and the root collapse that
// drops the height. Rust matches; this pins the whole sequence.
#[test]
fn variable_interior_redistributes_merges_and_collapses_the_root() {
    let fixture = Fixture::new();
    let mut records: Vec<(i64, Vec<u8>)> = Vec::new();
    for key in 0..43i64 {
        records.push((key, vec![(key % 251) as u8]));
    }
    for key in 1000..1044i64 {
        records.push((key, vec![(key % 251) as u8]));
    }
    records.push((2000, vec![0xee]));
    let leaf_sets: Vec<Vec<(i64, Vec<u8>)>> =
        records.iter().map(|record| vec![record.clone()]).collect();
    let leaves = build_leaf_chain(&fixture, &leaf_sets);
    let mut i1_entries = Vec::new();
    for index in 0..43 {
        i1_entries.push((records[index].0, leaves[index]));
    }
    let i1 = fixture.install(&interior_children(&i1_entries));
    let mut i2_entries = Vec::new();
    for index in 43..87 {
        i2_entries.push((records[index].0, leaves[index]));
    }
    let i2 = fixture.install(&interior_children(&i2_entries));
    let root = fixture.install(&interior_children(&[
        (0, i1),
        (1000, i2),
        (2000, leaves[87]),
    ]));
    let mut tree = Tree::from_fixture(fixture, root);
    let mut model: BTreeMap<i64, Vec<u8>> = records.iter().cloned().collect();
    tree.check_model(&model);
    assert_eq!(tree_height(&tree, tree.root), 3);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 91);

    // I1 drops to exactly half full (42) beside a 44-entry sibling:
    // 86 > 84 moves one child left and advances I2's separator to 1001.
    tree.delete(0, true);
    model.remove(&0);
    assert_eq!(tree.root, root);
    let mut expected_i1: Vec<i64> = (1..=42).collect();
    expected_i1.push(1000);
    assert_eq!(child_keys(&tree, i1), expected_i1);
    assert_eq!(child_keys(&tree, i2), (1001..=1043).collect::<Vec<_>>());
    assert_eq!(child_keys(&tree, tree.root), [1, 1001, 2000]);
    tree.check_model(&model);

    // 42 + 43 = 85 > 84 computes newLeft = 42 and leaves both untouched.
    tree.delete(1, true);
    model.remove(&1);
    let mut expected_i1: Vec<i64> = (2..=42).collect();
    expected_i1.push(1000);
    assert_eq!(child_keys(&tree, i1), expected_i1);
    assert_eq!(child_keys(&tree, tree.root), [2, 1001, 2000]);
    tree.check_model(&model);

    // 41 + 43 = 84 merges I2 into I1 and removes the root separator; the
    // root now has two children but has not collapsed yet.
    tree.delete(2, true);
    model.remove(&2);
    let mut merged: Vec<i64> = (3..=42).collect();
    merged.push(1000);
    merged.extend(1001..=1043);
    assert_eq!(child_keys(&tree, i1), merged);
    assert_eq!(child_keys(&tree, tree.root), [3, 2000]);
    assert_eq!(tree_height(&tree, tree.root), 3);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 87);
    tree.check_model(&model);

    tree.delete(2000, true);
    model.remove(&2000);
    assert_eq!(tree.root, i1);
    assert_eq!(tree_height(&tree, tree.root), 2);
    assert_eq!(child_keys(&tree, tree.root), merged);
    tree.check_model(&model);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 85);
}

// Java `LongKeyRecordNode.putRecord` splits a full variable leaf and then
// recurses with `leaf.putRecord` on the leaf `split().getLeafNode(key)`
// returned. A payload-midpoint split of this leaf at index 1 leaves the
// 76-record right half with only 18 free bytes, so the 238-byte direct
// record cannot be inserted and Java splits that leaf again. Rust used to
// fail the whole put with an internal error after the first split.
#[test]
fn variable_leaf_split_retries_when_the_target_leaf_still_cannot_fit() {
    let mut tree = Tree::new();
    let indirect = patterned(239, 3);
    tree.put(0, &indirect, true);
    let empty = Vec::new();
    for key in 1..=29 {
        tree.put(key, &empty, true);
    }
    for key in 31..=77 {
        tree.put(key, &empty, true);
    }
    let mut model = BTreeMap::new();
    model.insert(0, indirect);
    for key in 1..=29 {
        model.insert(key, Vec::new());
    }
    for key in 31..=77 {
        model.insert(key, Vec::new());
    }
    tree.check_model(&model);
    let leaf_id = tree.root;
    let bytes = tree.raw(leaf_id);
    assert_eq!(bytes[0], 1);
    assert_eq!(i32::from_be_bytes(bytes[1..5].try_into().unwrap()), 77);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));

    let replacement = patterned(238, 8);
    let result = engine::put_body(tree.table, 30, &replacement);
    assert!(
        result.is_ok(),
        "put after variable leaf split failed: {result:?}"
    );
    let (root, inserted) = result.unwrap();
    assert!(inserted);
    tree.root = root;
    model.insert(30, replacement);
    tree.check_model(&model);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    // Four btree nodes (key-0 leaf, the two 38-record leaves and the
    // interior root) plus the one ChainedBuffer for the indirect record.
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 5);
    let top = tree.children_of(tree.root);
    assert_eq!(
        top.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 1, 40]
    );
    assert_eq!(entry_keys(&tree, top[0].1), [0]);
    let mut middle: Vec<i64> = (1..=29).collect();
    middle.push(30);
    middle.extend(31..=39);
    assert_eq!(entry_keys(&tree, top[1].1), middle);
    assert_eq!(entry_keys(&tree, top[2].1), (40..=77).collect::<Vec<_>>());
}

// Java `LongKeyRecordNode.putRecord` -> `split` -> `LongKeyInteriorNode.insert`
// -> `split`: a leaf split into a full 84-child parent must split that
// parent, and the promoted child must split the full root, raising a new
// root. Rust matches; this pins the multi-level cascade and separator fixups.
#[test]
fn variable_leaf_split_cascades_through_full_interiors_to_a_new_root() {
    let fixture = Fixture::new();
    let mut leaf_sets: Vec<Vec<(i64, Vec<u8>)>> = Vec::new();
    let mut target_records = Vec::new();
    for index in 0..71 {
        let key = index as i64 * 2;
        target_records.push((key, vec![key as u8]));
    }
    leaf_sets.push(target_records);
    let mut p_keys = Vec::new();
    for index in 0..83 {
        let key = 1000 + index as i64;
        p_keys.push(key);
        leaf_sets.push(vec![(key, vec![(index % 251) as u8])]);
    }
    let mut root_keys = Vec::new();
    for index in 0..83 {
        let key = 3000 + index as i64;
        root_keys.push(key);
        leaf_sets.push(vec![(key, vec![(index % 251) as u8])]);
    }
    let ids = build_leaf_chain(&fixture, &leaf_sets);
    let mut p_entries = vec![(0, ids[0])];
    for index in 0..83 {
        p_entries.push((p_keys[index], ids[1 + index]));
    }
    let p_id = fixture.install(&interior_children(&p_entries));
    let mut root_entries = vec![(0, p_id)];
    for index in 0..83 {
        root_entries.push((root_keys[index], ids[84 + index]));
    }
    let root = fixture.install(&interior_children(&root_entries));
    let mut tree = Tree::from_fixture(fixture, root);
    let mut model: BTreeMap<i64, Vec<u8>> = leaf_sets.iter().flatten().cloned().collect();
    tree.check_model(&model);
    assert_eq!(tree_height(&tree, tree.root), 3);

    let replacement = vec![0x5a];
    tree.put(71, &replacement, true);
    model.insert(71, replacement);
    tree.check_model(&model);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(tree_height(&tree, tree.root), 4);
    assert_eq!(tree.fixture.bm.lock().unwrap().allocated_count(), 173);
    let top = tree.children_of(tree.root);
    assert_eq!(
        top.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 3041]
    );
    let left_root = top[0].1;
    let mut expected_left: Vec<i64> = vec![0, 1041];
    expected_left.extend(3000..=3040);
    assert_eq!(child_keys(&tree, left_root), expected_left);
    let left_children = tree.children_of(left_root);
    let mut expected_p: Vec<i64> = vec![0, 70];
    expected_p.extend(1000..=1040);
    assert_eq!(child_keys(&tree, left_children[0].1), expected_p);
    assert_eq!(
        child_keys(&tree, left_children[1].1),
        (1041..=1082).collect::<Vec<_>>()
    );
    let target_children = tree.children_of(left_children[0].1);
    assert_eq!(
        entry_keys(&tree, target_children[0].1),
        (0..35).map(|index| index * 2).collect::<Vec<i64>>()
    );
    let mut expected_right = vec![70, 71];
    expected_right.extend((36..=70).map(|index| index * 2));
    assert_eq!(entry_keys(&tree, target_children[1].1), expected_right);
    assert_eq!(
        child_keys(&tree, top[1].1),
        (3041..=3082).collect::<Vec<_>>()
    );
}

// Adjacent to the oversized-update fix: the updated record is the global
// minimum, so deletion advances the separator through both ancestors, the
// fresh descent still lands in the leftmost leaf, the re-add splits that
// leaf, and the promoted separator repairs the left spine up to the root.
#[test]
fn variable_oversized_leftmost_update_redescends_splits_and_repairs_ancestors() {
    let fixture = Fixture::new();
    let mut leaf_sets: Vec<Vec<(i64, Vec<u8>)>> = Vec::new();
    leaf_sets.push((0..71).map(|key| (key, vec![key as u8])).collect());
    for key in 1000..1042 {
        leaf_sets.push(vec![(key, vec![(key % 251) as u8])]);
    }
    leaf_sets.push(vec![(2000, vec![0xee])]);
    let ids = build_leaf_chain(&fixture, &leaf_sets);
    let mut p_entries = vec![(0, ids[0])];
    for index in 0..42 {
        p_entries.push((1000 + index as i64, ids[1 + index]));
    }
    let p_id = fixture.install(&interior_children(&p_entries));
    let root = fixture.install(&interior_children(&[(0, p_id), (2000, ids[43])]));
    let mut tree = Tree::from_fixture(fixture, root);
    let mut model: BTreeMap<i64, Vec<u8>> = leaf_sets.iter().flatten().cloned().collect();
    tree.check_model(&model);
    assert_eq!(tree_height(&tree, tree.root), 3);

    let replacement = patterned(238, 11);
    let result = engine::put_body(tree.table, 0, &replacement);
    assert!(
        result.is_ok(),
        "oversized leftmost update failed: {result:?}"
    );
    let (new_root, inserted) = result.unwrap();
    assert!(!inserted);
    tree.root = new_root;
    model.insert(0, replacement.clone());
    tree.check_model(&model);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(tree_height(&tree, tree.root), 3);
    let top = tree.children_of(tree.root);
    assert_eq!(
        top.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 2000]
    );
    assert_eq!(top[0].1, p_id);
    let mut p_keys = vec![0, 35];
    p_keys.extend(1000..=1041);
    assert_eq!(child_keys(&tree, p_id), p_keys);
    let children = tree.children_of(p_id);
    assert_eq!(
        entry_keys(&tree, children[0].1),
        (0..=34).collect::<Vec<_>>()
    );
    assert_eq!(
        entry_keys(&tree, children[1].1),
        (35..=70).collect::<Vec<_>>()
    );
    assert_eq!(engine::get_body(tree.table, 0), Ok(Some(replacement)));
}
