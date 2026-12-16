use super::*;

#[test]
fn interior_golden_layout_and_find_child() {
    let bytes = interior_golden();
    assert_eq!(bytes[0], 0);
    assert_eq!(i32::from_be_bytes(bytes[1..5].try_into().unwrap()), 3);
    assert_eq!(INTERIOR_HEADER, 5);
    assert_eq!(INTERIOR_ENTRY, 12);
    assert_eq!(&bytes[5..13], &i64::MIN.to_be_bytes());
    assert_eq!(&bytes[13..17], &7i32.to_be_bytes());
    let node = Node::from_bytes(0, bytes).unwrap();
    let node = node.as_interior().unwrap();
    assert_eq!(node.key_count(), 3);
    assert_eq!(node.key(0), i64::MIN);
    assert_eq!(node.key(2), i64::MAX);
    assert_eq!(node.child(1), 8);
    assert_eq!(
        (0..3).map(|index| node.child(index)).collect::<Vec<_>>(),
        [7, 8, 9]
    );
    for (key, child) in [(i64::MIN, 7), (-5, 7), (-4, 8), (0, 8), (i64::MAX, 9)] {
        assert_eq!(node.child(node.find_child(key)), child);
    }
}

// Interior order/child-id validation is no longer part of the read-path
// parse; `is_consistent` (stats::check_tree) remains its validator.
#[test]
fn interior_parse_accepts_out_of_order_separators() {
    let mut bytes = interior_golden();
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, i64::MIN);
    assert!(Node::from_bytes(0, bytes).is_ok());
}

#[test]
fn interior_parse_accepts_negative_child_id() {
    let mut bytes = interior_golden();
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, -2);
    assert!(Node::from_bytes(0, bytes).is_ok());
}

// The fixed-leaf order rescan moved out of `as_fixed_leaf`; a corrupt order
// is now reported only by `is_consistent`.
#[test]
fn fixed_leaf_order_is_not_rescanned_when_opening() {
    let mut bytes = fixed_leaf_golden(2);
    put_i64(&mut bytes, LEAF_HEADER + 10, -9);
    let node = Node::from_bytes(0, bytes).unwrap();
    let leaf = node.as_fixed_leaf(2).expect("order is not checked");
    assert_eq!(leaf.key_count(), 2);
    assert_eq!((leaf.key(0), leaf.key(1)), (-8, -9));
}

#[test]
fn fixed_leaf_golden_layout_and_insert_space() {
    let bytes = fixed_leaf_golden(2);
    assert_eq!(bytes[0], 2);
    assert_eq!(i32::from_be_bytes(bytes[1..5].try_into().unwrap()), 2);
    assert_eq!(&bytes[5..9], &6i32.to_be_bytes());
    assert_eq!(&bytes[9..13], &10i32.to_be_bytes());
    assert_eq!(LEAF_HEADER, 13);
    assert_eq!(KEY_SIZE + 2, 10);
    assert_eq!(&bytes[13..21], &(-8i64).to_be_bytes());
    assert_eq!(&bytes[21..23], b"ab");
    assert_eq!(&bytes[23..31], &99i64.to_be_bytes());
    let node = Node::from_bytes(4, bytes).unwrap();
    assert_eq!(Node::read(node.buffer().to_vec()).unwrap().key_count(), 2);
    let leaf = node.as_fixed_leaf(2).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert_eq!(leaf.key(1), 99);
    assert_eq!(leaf.body(1), b"cd");
    assert_eq!(leaf.previous_leaf(), 6);
    assert_eq!(leaf.next_leaf(), 10);
    assert!(leaf.references().is_empty());
    assert_eq!(leaf.insert_space(0), Some(1));
    assert_eq!(leaf.insert_space(2), Some(3));
    assert!(leaf.insert_space(3).is_none());
    assert_eq!(leaf.key_index(99), 1);
    assert_eq!(leaf.key_index(-7), -2);
    assert_eq!(leaf.key_index(i64::MAX), -3);
}

#[test]
fn fixed_leaf_supports_zero_length_records_and_validates_offsets() {
    let node = Node::from_bytes(0, fixed_leaf_golden(0)).unwrap();
    let leaf = node.as_fixed_leaf(0).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert!(leaf.body(0).is_empty());
    assert!(leaf.insert_space(2).is_some());
    assert!(node.as_fixed_leaf(usize::MAX).is_none());
}

#[test]
fn rejects_bad_type_count_and_computed_offsets() {
    let mut bytes = interior_golden();
    bytes[0] = 9;
    assert!(Node::from_bytes(0, bytes.clone()).is_err());
    bytes[0] = 0;
    put_i32(&mut bytes, COUNT_OFFSET, 6);
    assert!(Node::from_bytes(0, bytes.clone()).is_err());
    put_i32(&mut bytes, COUNT_OFFSET, -1);
    assert!(Node::from_bytes(0, bytes).is_err());

    let mut bytes = fixed_leaf_golden(2);
    bytes[0] = 1;
    assert!(Node::from_bytes(0, bytes.clone()).is_err());
    bytes[0] = 2;
    put_i32(&mut bytes, COUNT_OFFSET, 6);
    assert!(Node::from_bytes(0, bytes.clone()).is_ok());
    assert!(Node::from_bytes(0, bytes)
        .unwrap()
        .as_fixed_leaf(2)
        .is_none());
    assert!(Node::from_bytes(0, vec![0; 4]).is_err());
    let node = Node::from_bytes(0, vec![2; 12]);
    assert!(node
        .as_ref()
        .err()
        .is_some_and(|&code| code == GN_E_INTERNAL));

    // Interior order and child-id checks are covered by the acceptance tests
    // above; only the size/type boundaries remain parse-time errors.
    let mut bytes = fixed_leaf_golden(2);
    put_i64(&mut bytes, LEAF_HEADER + 10, -9);
    let node = Node::from_bytes(0, bytes);
    assert!(node.is_ok());
    assert!(node.unwrap().as_fixed_leaf(2).is_some());
}

#[test]
fn node_cache_deduplicates_dirty_release_and_checkpoint_has_zero_locks() {
    let fixture = Fixture::new();
    let root = install_tree(&fixture);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let before = fixture.bm.lock().unwrap().mod_count();
    let mut node = cache.get(root).unwrap_or_else(|code| {
        let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
        panic!("cache get failed: {code}: {}", message.to_string_lossy())
    });
    node.buffer_mut()[100] = 0x33;
    node.write(&mut cache, true).unwrap();
    // A repeated get observes the same node and does not re-pin Bm.
    assert_eq!(cache.get(root).unwrap().buffer()[100], 0x33);
    node.buffer_mut()[101] = 0x44;
    node.write(&mut cache, true).unwrap();
    drop(node);
    assert_eq!(fixture.bm.lock().unwrap().mod_count(), before);
    cache.release_all().unwrap_or_else(|code| {
        let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
        panic!(
            "cache release failed: {code}: {}",
            message.to_string_lossy()
        )
    });
    cache.release_all().unwrap();
    let mut bm = fixture.bm.lock().unwrap();
    assert_eq!(bm.lock_count(), 0);
    assert_eq!(bm.mod_count(), before + 1);
    assert!(bm.checkpoint().unwrap());
}

#[test]
fn node_cache_retains_fetched_pin_until_release_all_without_reget() {
    let fixture = Fixture::new();
    let id = fixture.install(&fixed_leaf_golden(2));
    fixture.bm.lock().unwrap().reset_cache_stats();
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let mut node = cache.get(id).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 1);
    node.buffer_mut()[100] = 0x33;
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.release_all().unwrap();

    let bm = fixture.bm.lock().unwrap();
    assert_eq!(bm.lock_count(), 0);
    let stats = bm.cache_stats();
    assert_eq!(stats.hits + stats.misses, 1, "fetched node was re-get");
}

#[test]
fn node_cache_retains_fetched_pin_until_abort_without_reget() {
    let fixture = Fixture::new();
    let id = fixture.install(&fixed_leaf_golden(2));
    fixture.bm.lock().unwrap().reset_cache_stats();
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let mut node = cache.get(id).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 1);
    node.buffer_mut()[100] = 0x33;
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.abort().unwrap();

    let bm = fixture.bm.lock().unwrap();
    assert_eq!(bm.lock_count(), 0);
    let stats = bm.cache_stats();
    assert_eq!(stats.hits + stats.misses, 1, "aborted node was re-get");
}

#[test]
fn aborted_journaled_mutations_restore_page_bytes_exactly() {
    let fixture = Fixture::new();
    let original = fixed_leaf_golden(2);
    let id = fixture.install(&original);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    {
        let node = cache.get(id).unwrap();
        let mut leaf = node.as_fixed_leaf(2).unwrap();
        leaf.update(0, &[0xaa, 0xbb]);
        leaf.insert(1, 1234, &[0xcc, 0xdd]);
        leaf.remove(0);
        leaf.set_links(7, 8);
        node.write(&mut cache, true).unwrap();
    }
    cache.abort().unwrap();

    let mut probe = OpJournal::new(Arc::clone(&fixture.bm));
    let node = probe.get(id).unwrap();
    assert_eq!(&node.buffer()[..original.len()], &original[..]);
    assert!(
        !node.has_original_snapshot(),
        "journaled writes must not fall back to a whole-page snapshot"
    );
    drop(node);
    probe.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn node_cache_releases_invalid_nodes_and_created_nodes() {
    let fixture = Fixture::new();
    let id = fixture.install(&[9; 64]);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    assert!(cache.get(id).is_err());
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);

    let node = cache.create(2, -1, -1).unwrap();
    assert_eq!(node.buffer_id(), id + 1, "installed id={id}");
    assert_eq!(node.buffer()[0], 2);
    assert_eq!(node.as_fixed_leaf(2).unwrap().key_count(), 0);
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn existing_node_snapshot_is_lazy_and_first_mutation_is_retained_for_abort() {
    let fixture = Fixture::new();
    let original = fixed_leaf_golden(2);
    let id = fixture.install(&original);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let node = cache.get(id).unwrap();
    assert!(!node.has_original_snapshot(), "get eagerly cloned the node");
    node.bytes_mut()[100] = 0x11;
    assert!(node.has_original_snapshot());
    let snapshot = node.original_snapshot();
    assert_eq!(&snapshot[..original.len()], &original[..]);
    assert_eq!(snapshot.len(), 1019);
    let snapshot_ptr = snapshot.as_ptr();
    drop(snapshot);
    node.bytes_mut()[101] = 0x22;
    assert_eq!(node.original_snapshot().as_ptr(), snapshot_ptr);
    assert_eq!(&node.original_snapshot()[..original.len()], &original[..]);
    drop(node);
    cache.abort().unwrap();

    let mut probe = OpJournal::new(Arc::clone(&fixture.bm));
    assert_eq!(
        &probe.get(id).unwrap().buffer()[..original.len()],
        &original[..]
    );
    assert!(!probe.get(id).unwrap().has_original_snapshot());
    probe.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn clean_existing_node_release_without_snapshot_succeeds() {
    let fixture = Fixture::new();
    let original = fixed_leaf_golden(2);
    let id = fixture.install(&original);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let node = cache.get(id).unwrap();
    assert!(!node.has_original_snapshot());
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    let mut probe = OpJournal::new(Arc::clone(&fixture.bm));
    assert_eq!(
        &probe.get(id).unwrap().buffer()[..original.len()],
        &original[..]
    );
    probe.release_all().unwrap();
}

#[test]
fn repeated_interior_get_shares_bytes() {
    let fixture = Fixture::new();
    let id = fixture.install(&interior_golden());
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let first = cache.get(id).unwrap();
    let second = cache.get(id).unwrap();
    assert!(first.shares_cell(&second));
    let interior = second.as_interior().unwrap();
    assert_eq!(
        (0..3)
            .map(|index| interior.child(index))
            .collect::<Vec<_>>(),
        [7, 8, 9]
    );
    cache.release_all().unwrap();
}

#[test]
fn cursor_borrows_fixed_and_inline_variable_bodies_and_owns_indirect() {
    let fixture = Fixture::new();
    let fixed_id = fixture.install(&fixed_leaf_golden(2));
    let mut variable = vec![0x5a; 64];
    variable[0] = 1;
    put_i32(&mut variable, 1, 2);
    put_i64(&mut variable, 13, -8);
    put_i64(&mut variable, 26, 99);
    put_i32(&mut variable, 21, 42);
    put_i32(&mut variable, 34, 39);
    variable[38] = 0;
    variable[25] = 0;
    variable[42..45].copy_from_slice(b"abc");
    variable[39..41].copy_from_slice(b"de");
    let variable_id = fixture.install(&variable);
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let fixed_node = cache.get(fixed_id).unwrap();
    let fixed = fixed_node.as_fixed_leaf(2).unwrap();
    let body = fixed.body_slice(0);
    assert_eq!(&*body, b"ab");
    assert_eq!(body.as_ptr(), fixed.node.buffer().as_ptr().wrapping_add(21));
    drop(body);
    drop(fixed);
    drop(fixed_node);
    let node = cache.get(variable_id).unwrap_or_else(|code| {
        let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
        panic!("variable get failed: {code}: {}", message.to_string_lossy())
    });
    let var = node.as_var_leaf(&cache).unwrap();
    assert!(matches!(
        var.cursor_body(0).unwrap(),
        RecordBody::Borrowed(_)
    ));
    assert!(matches!(
        var.cursor_body(1).unwrap(),
        RecordBody::Borrowed(_)
    ));
    let body = var.cursor_body(0).unwrap();
    match &body {
        RecordBody::Borrowed(bytes) => {
            assert_eq!(bytes.as_ptr(), var.node.buffer().as_ptr().wrapping_add(42));
        }
        RecordBody::Owned(_) => panic!("inline body was copied"),
    }
    assert_eq!(&body.as_ref()[..3], b"abc");
    assert_eq!(body.as_ref().len(), 977);
    drop(body);
    let second = var.cursor_body(1).unwrap();
    assert_eq!(&second.as_ref()[..2], b"de");
    assert_eq!(second.as_ref().len(), 3);
    drop(second);
    drop(var);
    drop(node);

    let mut bm = fixture.bm.lock().unwrap();
    let mut chain = crate::db::chained::ChainedBuffer::new(5, &mut bm).unwrap();
    chain.put(&mut bm, 0, b"large").unwrap();
    let chain_id = chain.get_id();
    drop(chain);
    let mut indirect = vec![0x5a; 1019];
    indirect[0] = 1;
    put_i32(&mut indirect, 1, 1);
    put_i64(&mut indirect, 13, -8);
    put_i32(&mut indirect, 21, 1015);
    indirect[38] = 1;
    indirect[1015..1019].copy_from_slice(&chain_id.to_be_bytes());
    drop(bm);
    let indirect_id = fixture.install(&indirect);
    let node = cache.get(indirect_id).unwrap();
    let var = node.as_var_leaf(&cache).unwrap();
    assert!(matches!(var.cursor_body(0).unwrap(), RecordBody::Owned(_)));
    assert_eq!(var.cursor_body(0).unwrap().as_ref(), b"large");
    cache.release_all().unwrap();
}

#[test]
fn mixed_leaf_scan_page_bytes_match_borrowed_body_layout() {
    let fixture = Fixture::new();
    let mut left_bytes = fixed_leaf_golden(2);
    put_i64(&mut left_bytes, LEAF_HEADER + 10, -7);
    let mut right_bytes = fixed_leaf_golden(2);
    put_i64(&mut right_bytes, LEAF_HEADER, -4);
    let left = fixture.install(&left_bytes);
    let right = fixture.install(&right_bytes);
    let mut root = interior_golden();
    put_i32(&mut root, COUNT_OFFSET, 2);
    put_i64(&mut root, INTERIOR_HEADER, -8);
    put_i32(&mut root, INTERIOR_HEADER + KEY_SIZE, left);
    put_i64(&mut root, INTERIOR_HEADER + INTERIOR_ENTRY, -4);
    put_i32(
        &mut root,
        INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE,
        right,
    );
    put_i32(&mut left_bytes, 5, -1);
    put_i32(&mut left_bytes, 9, right);
    put_i32(&mut right_bytes, 5, left);
    put_i32(&mut right_bytes, 9, -1);
    fixture.replace(left, &left_bytes);
    fixture.replace(right, &right_bytes);
    let root = fixture.install(&root);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(
        table,
        crate::db::table::Bounds {
            min_key: i64::MIN,
            max_key: i64::MAX,
            start_key: i64::MIN,
            start_inclusive: true,
        },
    )
    .unwrap();
    let page = engine::next_page(cursor, crate::db::table::Direction::Forward, 4096).unwrap();
    let mut expected = Vec::new();
    for (key, body) in [
        (-8i64, b"ab".as_slice()),
        (-7, b"cd"),
        (-4, b"ab"),
        (99, b"cd"),
    ] {
        expected.extend_from_slice(&key.to_be_bytes());
        expected.extend_from_slice(&2i32.to_be_bytes());
        expected.extend_from_slice(body);
    }
    assert_eq!(page.bytes, expected);
    assert_eq!(page.count, 4);
    assert!(!page.has_more);
}

#[test]
fn node_cache_repeated_release_is_idempotent() {
    let fixture = Fixture::new();
    let id = fixture.install(&fixed_leaf_golden(2));
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    let node = cache.get(id).unwrap();
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.release_all().unwrap();
    cache.release_all().unwrap();
    assert_eq!(cache.get(id).unwrap().buffer_id(), id);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}
