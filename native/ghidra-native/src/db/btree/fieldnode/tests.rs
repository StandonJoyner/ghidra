use super::*;

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

/// Fixed-key leaf whose entries are `[key][RecOff][Ind]` (node type 6).
fn fixed_varrec_leaf(
    key_size: usize,
    entries: &[(Vec<u8>, usize, u8)],
    total: usize,
) -> Vec<u8> {
    let mut bytes = vec![0u8; total];
    bytes[0] = 6;
    put_u32(&mut bytes, 1, entries.len() as u32);
    put_i32(&mut bytes, 5, -1);
    put_i32(&mut bytes, 9, -1);
    let mut offset = 13;
    for (key, record_offset, indirect) in entries {
        assert_eq!(key.len(), key_size);
        bytes[offset..offset + key_size].copy_from_slice(key);
        put_u32(&mut bytes, offset + key_size, *record_offset as u32);
        bytes[offset + key_size + 4] = *indirect;
        offset += key_size + 5;
    }
    bytes
}

/// Fixed-key leaf whose entries are `[key][Record]` (node type 7).
fn fixed_fixedrec_leaf(key_size: usize, record_length: usize, keys: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![0u8; 13 + keys.len() * (key_size + record_length)];
    bytes[0] = 7;
    put_u32(&mut bytes, 1, keys.len() as u32);
    put_i32(&mut bytes, 5, -1);
    put_i32(&mut bytes, 9, -1);
    let mut offset = 13;
    for (index, key) in keys.iter().enumerate() {
        bytes[offset..offset + key_size].copy_from_slice(key);
        for byte in &mut bytes[offset + key_size..offset + key_size + record_length] {
            *byte = index as u8;
        }
        offset += key_size + record_length;
    }
    bytes
}

fn string_key(value: &[u8]) -> Vec<u8> {
    let mut bytes = (value.len() as i32).to_be_bytes().to_vec();
    bytes.extend_from_slice(value);
    bytes
}

#[test]
fn fixed_rec_leaf_exposes_inline_records() {
    let keys = vec![vec![0xa1; 16], vec![0xa2; 16], vec![0xa3; 16]];
    let bytes = fixed_fixedrec_leaf(16, 4, &keys);
    let leaf = FieldLeaf::new(&bytes, KeyShape::Fixed(16), 4).unwrap();

    assert_eq!(leaf.key_count(), 3);
    assert_eq!(leaf.node_type(), 7);
    assert_eq!(leaf.key(1).unwrap(), &[0xa2; 16][..]);
    assert_eq!(
        leaf.record(0).unwrap(),
        RecordSlot::Inline {
            offset: 13 + 16,
            length: 4
        }
    );
    assert_eq!(
        leaf.record(2).unwrap(),
        RecordSlot::Inline {
            offset: 13 + 2 * 20 + 16,
            length: 4
        }
    );
}

#[test]
fn fixed_rec_leaf_supports_zero_column_index_tables() {
    let keys = vec![vec![0x01; 9], vec![0x02; 9]];
    let bytes = fixed_fixedrec_leaf(9, 0, &keys);
    let leaf = FieldLeaf::new(&bytes, KeyShape::Fixed(9), 0).unwrap();

    assert_eq!(leaf.key(0).unwrap(), &[0x01; 9][..]);
    assert_eq!(
        leaf.record(1).unwrap(),
        RecordSlot::Inline {
            offset: 13 + 9 + 9,
            length: 0
        }
    );
}

#[test]
fn fixed_var_rec_leaf_derives_body_lengths_from_neighbouring_offsets() {
    let entries = vec![
        (vec![0x10; 16], 200usize, 0u8),
        (vec![0x20; 16], 180, 0),
        (vec![0x30; 16], 160, 0),
    ];
    let bytes = fixed_varrec_leaf(16, &entries, 256);
    let leaf = FieldLeaf::new(&bytes, KeyShape::Fixed(16), 0).unwrap();

    assert_eq!(leaf.key(2).unwrap(), &[0x30; 16][..]);
    assert_eq!(
        leaf.record(0).unwrap(),
        RecordSlot::Inline {
            offset: 200,
            length: 56
        }
    );
    assert_eq!(
        leaf.record(1).unwrap(),
        RecordSlot::Inline {
            offset: 180,
            length: 20
        }
    );
    assert_eq!(
        leaf.record(2).unwrap(),
        RecordSlot::Inline {
            offset: 160,
            length: 20
        }
    );
}

#[test]
fn fixed_var_rec_leaf_reports_indirect_records() {
    let entries = vec![(vec![0x44; 9], 240usize, 1u8)];
    let mut bytes = fixed_varrec_leaf(9, &entries, 256);
    put_i32(&mut bytes, 240, 77);
    let leaf = FieldLeaf::new(&bytes, KeyShape::Fixed(9), 0).unwrap();

    assert_eq!(leaf.record(0).unwrap(), RecordSlot::Indirect { chain: 77 });
}

#[test]
fn var_key_leaf_reads_string_keys_and_inline_bodies() {
    let mut bytes = vec![0u8; 256];
    bytes[0] = 4;
    bytes[1] = 4; // StringField
    put_u32(&mut bytes, 2, 2);
    put_i32(&mut bytes, 6, -1);
    put_i32(&mut bytes, 10, -1);

    let key0 = string_key(b"ab"); // 6 bytes at 230
    let key1 = string_key(b"c"); // 5 bytes at 220
    bytes[230..236].copy_from_slice(&key0);
    bytes[220..225].copy_from_slice(&key1);
    // Entry 0 at 14, entry 1 at 19.
    put_u32(&mut bytes, 14, 230);
    bytes[18] = 0;
    put_u32(&mut bytes, 19, 220);
    bytes[23] = 0;

    let leaf = FieldLeaf::new(&bytes, KeyShape::Var { pk_len: None }, 0).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert!(leaf.is_var_key());
    // Keys come back in full stored encoding: length prefix included (DA130).
    assert_eq!(leaf.key(0).unwrap(), &[0, 0, 0, 2, b'a', b'b'][..]);
    assert_eq!(leaf.key(1).unwrap(), &[0, 0, 0, 1, b'c'][..]);
    // Java's VarKeyRecordNode packs [key][record] per entry, so entry 1's
    // record ends where entry 0's key starts: 225..230 is five bytes, not the
    // eleven a distance heuristic between record starts would report.
    assert_eq!(
        leaf.record(0).unwrap(),
        RecordSlot::Inline {
            offset: 236,
            length: 20
        }
    );
    assert_eq!(
        leaf.record(1).unwrap(),
        RecordSlot::Inline {
            offset: 225,
            length: 5
        }
    );
}

#[test]
fn var_key_leaf_reads_index_keys_with_primary_key_tail() {
    let mut bytes = vec![0u8; 128];
    bytes[0] = 4;
    bytes[1] = 0x34;
    put_u32(&mut bytes, 2, 1);
    put_i32(&mut bytes, 6, -1);
    put_i32(&mut bytes, 10, -1);

    let mut key = string_key(b"zz");
    key.extend_from_slice(&7i64.to_be_bytes()); // 14 bytes at 100
    bytes[100..114].copy_from_slice(&key);
    put_u32(&mut bytes, 14, 100);

    let leaf = FieldLeaf::new(&bytes, KeyShape::Var { pk_len: Some(8) }, 0).unwrap();
    // Full stored encoding: [len][value][pk] (DA130).
    assert_eq!(leaf.key(0).unwrap().len(), 14);
    assert_eq!(&leaf.key(0).unwrap()[4..6], b"zz");
    assert_eq!(&leaf.key(0).unwrap()[6..], &7i64.to_be_bytes());
    assert_eq!(
        leaf.record(0).unwrap(),
        RecordSlot::Inline {
            offset: 114,
            length: 14
        }
    );
}

#[test]
fn interior_nodes_expose_their_children() {
    let mut fixed = vec![0u8; 64];
    fixed[0] = 5;
    put_u32(&mut fixed, 1, 2);
    fixed[5..14].copy_from_slice(&[0x01; 9]);
    put_i32(&mut fixed, 14, 100);
    fixed[18..27].copy_from_slice(&[0x02; 9]);
    put_i32(&mut fixed, 27, 200);

    let interior = FieldInterior::new(&fixed, KeyShape::Fixed(9)).unwrap();
    assert_eq!(interior.key_count(), 2);
    assert_eq!(interior.child(0).unwrap(), 100);
    assert_eq!(interior.child(1).unwrap(), 200);

    let mut var = vec![0u8; 64];
    var[0] = 3;
    var[1] = 4;
    put_u32(&mut var, 2, 1);
    put_u32(&mut var, 6, 40);
    put_i32(&mut var, 10, 300);

    let interior = FieldInterior::new(&var, KeyShape::Var { pk_len: None }).unwrap();
    assert_eq!(interior.child(0).unwrap(), 300);
    assert_eq!(interior.child(1), Err(GN_E_INTERNAL));
}

#[test]
fn corrupt_nodes_are_rejected_instead_of_panicking() {
    // Key count larger than the buffer can hold.
    let mut bytes = vec![0u8; 32];
    bytes[0] = 7;
    put_u32(&mut bytes, 1, 64);
    assert_eq!(
        FieldLeaf::new(&bytes, KeyShape::Fixed(16), 0).map(|_| ()),
        Err(GN_E_INTERNAL)
    );

    // A var-key leaf whose key offset points outside the buffer.
    let mut bytes = vec![0u8; 64];
    bytes[0] = 4;
    put_u32(&mut bytes, 2, 1);
    put_u32(&mut bytes, 14, 10_000);
    let leaf = FieldLeaf::new(&bytes, KeyShape::Var { pk_len: None }, 0).unwrap();
    assert_eq!(leaf.key(0), Err(GN_E_INTERNAL));

    // Node type 8 is a chained buffer, not a BTree node.
    let bytes = vec![8u8; 16];
    assert_eq!(
        FieldLeaf::new(&bytes, KeyShape::Fixed(8), 0).map(|_| ()),
        Err(GN_E_INTERNAL)
    );
}

#[test]
fn leaf_links_use_family_specific_offsets() {
    let mut fixed = fixed_fixedrec_leaf(8, 0, &[vec![1u8; 8]]);
    put_i32(&mut fixed, 5, 12);
    put_i32(&mut fixed, 9, 34);
    let leaf = FieldLeaf::new(&fixed, KeyShape::Fixed(8), 0).unwrap();
    assert_eq!(leaf.previous_leaf(), 12);
    assert_eq!(leaf.next_leaf(), 34);

    let mut var = vec![0u8; 64];
    var[0] = 4;
    put_u32(&mut var, 2, 0);
    put_i32(&mut var, 6, 56);
    put_i32(&mut var, 10, 78);
    let leaf = FieldLeaf::new(&var, KeyShape::Var { pk_len: None }, 0).unwrap();
    assert_eq!(leaf.previous_leaf(), 56);
    assert_eq!(leaf.next_leaf(), 78);
}

/* ---- var-key leaf mutation (DA131 probe) ---- */

fn idx_key(value: &str, pk: i64) -> Vec<u8> {
    let mut bytes = (value.len() as i32).to_be_bytes().to_vec();
    bytes.extend_from_slice(value.as_bytes());
    bytes.extend_from_slice(&pk.to_be_bytes());
    bytes
}

fn empty_var_leaf(total: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; total];
    bytes[0] = 4;
    bytes[1] = 0x34;
    put_i32(&mut bytes, 6, -1);
    put_i32(&mut bytes, 10, -1);
    bytes
}

/// Byte-exact against a leaf Java produced for the same three inserts
/// (captured 2026-12-11 from VarKeyRecordNode via a 4096-byte DBHandle;
/// buffer length 4091, entries at 14, records packed from the tail in
/// reverse index order). This is the write-format compatibility proof:
/// identical bytes are readable by Java's reader by construction.
#[test]
fn var_leaf_insert_matches_the_java_produced_bytes() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let mut bytes = empty_var_leaf(4091);
    for (value, pk) in [("alpha", 1000i64), ("beta", 1001), ("alpha", 1002)] {
        insert_var_key(&mut bytes, order, &idx_key(value, pk), &[])
            .expect("insert into empty leaf");
    }
    let mut expected = empty_var_leaf(4091);
    expected[2..6].copy_from_slice(&3u32.to_be_bytes());
    for (index, offset) in [4074u32, 4057, 4041].iter().enumerate() {
        let at = 14 + index * 5;
        expected[at..at + 4].copy_from_slice(&offset.to_be_bytes());
    }
    for (offset, key) in [
        (4074usize, idx_key("alpha", 1000)),
        (4057, idx_key("alpha", 1002)),
        (4041, idx_key("beta", 1001)),
    ] {
        expected[offset..offset + key.len()].copy_from_slice(&key);
    }
    assert_eq!(bytes, expected);
}

#[test]
fn var_leaf_insert_delete_roundtrip_through_the_reader() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("c", 3), &[9]).unwrap();
    insert_var_key(&mut bytes, order, &idx_key("a", 1), &[7]).unwrap();
    insert_var_key(&mut bytes, order, &idx_key("b", 2), &[]).unwrap();

    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key_count(), 3);
    assert_eq!(leaf.key(0).unwrap(), idx_key("a", 1).as_slice());
    assert_eq!(leaf.key(1).unwrap(), idx_key("b", 2).as_slice());
    assert_eq!(leaf.key(2).unwrap(), idx_key("c", 3).as_slice());
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[7][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[][..]));
    assert_eq!(leaf.inline_body(2).unwrap(), Some(&[9][..]));

    assert_eq!(
        insert_var_key(&mut bytes, order, &idx_key("a", 1), &[]),
        Err(LeafWriteError::Exists)
    );
    delete_var_key(&mut bytes, order, &idx_key("b", 2)).unwrap();
    assert_eq!(
        delete_var_key(&mut bytes, order, &idx_key("b", 2)),
        Err(LeafWriteError::NotFound)
    );

    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert_eq!(leaf.key(0).unwrap(), idx_key("a", 1).as_slice());
    assert_eq!(leaf.key(1).unwrap(), idx_key("c", 3).as_slice());
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[9][..]));
}

/// An indirect insert that sorts before every existing record drives
/// `var_leaf_move_records` with `from == 0`: the record span ends at the
/// leaf tail (`bytes.len()`), not at a predecessor offset.
#[test]
fn var_leaf_indirect_insert_at_front_moves_records_to_the_leaf_tail() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("b", 2), &[7]).unwrap();
    insert_var_key_indirect(&mut bytes, order, &idx_key("a", 1), 9).unwrap();

    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert_eq!(leaf.key(0).unwrap(), idx_key("a", 1).as_slice());
    assert_eq!(leaf.key(1).unwrap(), idx_key("b", 2).as_slice());
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("a", 1)).unwrap(),
        Some(9)
    );
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[7][..]));
}

/// An indirect insert between two records and one at the tail: the new
/// record must land in the gap opened by `var_leaf_move_records`, not
/// over the moved records (both cases once computed `data_end - total`).
#[test]
fn var_leaf_indirect_insert_in_the_middle_and_at_the_tail() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("a", 1), &[7]).unwrap();
    insert_var_key(&mut bytes, order, &idx_key("c", 3), &[9]).unwrap();
    insert_var_key_indirect(&mut bytes, order, &idx_key("b", 2), 5).unwrap();
    insert_var_key_indirect(&mut bytes, order, &idx_key("d", 4), 6).unwrap();

    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key_count(), 4);
    for (index, (name, value)) in [("a", 1), ("b", 2), ("c", 3), ("d", 4)]
        .into_iter()
        .enumerate()
    {
        assert_eq!(leaf.key(index).unwrap(), idx_key(name, value).as_slice());
    }
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[7][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), None);
    assert_eq!(leaf.inline_body(2).unwrap(), Some(&[9][..]));
    assert_eq!(leaf.inline_body(3).unwrap(), None);
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("b", 2)).unwrap(),
        Some(5)
    );
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("d", 4)).unwrap(),
        Some(6)
    );
}

/// Java `VarKeyRecordNode.maxRecordLength`: `((bufferSize - 14) >> 2) - 5 - keyLen`.
#[test]
fn var_leaf_inline_max_matches_the_java_formula() {
    assert_eq!(var_leaf_inline_max(256, 17), 38);
    assert_eq!(var_leaf_inline_max(1024, 17), 230);
    assert_eq!(var_leaf_inline_max(256, 250), 0);
    assert_eq!(var_leaf_inline_max(256, 251), 0);
}

#[test]
fn var_leaf_entry_state_reports_inline_and_indirect() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("a", 1), &[7, 8]).unwrap();
    insert_var_key_indirect(&mut bytes, order, &idx_key("b", 2), 42).unwrap();

    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("a", 1)).unwrap(),
        Some(VarLeafEntry::Inline { body_len: 2 })
    );
    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("b", 2)).unwrap(),
        Some(VarLeafEntry::Indirect { chain_id: 42 })
    );
    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("z", 9)).unwrap(),
        None
    );
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("a", 1)).unwrap(),
        None
    );
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("b", 2)).unwrap(),
        Some(42)
    );
    assert_eq!(
        var_leaf_chain_id(&bytes, order, &idx_key("z", 9)).unwrap(),
        None
    );
}

#[test]
fn update_var_key_inline_grows_shrinks_and_refuses() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("a", 1), &[1, 2]).unwrap();
    insert_var_key(&mut bytes, order, &idx_key("b", 2), &[3]).unwrap();

    // Grow in place: the record above moves toward the leaf tail.
    assert!(update_var_key_inline(&mut bytes, order, &idx_key("a", 1), &[9; 20]).unwrap());
    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key(0).unwrap(), idx_key("a", 1).as_slice());
    assert_eq!(leaf.key(1).unwrap(), idx_key("b", 2).as_slice());
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[9u8; 20][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[3][..]));

    // Shrink back.
    assert!(update_var_key_inline(&mut bytes, order, &idx_key("a", 1), &[5]).unwrap());
    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[5][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[3][..]));

    // A body beyond the inline ceiling is refused, image untouched.
    let before = bytes.clone();
    let too_big = vec![0u8; var_leaf_inline_max(256, idx_key("a", 1).len()) + 1];
    assert_eq!(
        update_var_key_inline(&mut bytes, order, &idx_key("a", 1), &too_big),
        Err(LeafWriteError::TooLarge)
    );
    assert_eq!(bytes, before);

    assert_eq!(
        update_var_key_inline(&mut bytes, order, &idx_key("z", 9), &[1]),
        Err(LeafWriteError::NotFound)
    );
    insert_var_key_indirect(&mut bytes, order, &idx_key("c", 3), 7).unwrap();
    assert_eq!(
        update_var_key_inline(&mut bytes, order, &idx_key("c", 3), &[1]),
        Err(LeafWriteError::Indirect)
    );
}

#[test]
fn update_var_key_to_indirect_and_back_roundtrip() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut bytes = empty_var_leaf(256);
    insert_var_key(&mut bytes, order, &idx_key("a", 1), &[1, 2, 3, 4, 5]).unwrap();
    insert_var_key(&mut bytes, order, &idx_key("b", 2), &[6]).unwrap();

    update_var_key_to_indirect(&mut bytes, order, &idx_key("a", 1), 0x11223344).unwrap();
    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.key(0).unwrap(), idx_key("a", 1).as_slice());
    assert_eq!(leaf.inline_body(0).unwrap(), None);
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[6][..]));
    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("a", 1)).unwrap(),
        Some(VarLeafEntry::Indirect {
            chain_id: 0x11223344
        })
    );

    // A chain id needs four bytes of body; a 3-byte body is refused.
    insert_var_key(&mut bytes, order, &idx_key("c", 3), &[1, 2, 3]).unwrap();
    let before = bytes.clone();
    assert_eq!(
        update_var_key_to_indirect(&mut bytes, order, &idx_key("c", 3), 5),
        Err(LeafWriteError::Corrupt)
    );
    assert_eq!(bytes, before);

    // Back to inline, shrinking the record.
    assert!(update_var_key_to_inline(&mut bytes, order, &idx_key("a", 1), &[7, 8, 9]).unwrap());
    let leaf = FieldLeaf::new(&bytes, shape, 0).unwrap();
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[7, 8, 9][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[6][..]));
    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("a", 1)).unwrap(),
        Some(VarLeafEntry::Inline { body_len: 3 })
    );

    // `to_inline` on an inline entry is refused.
    assert_eq!(
        update_var_key_to_inline(&mut bytes, order, &idx_key("b", 2), &[1]),
        Err(LeafWriteError::Corrupt)
    );

    // `to_inline` over the inline ceiling is refused.
    insert_var_key(&mut bytes, order, &idx_key("d", 4), &[1, 2, 3, 4]).unwrap();
    update_var_key_to_indirect(&mut bytes, order, &idx_key("d", 4), 9).unwrap();
    let too_big = vec![0u8; var_leaf_inline_max(256, idx_key("d", 4).len()) + 1];
    assert_eq!(
        update_var_key_to_inline(&mut bytes, order, &idx_key("d", 4), &too_big),
        Err(LeafWriteError::TooLarge)
    );
}

/// Filling the leaf with 13-byte-key indirect entries leaves fewer than 22
/// bytes (one whole entry), so turning one of them into an inline body at
/// the ceiling must report "does not fit" (`Ok(false)`) and leave the image
/// unchanged.
#[test]
fn update_var_key_to_inline_refuses_growth_that_does_not_fit() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let mut bytes = empty_var_leaf(256);
    let mut entries = 0i64;
    loop {
        let before = bytes.clone();
        if insert_var_key_indirect(
            &mut bytes,
            order,
            &idx_key("k", entries),
            entries as i32 + 1,
        )
        .is_err()
        {
            bytes = before;
            break;
        }
        entries += 1;
    }
    assert!(entries >= 5, "the leaf filled after {entries} entries");
    let ceiling = var_leaf_inline_max(256, idx_key("k", 0).len());
    let before = bytes.clone();
    assert_eq!(
        update_var_key_to_inline(&mut bytes, order, &idx_key("k", 0), &vec![0u8; ceiling]),
        Ok(false)
    );
    assert_eq!(bytes, before);
    assert_eq!(
        var_leaf_entry_state(&bytes, order, &idx_key("k", 0)).unwrap(),
        Some(VarLeafEntry::Indirect { chain_id: 1 })
    );
}

#[test]
fn update_fixed_key_overwrites_the_body_in_place() {
    let order = crate::db::table::KeyOrder::for_key_type(0x33);
    let mut bytes = empty_fixed_leaf(131);
    insert_fixed_key(
        &mut bytes,
        16,
        4,
        order,
        &fixed_idx_key(10, 1000),
        &[1, 2, 3, 4],
    )
    .unwrap();
    insert_fixed_key(
        &mut bytes,
        16,
        4,
        order,
        &fixed_idx_key(20, 1001),
        &[5, 6, 7, 8],
    )
    .unwrap();

    update_fixed_key(
        &mut bytes,
        16,
        4,
        order,
        &fixed_idx_key(10, 1000),
        &[9, 9, 9, 9],
    )
    .unwrap();
    let leaf = FieldLeaf::new(&bytes, KeyShape::Fixed(16), 4).unwrap();
    assert_eq!(leaf.key_count(), 2);
    assert_eq!(leaf.key(0).unwrap(), fixed_idx_key(10, 1000).as_slice());
    assert_eq!(leaf.key(1).unwrap(), fixed_idx_key(20, 1001).as_slice());
    assert_eq!(leaf.inline_body(0).unwrap(), Some(&[9u8; 4][..]));
    assert_eq!(leaf.inline_body(1).unwrap(), Some(&[5, 6, 7, 8][..]));

    let before = bytes.clone();
    assert_eq!(
        update_fixed_key(
            &mut bytes,
            16,
            4,
            order,
            &fixed_idx_key(10, 1000),
            &[1, 2, 3]
        ),
        Err(LeafWriteError::Corrupt)
    );
    assert_eq!(bytes, before);
    assert_eq!(
        update_fixed_key(&mut bytes, 16, 4, order, &fixed_idx_key(99, 9), &[0; 4]),
        Err(LeafWriteError::NotFound)
    );
}

#[test]
fn var_leaf_insert_refuses_when_full() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let mut bytes = empty_var_leaf(512);
    let mut inserted = 0;
    loop {
        let key = idx_key(&format!("k{inserted:02}"), inserted as i64);
        match insert_var_key(&mut bytes, order, &key, &[1]) {
            Ok(()) => inserted += 1,
            Err(LeafWriteError::Full) => break,
            Err(other) => panic!("unexpected refusal: {other:?}"),
        }
        assert!(inserted < 64, "insert loop must terminate");
    }
    assert!(inserted >= 2, "some rows must fit before Full");
    let leaf = FieldLeaf::new(&bytes, KeyShape::Var { pk_len: Some(8) }, 0).unwrap();
    assert_eq!(leaf.key_count(), inserted);
}

#[test]
fn var_leaf_split_preserves_every_row_in_order() {
    let order = crate::db::table::KeyOrder::for_key_type(0x34);
    let mut leaf = empty_var_leaf(256);
    for (value, pk, body) in [
        ("alpha", 1000i64, vec![1u8]),
        ("beta", 1001, vec![2]),
        ("alpha", 1002, vec![3]),
        ("gamma", 1003, vec![4]),
    ] {
        insert_var_key(&mut leaf, order, &idx_key(value, pk), &body).unwrap();
    }
    let shape = KeyShape::Var { pk_len: Some(8) };
    let collect = |bytes: &[u8]| -> Vec<(Vec<u8>, Vec<u8>)> {
        let decoded = FieldLeaf::new(bytes, shape, 0).unwrap();
        (0..decoded.key_count())
            .map(|i| {
                (
                    decoded.key(i).unwrap().to_vec(),
                    decoded.inline_body(i).unwrap().unwrap().to_vec(),
                )
            })
            .collect()
    };
    let before = collect(&leaf);

    let mut right = empty_var_leaf(256);
    let split_index = split_var_leaf(&mut leaf, &mut right, 8).unwrap();
    assert!(
        (1..before.len()).contains(&split_index),
        "split index {split_index} must keep both halves non-empty"
    );
    let mut after = collect(&leaf);
    assert_eq!(after.len(), split_index);
    after.extend(collect(&right));
    assert_eq!(after, before);
}

#[test]
fn var_interior_build_insert_update_split_roundtrip() {
    let shape = KeyShape::Var { pk_len: Some(8) };
    let mut interior = vec![0u8; 256];
    build_var_interior(
        &mut interior,
        0x34,
        &[(idx_key("a", 0), 10), (idx_key("c", 0), 11)],
    )
    .unwrap();
    let decoded = FieldInterior::new(&interior, shape).unwrap();
    assert_eq!(decoded.key_count(), 2);
    assert_eq!(decoded.key(0).unwrap(), idx_key("a", 0).as_slice());
    assert_eq!(decoded.child(1).unwrap(), 11);

    // Insert "b" between a and c, then widen it to "bb".
    insert_var_interior_entry(&mut interior, 8, 1, &idx_key("b", 0), 12).unwrap();
    update_var_interior_key(&mut interior, 8, 1, &idx_key("bb", 0)).unwrap();
    let decoded = FieldInterior::new(&interior, shape).unwrap();
    assert_eq!(decoded.key_count(), 3);
    assert_eq!(decoded.key(1).unwrap(), idx_key("bb", 0).as_slice());
    assert_eq!(decoded.child(1).unwrap(), 12);
    assert_eq!(decoded.child(2).unwrap(), 11);

    // Grow to five separators and split.
    insert_var_interior_entry(&mut interior, 8, 3, &idx_key("d", 0), 13).unwrap();
    insert_var_interior_entry(&mut interior, 8, 4, &idx_key("e", 0), 14).unwrap();
    let before: Vec<(Vec<u8>, i32)> = {
        let d = FieldInterior::new(&interior, shape).unwrap();
        (0..d.key_count())
            .map(|i| (d.key(i).unwrap().to_vec(), d.child(i).unwrap()))
            .collect()
    };
    let mut right = vec![0u8; 256];
    right[0] = 3;
    right[1] = 0x34;
    let split_index = split_var_interior(&mut interior, &mut right, 8).unwrap();
    assert!(
        (1..before.len()).contains(&split_index),
        "split index {split_index} must keep both halves non-empty"
    );
    let collect = |bytes: &[u8]| -> Vec<(Vec<u8>, i32)> {
        let d = FieldInterior::new(bytes, shape).unwrap();
        (0..d.key_count())
            .map(|i| (d.key(i).unwrap().to_vec(), d.child(i).unwrap()))
            .collect()
    };
    let mut after = collect(&interior);
    assert_eq!(after.len(), split_index);
    after.extend(collect(&right));
    assert_eq!(after, before);
}

fn fixed_idx_key(value: i64, pk: i64) -> Vec<u8> {
    let mut k = value.to_be_bytes().to_vec();
    k.extend_from_slice(&pk.to_be_bytes());
    k
}

fn empty_fixed_leaf(total: usize) -> Vec<u8> {
    let mut bytes = vec![0u8; total];
    bytes[0] = 7;
    put_i32(&mut bytes, 5, -1);
    put_i32(&mut bytes, 9, -1);
    bytes
}

/// DA135 golden: inserts in Java order (30/1000, 10/1001, 20/1002, 10/1003)
/// into a fresh 4091-byte leaf must reproduce the captured Java bytes:
/// header 07|count=4|prev=-1|next=-1, then entries stride 16 sorted.
#[test]
fn fixed_leaf_insert_matches_the_java_produced_bytes() {
    let order = crate::db::table::KeyOrder::for_key_type(0x33);
    let mut bytes = empty_fixed_leaf(4091);
    for (value, pk) in [(30i64, 1000i64), (10, 1001), (20, 1002), (10, 1003)] {
        insert_fixed_key(&mut bytes, 16, 0, order, &fixed_idx_key(value, pk), &[])
            .expect("insert into empty fixed leaf");
    }
    let mut expected = empty_fixed_leaf(4091);
    expected[1..5].copy_from_slice(&4u32.to_be_bytes());
    for (index, (value, pk)) in [(10i64, 1001i64), (10, 1003), (20, 1002), (30, 1000)]
        .iter()
        .enumerate()
    {
        let at = 13 + index * 16;
        expected[at..at + 16].copy_from_slice(&fixed_idx_key(*value, *pk));
    }
    assert_eq!(bytes, expected);
}

#[test]
fn fixed_leaf_split_and_interior_roundtrip() {
    let order = crate::db::table::KeyOrder::for_key_type(0x33);
    let mut leaf = empty_fixed_leaf(256);
    for i in 0..6i64 {
        insert_fixed_key(
            &mut leaf,
            16,
            0,
            order,
            &fixed_idx_key(i * 10, 1000 + i),
            &[],
        )
        .unwrap();
    }
    assert_eq!(
        insert_fixed_key(&mut leaf, 16, 0, order, &fixed_idx_key(20, 1002), &[]),
        Err(LeafWriteError::Exists)
    );
    let mut right = empty_fixed_leaf(256);
    let split_index = split_fixed_leaf(&mut leaf, &mut right, 16, 0).unwrap();
    assert_eq!(split_index, 3);
    let shape = KeyShape::Fixed(16);
    let collect = |bytes: &[u8]| -> Vec<Vec<u8>> {
        let d = FieldLeaf::new(bytes, shape, 0).unwrap();
        (0..d.key_count())
            .map(|i| d.key(i).unwrap().to_vec())
            .collect()
    };
    let mut keys = collect(&leaf);
    keys.extend(collect(&right));
    let expected: Vec<Vec<u8>> = (0..6i64).map(|i| fixed_idx_key(i * 10, 1000 + i)).collect();
    assert_eq!(keys, expected);

    delete_fixed_key(&mut leaf, 16, 0, order, &fixed_idx_key(10, 1001)).unwrap();
    assert_eq!(
        delete_fixed_key(&mut leaf, 16, 0, order, &fixed_idx_key(10, 1001)),
        Err(LeafWriteError::NotFound)
    );

    // Interior: build, insert middle, split.
    let mut interior = vec![0u8; 256];
    build_fixed_interior(
        &mut interior,
        16,
        &[(fixed_idx_key(0, 0), 10), (fixed_idx_key(30, 0), 11)],
    )
    .unwrap();
    insert_fixed_interior_entry(&mut interior, 16, 1, &fixed_idx_key(10, 0), 12).unwrap();
    let decoded = FieldInterior::new(&interior, shape).unwrap();
    assert_eq!(decoded.key_count(), 3);
    assert_eq!(decoded.key(1).unwrap(), fixed_idx_key(10, 0).as_slice());
    assert_eq!(decoded.child(1).unwrap(), 12);
    insert_fixed_interior_entry(&mut interior, 16, 3, &fixed_idx_key(40, 0), 13).unwrap();
    insert_fixed_interior_entry(&mut interior, 16, 4, &fixed_idx_key(50, 0), 14).unwrap();

    let mut right_interior = vec![0u8; 256];
    right_interior[0] = 5;
    let split_index = split_fixed_interior(&mut interior, &mut right_interior, 16).unwrap();
    assert_eq!(split_index, 2);
    let collect_i = |bytes: &[u8]| -> Vec<(Vec<u8>, i32)> {
        let d = FieldInterior::new(bytes, shape).unwrap();
        (0..d.key_count())
            .map(|i| (d.key(i).unwrap().to_vec(), d.child(i).unwrap()))
            .collect()
    };
    let mut entries = collect_i(&interior);
    entries.extend(collect_i(&right_interior));
    assert_eq!(
        entries,
        vec![
            (fixed_idx_key(0, 0), 10),
            (fixed_idx_key(10, 0), 12),
            (fixed_idx_key(30, 0), 11),
            (fixed_idx_key(40, 0), 13),
            (fixed_idx_key(50, 0), 14),
        ]
    );
}
