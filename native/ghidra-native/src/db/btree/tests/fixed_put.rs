use super::*;

struct Tree {
    fixture: Fixture,
    table: u64,
    root: i32,
}

impl Tree {
    fn new(root: i32) -> Self {
        let fixture = Fixture::new();
        let table = fixture.open(root);
        Self {
            fixture,
            table,
            root,
        }
    }

    fn put(&mut self, key: i64, inserted: bool) {
        let (root, actual_inserted) =
            engine::put_body(self.table, key, &body_for(key)).expect("put body");
        assert_eq!(actual_inserted, inserted);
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
        assert!(self.fixture.bm.lock().unwrap().checkpoint().unwrap());
    }
}

#[test]
fn empty_table_insert_and_update_return_root_and_inserted_flag() {
    let mut tree = Tree::new(-1);
    tree.put(7, true);
    assert!(tree.root >= 0);
    let (keys, previous, next) = tree.leaf(tree.root);
    assert_eq!(keys, [7]);
    assert_eq!((previous, next), (-1, -1));
    assert_eq!(engine::get_body(tree.table, 7), Ok(Some(body_for(7))));
    tree.put(7, false);
    assert_eq!(engine::get_body(tree.table, 7), Ok(Some(body_for(7))));
    tree.check_no_pins();
}

#[test]
fn inserts_into_existing_empty_leaf_and_updates_existing_record() {
    let mut tree = Tree::new(-1);
    tree.put(-5, true);
    tree.put(-5, false);
    tree.put(0, true);
    assert_eq!(tree.leaf(tree.root).0, [-5, 0]);
    assert_eq!(engine::get_body(tree.table, -5), Ok(Some(body_for(-5))));
    tree.check_no_pins();
}

#[test]
fn full_rightmost_leaf_appends_one_record_leaf() {
    let keys: Vec<i64> = (0..100).collect();
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&keys, -1, -1));
    let mut tree = Tree {
        fixture,
        table: 0,
        root,
    };
    tree.table = tree.fixture.open(root);
    tree.put(100, true);
    let children = tree.children();
    assert_eq!(children, [(0, root), (100, children[1].1)]);
    assert_eq!(tree.leaf(children[0].1), (keys, -1, children[1].1));
    assert_eq!(tree.leaf(children[1].1), (vec![100], children[0].1, -1));
    tree.check_no_pins();
}

#[test]
fn full_root_split_updates_new_separator_for_lower_left_minimum() {
    let keys: Vec<i64> = (0..100).collect();
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_keys(&keys, -1, -1));
    let mut tree = Tree {
        fixture,
        table: 0,
        root,
    };
    tree.table = tree.fixture.open(root);
    tree.put(-1, true);
    let children = tree.children();
    assert_eq!((children[0].0, children[1].0), (-1, 50));
    assert_eq!(tree.leaf(children[0].1).0, (-1..50).collect::<Vec<_>>());
    assert_eq!(tree.leaf(children[1].1).0, (50..100).collect::<Vec<_>>());
    assert_eq!(engine::get_body(tree.table, -1), Ok(Some(body_for(-1))));
    assert_eq!(engine::get_body(tree.table, 0), Ok(Some(body_for(0))));
    tree.check_no_pins();
}

#[test]
fn full_nonrightmost_leaf_splits_at_half_and_preserves_links_and_separator() {
    let keys: Vec<i64> = (0..100).map(|key| key * 2).collect();
    let fixture = Fixture::new();
    let mut left_bytes = fixed_leaf_keys(&keys, -1, -1);
    let left = fixture.install(&left_bytes);
    let right = fixture.install(&fixed_leaf_keys(&[1000], left, -1));
    put_i32(&mut left_bytes, 9, right);
    fixture.replace(left, &left_bytes);
    let root = fixture.install(&interior_children(&[(0, left), (1000, right)]));
    let mut tree = Tree {
        fixture,
        table: 0,
        root,
    };
    tree.table = tree.fixture.open(root);
    tree.put(1, true);
    let children = tree.children();
    assert_eq!(children.len(), 3);
    assert_eq!(
        (children[0].0, children[1].0, children[2].0),
        (0, 100, 1000)
    );
    let middle = children[1].1;
    let mut expected_left: Vec<i64> = (0..50).map(|key| key * 2).collect();
    expected_left.insert(1, 1);
    assert_eq!(tree.leaf(left).0, expected_left);
    assert_eq!(tree.leaf(left).1, -1);
    assert_eq!(tree.leaf(left).2, middle);
    assert_eq!(
        tree.leaf(middle).0,
        (50..100).map(|key| key * 2).collect::<Vec<_>>()
    );
    assert_eq!(tree.leaf(middle).1, left);
    assert_eq!(tree.leaf(middle).2, right);
    assert_eq!(tree.leaf(right), (vec![1000], middle, -1));
    for key in 0..100 {
        assert_eq!(
            engine::get_body(tree.table, key * 2 + 1),
            Ok((key == 0).then(|| body_for(1)))
        );
    }
    tree.check_no_pins();
}

#[test]
fn full_interior_splits_and_creates_two_child_root() {
    let fixture = Fixture::new();
    let mut leaves = Vec::new();
    let mut children = Vec::new();
    for index in 0..84 {
        let previous = leaves.last().copied().unwrap_or(-1);
        let keys: Vec<i64> = if index == 83 {
            (8300..8400).collect()
        } else {
            vec![index * 100]
        };
        let id = fixture.install(&fixed_leaf_keys(&keys, previous, -1));
        leaves.push(id);
        children.push((index * 100, id));
    }
    // Fill the final leaf so appending 8400 creates a child and forces the
    // already-full root interior node to split.
    let root = fixture.install(&interior_children(&children));
    let mut tree = Tree {
        fixture,
        table: 0,
        root,
    };
    tree.table = tree.fixture.open(root);
    tree.put(8400, true);
    let roots = tree.children();
    assert_eq!(roots.len(), 2);
    assert_eq!((roots[0].0, roots[1].0), (0, 4200));
    assert_eq!(roots[0].1, root);
    let left = tree.children_of(roots[0].1);
    let right = tree.children_of(roots[1].1);
    assert_eq!(left.len(), 42);
    assert_eq!(right.len(), 43);
    assert_eq!(left[0].0, 0);
    assert_eq!(left[41].0, 4100);
    assert_eq!(right[0].0, 4200);
    assert_eq!(right[41].0, 8300);
    assert_eq!(right[42].0, 8400);
    assert_ne!(right[42].1, root);
    assert_ne!(right[42].1, right[41].1);
    assert_eq!(tree.leaf(right[41].1).0, (8300..8400).collect::<Vec<_>>());
    assert_eq!(tree.leaf(right[42].1).0, [8400]);
    assert_eq!(engine::get_body(tree.table, 8400), Ok(Some(body_for(8400))));
    assert_eq!(engine::get_body(tree.table, 8399), Ok(Some(body_for(8399))));
    assert_eq!(engine::get_body(tree.table, 8401), Ok(None));
    tree.check_no_pins();
}

#[test]
fn failed_leaf_append_and_split_discard_staged_bytes_and_release_pins() {
    // old_next passes root-open validation but fails once a split has
    // staged dirty bytes, exercising operation-error cleanup after staging.
    for key in [-1, 100] {
        let keys: Vec<i64> = (0..100).collect();
        let fixture = Fixture::new();
        let mut root_bytes = fixed_leaf_keys(&keys, -1, -1);
        let malformed = fixture.install(&[9; 64]);
        put_i32(&mut root_bytes, 9, malformed);
        let root = fixture.install(&root_bytes);
        let mut tree = Tree {
            fixture,
            table: 0,
            root,
        };
        tree.table = tree.fixture.open(root);
        let mod_count = tree.fixture.bm.lock().unwrap().mod_count();
        let index_count = tree.fixture.bm.lock().unwrap().index_count();
        assert_eq!(
            engine::put_body(tree.table, key, &body_for(key)),
            Err(GN_E_INTERNAL)
        );
        assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
        // Only BufferMgr's empty allocation/free record is committed; no
        // staged mutation of the original leaf is flushed.
        assert_eq!(tree.fixture.bm.lock().unwrap().mod_count(), mod_count + 1);
        assert!(tree.fixture.bm.lock().unwrap().checkpoint().is_ok());
        assert_eq!(tree.leaf(root), (keys, -1, malformed));
        assert_eq!(engine::get_body(tree.table, key), Ok(None));
        assert_eq!(engine::get_body(tree.table, 0), Ok(Some(body_for(0))));
        assert_eq!(
            tree.fixture.bm.lock().unwrap().index_count(),
            index_count + 1
        );
        // Abort frees the newly created node as empty through BufferMgr;
        // no unreferenced populated node remains.
        let mut bm = tree.fixture.bm.lock().unwrap();
        assert!(bm.get_buffer(index_count).is_err());
        drop(bm);
        assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
        assert!(tree.fixture.bm.lock().unwrap().checkpoint().is_ok());
    }
}

#[test]
fn java_golden_ascending_sequence_matches_leaf_counts_and_separators() {
    let mut tree = Tree::new(-1);
    for key in 0..200 {
        tree.put(key, true);
    }
    let children = tree.children();
    assert_eq!(
        children.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        [0, 100]
    );
    let first: Vec<i64> = (0..100).collect();
    let second: Vec<i64> = (100..200).collect();
    assert_eq!(tree.leaf(children[0].1), (first.clone(), -1, children[1].1));
    assert_eq!(tree.leaf(children[1].1), (second, children[0].1, -1));
    for key in 0..200 {
        assert_eq!(engine::get_body(tree.table, key), Ok(Some(body_for(key))));
    }
    assert_eq!(engine::get_body(tree.table, 200), Ok(None));
    tree.check_no_pins();
}

#[test]
fn rejects_wrong_record_length_without_changing_root_or_leaking_pins() {
    let mut tree = Tree::new(-1);
    let (root, inserted) = engine::put_body(tree.table, 1, &body_for(1)).expect("initial put");
    assert!(inserted);
    tree.root = root;
    assert_eq!(engine::put_body(tree.table, 2, &[0; 3]), Err(GN_E_INTERNAL));
    assert_eq!(tree.root, root);
    assert_eq!(engine::get_body(tree.table, 2), Ok(None));
    assert_eq!(tree.fixture.bm.lock().unwrap().lock_count(), 0);
    tree.check_no_pins();
}
