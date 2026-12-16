use super::*;

const BUFFER_SIZE: usize = 1019;
const NODE_HEADER: usize = 5;
const INTERIOR_ENTRY_SIZE: usize = 12;
// (1019 - 5) / 12 == 84: an 84-entry interior node has no insert space.
const INTERIOR_CAPACITY: usize = (BUFFER_SIZE - NODE_HEADER) / INTERIOR_ENTRY_SIZE;
const VAR_HEADER: usize = 13;
const VAR_ENTRY_SIZE: usize = 13;

// Hand-encoded Java VarRecNode layout: forward entries, backward payloads.
fn variable_leaf(records: &[(i64, Vec<u8>)], previous: i32, next: i32) -> Vec<u8> {
    let mut bytes = vec![0u8; BUFFER_SIZE];
    bytes[TYPE_OFFSET] = 1;
    put_i32(&mut bytes, COUNT_OFFSET, records.len() as i32);
    put_i32(&mut bytes, 5, previous);
    put_i32(&mut bytes, 9, next);
    let mut offset = BUFFER_SIZE;
    for (index, (key, body)) in records.iter().enumerate() {
        offset -= body.len();
        let entry = VAR_HEADER + index * VAR_ENTRY_SIZE;
        put_i64(&mut bytes, entry, *key);
        put_i32(&mut bytes, entry + KEY_SIZE, offset as i32);
        bytes[offset..offset + body.len()].copy_from_slice(body);
    }
    bytes
}

// Five direct records totalling 941 bytes leave exactly zero free space in
// the 1019-byte variable leaf buffer (1019 - 13 - 5 * 13 - 941 == 0).
fn variable_records() -> Vec<(i64, Vec<u8>)> {
    [238usize, 238, 238, 200, 27]
        .into_iter()
        .enumerate()
        .map(|(index, length)| (index as i64, vec![0x6b; length]))
        .collect()
}

// The default 64 KB cache holds roughly 64 nodes; a full interior root
// plus its 84 leaves needs more, so give this fixture a larger cache.
fn large_fixture() -> Fixture {
    let mut handle = 0u64;
    assert_eq!(
        ffi_bmgr::gn_bmgr_open(std::ptr::null(), 1024, 4 * 1024 * 1024, 10, &mut handle),
        crate::GN_OK
    );
    assert_ne!(handle, 0);
    Fixture {
        bm: ffi_bmgr::lookup_cell(handle).expect("registered bmgr"),
        handle,
    }
}

struct Tree {
    fixture: Fixture,
    table: u64,
    root: i32,
}

impl Tree {
    // 84 leaves: the leftmost holds 100 (fixed capacity) records starting at
    // 0, the rest one record each, so the interior root is exactly full.
    fn fixed() -> Self {
        let fixture = large_fixture();
        let mut leaves =
            vec![fixture.install(&fixed_leaf_keys(&(0..100).collect::<Vec<_>>(), -1, -1))];
        for offset in 0..INTERIOR_CAPACITY - 1 {
            leaves.push(fixture.install(&fixed_leaf_keys(&[100 + offset as i64], -1, -1)));
        }
        for index in 0..leaves.len() {
            let previous = if index == 0 { -1 } else { leaves[index - 1] };
            let next = leaves.get(index + 1).copied().unwrap_or(-1);
            let keys = if index == 0 {
                (0..100).collect::<Vec<_>>()
            } else {
                vec![99 + index as i64]
            };
            fixture.replace(leaves[index], &fixed_leaf_keys(&keys, previous, next));
        }
        let children = leaves
            .iter()
            .enumerate()
            .map(|(index, id)| (if index == 0 { 0 } else { 99 + index as i64 }, *id))
            .collect::<Vec<_>>();
        assert_eq!(children.len(), INTERIOR_CAPACITY, "root must be full");
        let root = fixture.install(&interior_children(&children));
        let table = fixture.open(root);
        Self {
            fixture,
            table,
            root,
        }
    }

    // 84 leaves: the leftmost is full (zero free bytes) with records 0..5,
    // the rest one record each, so the interior root is exactly full.
    fn variable() -> Self {
        let fixture = large_fixture();
        let mut leaves = vec![fixture.install(&variable_leaf(&variable_records(), -1, -1))];
        for offset in 0..INTERIOR_CAPACITY - 1 {
            leaves.push(fixture.install(&variable_leaf(
                &[(5 + offset as i64, vec![0x6d])],
                -1,
                -1,
            )));
        }
        for index in 0..leaves.len() {
            let previous = if index == 0 { -1 } else { leaves[index - 1] };
            let next = leaves.get(index + 1).copied().unwrap_or(-1);
            let records = if index == 0 {
                variable_records()
            } else {
                vec![(4 + index as i64, vec![0x6d])]
            };
            fixture.replace(leaves[index], &variable_leaf(&records, previous, next));
        }
        let children = leaves
            .iter()
            .enumerate()
            .map(|(index, id)| (if index == 0 { 0 } else { 4 + index as i64 }, *id))
            .collect::<Vec<_>>();
        assert_eq!(children.len(), INTERIOR_CAPACITY, "root must be full");
        let root = fixture.install(&interior_children(&children));
        let table = fixture.open_variable(root);
        Self {
            fixture,
            table,
            root,
        }
    }

    fn put(&mut self, key: i64, body: &[u8]) {
        let (root, inserted) = engine::put_body(self.table, key, body).expect("put body");
        assert!(inserted, "key {key} must report inserted");
        self.root = root;
    }

    fn delete(&mut self, key: i64) {
        let (root, deleted) = engine::delete_key(self.table, key).expect("delete key");
        assert!(deleted, "key {key} must report deleted");
        self.root = root;
    }

    fn raw(&self, id: i32) -> Vec<u8> {
        let mut bm = self.fixture.bm.lock().unwrap();
        let bytes = bm.get_buffer(id).expect("get raw node");
        let result = bytes.clone();
        bm.release_buffer(id, &bytes, false, false).unwrap();
        result
    }

    // Raw interior entries straight from the node buffer, not the codec.
    fn root_entries(&self) -> Vec<(i64, i32)> {
        let bytes = self.raw(self.root);
        assert_eq!(bytes[TYPE_OFFSET], 0, "root must be interior");
        let count =
            i32::from_be_bytes(bytes[COUNT_OFFSET..COUNT_OFFSET + 4].try_into().unwrap())
                as usize;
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

    fn root_separator(&self, index: usize) -> i64 {
        self.root_entries()[index].0
    }

    fn check_no_pins(&self) {
        let mut bm = self.fixture.bm.lock().unwrap();
        assert_eq!(bm.lock_count(), 0);
        assert!(bm.checkpoint().is_ok());
    }
}

#[test]
fn fixed_root_split_with_new_global_minimum_keeps_separators_consistent() {
    let mut tree = Tree::fixed();
    let descent_root = tree.root;
    tree.put(-1, &body_for(-1));
    assert_ne!(tree.root, descent_root, "fixture must split the root");
    assert_eq!(
        tree.root_entries().len(),
        2,
        "a root split leaves a two-child root"
    );
    assert_eq!(
        tree.root_separator(0),
        -1,
        "new root separator 0 must equal the inserted minimum"
    );
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(engine::get_body(tree.table, -1), Ok(Some(body_for(-1))));
    assert_eq!(engine::get_body(tree.table, 0), Ok(Some(body_for(0))));
    assert_eq!(engine::get_body(tree.table, 182), Ok(Some(body_for(182))));
    tree.check_no_pins();

    tree.delete(-1);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(tree.root_separator(0), 0);
    tree.check_no_pins();
}

#[test]
fn variable_root_split_with_new_global_minimum_keeps_separators_consistent() {
    let mut tree = Tree::variable();
    let descent_root = tree.root;
    tree.put(-1, b"n");
    assert_ne!(tree.root, descent_root, "fixture must split the root");
    assert_eq!(
        tree.root_entries().len(),
        2,
        "a root split leaves a two-child root"
    );
    assert_eq!(
        tree.root_separator(0),
        -1,
        "new root separator 0 must equal the inserted minimum"
    );
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(engine::get_body(tree.table, -1), Ok(Some(b"n".to_vec())));
    assert_eq!(engine::get_body(tree.table, 0), Ok(Some(vec![0x6b; 238])));
    assert_eq!(engine::get_body(tree.table, 87), Ok(Some(vec![0x6d])));
    tree.check_no_pins();

    tree.delete(-1);
    assert_eq!(engine::is_consistent(tree.table), Ok(true));
    assert_eq!(tree.root_separator(0), 0);
    tree.check_no_pins();
}
