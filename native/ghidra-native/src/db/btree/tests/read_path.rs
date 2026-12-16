use super::*;

#[test]
fn get_has_miss_and_pin_release() {
    let fixture = Fixture::new();
    let root = install_tree(&fixture);
    let mut probe = OpJournal::new(Arc::clone(&fixture.bm));
    let root_node = probe.get(root).unwrap();
    let interior = root_node.as_interior().unwrap();
    assert_eq!(interior.key(1), -4);
    assert_eq!(interior.find_child(-4), 1);
    let right = probe.get(interior.child(1)).unwrap();
    assert_eq!(right.as_fixed_leaf(2).unwrap().key(0), -4);
    probe.release_all().unwrap();
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, -8), Ok(Some(b"ab".to_vec())));
    assert_eq!(engine::get_body(table, -4), Ok(Some(b"ab".to_vec())));
    assert_eq!(engine::get_body(table, 99), Ok(Some(b"cd".to_vec())));
    assert_eq!(engine::get_body(table, 98), Ok(None));
    assert!(engine::has_key(table, 99).unwrap());
    assert!(!engine::has_key(table, 100).unwrap());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
    engine::dispose_table(table).unwrap();
}

// `has` is Java `Table.hasRecord` parity: descend once and check key
// presence. It must never open an indirect record's ChainedBuffer.
#[test]
fn has_does_not_read_a_corrupt_indirect_chain() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    let body = vec![0x5a; 239];
    let (root, inserted) = engine::put_body(table, 7, &body).unwrap();
    assert!(inserted);
    let mut bytes = {
        let mut bm = fixture.bm.lock().unwrap();
        let bytes = bm.get_buffer(root).unwrap();
        bm.release_buffer(root, &bytes, false, false).unwrap();
        bytes
    };
    assert_eq!(bytes[0], 1, "root must be a variable leaf");
    let record_offset = i32::from_be_bytes(bytes[21..25].try_into().unwrap()) as usize;
    assert_eq!(bytes[25], 1, "record must be indirect");
    put_i32(&mut bytes, record_offset, i32::MAX);
    fixture.replace(root, &bytes);

    assert_eq!(engine::has_key(table, 7), Ok(true));
    assert_eq!(engine::get_body(table, 7), Err(GN_E_INTERNAL));
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
    engine::dispose_table(table).unwrap();
}

#[test]
fn has_reports_missing_keys_in_fixed_and_variable_trees() {
    let fixture = Fixture::new();
    let root = install_tree(&fixture);
    let fixed = fixture.open(root);
    assert_eq!(engine::has_key(fixed, -8), Ok(true));
    assert_eq!(engine::has_key(fixed, 100), Ok(false));
    engine::dispose_table(fixed).unwrap();

    let variable = fixture.open_variable(-1);
    engine::put_body(variable, 1, b"a").unwrap();
    engine::put_body(variable, 3, b"c").unwrap();
    assert_eq!(engine::has_key(variable, 3), Ok(true));
    assert_eq!(engine::has_key(variable, 2), Ok(false));
    engine::dispose_table(variable).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
}

#[test]
fn has_tracks_put_and_delete_in_fixed_and_variable_trees() {
    let fixture = Fixture::new();
    let variable = fixture.open_variable(-1);
    assert_eq!(engine::has_key(variable, 5), Ok(false));
    engine::put_body(variable, 5, b"x").unwrap();
    assert_eq!(engine::has_key(variable, 5), Ok(true));
    engine::delete_key(variable, 5).unwrap();
    assert_eq!(engine::has_key(variable, 5), Ok(false));
    engine::dispose_table(variable).unwrap();

    let root = install_tree(&fixture);
    let fixed = fixture.open(root);
    assert_eq!(engine::has_key(fixed, 42), Ok(false));
    engine::put_body(fixed, 42, b"zz").unwrap();
    assert_eq!(engine::has_key(fixed, 42), Ok(true));
    engine::delete_key(fixed, 42).unwrap();
    assert_eq!(engine::has_key(fixed, 42), Ok(false));
    engine::dispose_table(fixed).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
}

#[test]
fn below_minimum_keys_are_misses_without_pins() {
    let fixture = Fixture::new();
    let root = install_tree(&fixture);
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, -9), Ok(None));
    assert!(!engine::has_key(table, -9).unwrap());
    engine::dispose_table(table).unwrap();

    let root = fixture.install(&fixed_leaf_golden(2));
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, -9), Ok(None));
    assert!(!engine::has_key(table, -9).unwrap());
    engine::dispose_table(table).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
}

#[test]
fn root_leaf_and_empty_table_reads() {
    let fixture = Fixture::new();
    let root = fixture.install(&fixed_leaf_golden(2));
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, -8), Ok(Some(b"ab".to_vec())));
    assert_eq!(engine::get_body(table, 100), Ok(None));
    engine::dispose_table(table).unwrap();
    let table = fixture.open(-1);
    assert_eq!(engine::get_body(table, 1), Ok(None));
    assert!(!engine::has_key(table, 1).unwrap());
    engine::dispose_table(table).unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn corrupt_root_and_descendant_fail_without_pins() {
    let fixture = Fixture::new();
    let invalid = fixture.install(&[0; 64]);
    assert!(engine::open_table(fixture.handle, invalid, 7, &[4], Some(2)).is_err());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);

    let child = fixture.install(&[0; 64]);
    let mut bytes = interior_golden();
    put_i32(&mut bytes, COUNT_OFFSET, 2);
    put_i64(&mut bytes, INTERIOR_HEADER, -8);
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, child);
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 99);
    put_i32(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE, 1);
    let root = fixture.install(&bytes);
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, -8), Err(GN_E_INTERNAL));
    assert_eq!(engine::has_key(table, -8), Err(GN_E_INTERNAL));
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
    engine::dispose_table(table).unwrap();

    let leaf = fixture.install(&fixed_leaf_golden(2));
    let mut bytes = interior_golden();
    put_i32(&mut bytes, COUNT_OFFSET, 2);
    put_i64(&mut bytes, INTERIOR_HEADER, -8);
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, leaf);
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 99);
    put_i32(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE, 1);
    // A declared count whose computed entries exceed the buffer is
    // rejected by open, with no pin leak.
    put_i32(&mut bytes, COUNT_OFFSET, 200);
    let root = fixture.install(&bytes);
    assert!(engine::open_table(fixture.handle, root, 7, &[4], Some(2)).is_err());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn child_cycle_is_rejected_without_pins() {
    let fixture = Fixture::new();
    let mut bytes = interior_golden();
    put_i32(&mut bytes, COUNT_OFFSET, 2);
    put_i64(&mut bytes, INTERIOR_HEADER, -8);
    put_i32(&mut bytes, INTERIOR_HEADER + KEY_SIZE, 0);
    put_i64(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 99);
    put_i32(&mut bytes, INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE, 0);
    let root = fixture.install(&bytes);
    let table = fixture.open(root);
    assert_eq!(engine::get_body(table, 0), Err(GN_E_INTERNAL));
    assert_eq!(engine::has_key(table, 0), Err(GN_E_INTERNAL));
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    engine::dispose_table(table).unwrap();
}
