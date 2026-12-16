#![allow(unused_unsafe)]
use super::*;

// ---- C4: 1:1 byte-mapped split through the overlay encoder ----

#[test]
fn c4_one_to_one_byte_mapped_split_advances_the_tail_encoded_address() {
    let fx = Fixture::new();
    let block = Blk::new(140, "M", 0x7000, 24)
        .with_sub(540, sub_row(140, BYTE_MAPPED, 8, 0, 0, 0x9000))
        .with_sub(541, sub_row(140, BYTE_MAPPED, 8, 8, 0, 0x9010))
        .with_sub(542, sub_row(140, BYTE_MAPPED, 8, 16, 0, 0x9020));
    fx.write_block(&block);

    let new_block_key = fx.alloc_block_key();
    let new_sub_key = fx.alloc_sub_key();
    let mut o = op(OP_SPLIT, 140);
    o.split_offset = 12;
    let (rc, result) = plan_op(&fx, o, &block, None, &[new_block_key], &[new_sub_key], 0);
    assert_eq!(
        rc,
        GN_OK,
        "a 1:1 byte-mapped split must be accepted: {}",
        last_error()
    );
    assert_eq!(result.needed_keys, 2, "one block key and one sub key");

    let (rc, new_block) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, new_block_key as i32);

    // The head of the seam row keeps its scheme and its encoded address.
    let head = fx.sub_row(541);
    assert_eq!(
        (head.parent_id, head.kind, head.length, head.start_offset),
        (140, BYTE_MAPPED, 4, 8)
    );
    assert_eq!(
        (head.data1, head.data2),
        (0, 0x9010),
        "the head keeps the 1:1 scheme and its encoded address"
    );

    // The tail row is reparented, keeps the scheme, and advances its encoded
    // address by the source offset (local = 12 - 8 = 4).
    let tail = fx.sub_row(new_sub_key);
    assert_eq!(
        (tail.parent_id, tail.kind, tail.length, tail.start_offset),
        (new_block_key, BYTE_MAPPED, 4, 0)
    );
    assert_eq!(
        (tail.data1, tail.data2),
        (0, 0x9014),
        "the tail keeps the 1:1 scheme and advances its encoded address"
    );

    // The row before the seam is untouched; the row after it keeps its
    // encoded address and only moves.
    let first = fx.sub_row(540);
    assert_eq!(
        (
            first.parent_id,
            first.length,
            first.start_offset,
            first.data1,
            first.data2
        ),
        (140, 8, 0, 0, 0x9000)
    );
    let moved = fx.sub_row(542);
    assert_eq!(
        (
            moved.parent_id,
            moved.length,
            moved.start_offset,
            moved.data1,
            moved.data2
        ),
        (new_block_key, 8, 4, 0, 0x9020),
        "a moved row keeps its encoded address"
    );
}

#[test]
fn c4_non_one_to_one_and_bit_mapped_splits_still_refuse() {
    let fx = Fixture::new();
    let bit_block =
        Blk::new(141, "N", 0x7100, 8).with_sub(543, sub_row(141, BIT_MAPPED, 8, 0, 1, 0x7100));
    let non_1_1_block =
        Blk::new(142, "O", 0x7200, 8).with_sub(544, sub_row(142, BYTE_MAPPED, 8, 0, 130, 0x7200));
    fx.write_block(&bit_block);
    fx.write_block(&non_1_1_block);

    let new_block_key = fx.alloc_block_key();
    let new_sub_key = fx.alloc_sub_key();

    let mut o = op(OP_SPLIT, 141);
    o.split_offset = 4;
    let (rc, result) = plan_op(
        &fx,
        o,
        &bit_block,
        None,
        &[new_block_key],
        &[new_sub_key],
        0,
    );
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert_eq!(result.plan, u64::MAX, "no plan handle on failure");
    assert!(last_error().contains("bit-mapped"), "{}", last_error());

    // 130 is the 1:2 scheme (m=1, s=2): still not one-to-one.
    let mut o = op(OP_SPLIT, 142);
    o.split_offset = 4;
    let (rc, result) = plan_op(
        &fx,
        o,
        &non_1_1_block,
        None,
        &[new_block_key],
        &[new_sub_key],
        0,
    );
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert_eq!(result.plan, u64::MAX, "no plan handle on failure");
    assert!(
        last_error().contains("byte-mapped block with 130"),
        "{}",
        last_error()
    );
}

// ---- C5b: mapped sub-block plan (`gn_mem_sub_block_plan_mapped`, OQ-3) ----

const SENTINEL_SPEC: GnMemSubBlockSpec = GnMemSubBlockSpec {
    parent_id: -99,
    kind: 0xff,
    length: -1,
    start_offset: -1,
    data1: -1,
    data2: -1,
};

/// Drive the sub-block plan (legacy or mapped variant) over a 4-slot buffer.
fn plan_specs(
    mapped: bool,
    total_len: i64,
    max: i64,
    kind: u8,
    data1: i32,
    data2_base: i64,
) -> (i32, i32, Vec<GnMemSubBlockSpec>) {
    let mut specs = [SENTINEL_SPEC; 4];
    let mut count = -77i32;
    let rc = unsafe {
        if mapped {
            gn_mem_sub_block_plan_mapped(
                total_len,
                max,
                kind,
                data1,
                data2_base,
                specs.as_mut_ptr(),
                specs.len() as i32,
                &mut count,
            )
        } else {
            gn_mem_sub_block_plan(
                total_len,
                max,
                kind,
                data1,
                data2_base,
                specs.as_mut_ptr(),
                specs.len() as i32,
                &mut count,
            )
        }
    };
    let n = if rc == GN_OK { count as usize } else { 0 };
    (rc, count, specs[..n].to_vec())
}

#[test]
fn c5b_mapped_plan_byte_mapped_one_to_one_advances_data2_through_the_c4_encoder() {
    // 14 bytes in 4-byte pieces: three full segments and a 2-byte tail.
    let (rc, count, specs) = plan_specs(true, 14, 4, BYTE_MAPPED, 0, 0x9000);
    assert_eq!(rc, GN_OK, "1:1 byte-mapped plan: {}", last_error());
    assert_eq!(count, 4);
    let lengths = [4i64, 4, 4, 2];
    let mut offset = 0i64;
    for (index, spec) in specs.iter().enumerate() {
        // The advance must be exactly the C4 encoder's result, not a second
        // copy of the arithmetic (M-DEC-6).
        let tail = encode_overlay_split_tail(BYTE_MAPPED, 0, 0x9000, offset)
            .expect("a 1:1 byte-mapped tail has an encoding");
        assert_eq!(tail.scheme, 0);
        assert_eq!(
            spec.data2, tail.encoded_address,
            "segment {index} must carry the C4 encoder's encoded address"
        );
        assert_eq!(spec.data2, 0x9000 + offset);
        assert_eq!(
            (
                spec.parent_id,
                spec.kind,
                spec.length,
                spec.start_offset,
                spec.data1
            ),
            (0, BYTE_MAPPED, lengths[index], offset, 0)
        );
        offset += lengths[index];
    }
    assert_eq!(offset, 14, "all segments covered");
}

#[test]
fn c5b_mapped_plan_passes_data1_through_unchanged() {
    // 129 is the non-canonical but valid 1:1 scheme (m=1, s=1): the plan must
    // advance data2 and leave every segment's data1 exactly as supplied.
    let (rc, count, specs) = plan_specs(true, 8, 4, BYTE_MAPPED, 129, 0xA000);
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!(count, 2);
    for (index, spec) in specs.iter().enumerate() {
        assert_eq!(spec.data1, 129, "data1 is passed through");
        assert_eq!(spec.data2, 0xA000 + index as i64 * 4);
    }
}

#[test]
fn c5b_mapped_plan_bit_mapped_advances_data2_by_offset_over_8() {
    let (rc, count, specs) = plan_specs(true, 24, 8, BIT_MAPPED, 0, 0x7100);
    assert_eq!(rc, GN_OK, "bit-mapped plan: {}", last_error());
    assert_eq!(count, 3);
    for (index, spec) in specs.iter().enumerate() {
        assert_eq!(spec.data1, 0, "the bit-mapped data1 (scheme) stays 0");
        assert_eq!(
            (spec.kind, spec.length, spec.start_offset),
            (BIT_MAPPED, 8, index as i64 * 8)
        );
        assert_eq!(spec.data2, 0x7100 + index as i64, "offset/8 per segment");
    }

    // Boundaries that are not a multiple of 8: integer division, floor.
    let (rc, count, specs) = plan_specs(true, 12, 4, BIT_MAPPED, 0, 0x7200);
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!(count, 3);
    assert_eq!(
        specs.iter().map(|s| s.data2).collect::<Vec<_>>(),
        vec![0x7200, 0x7200, 0x7201],
        "4/8 and 8/8 floor to 0 and 1"
    );
}

#[test]
fn c5b_mapped_plan_byte_mapped_bad_scheme_is_minus_22_only_in_the_new_export() {
    // 130 is the 1:2 scheme; 1 decodes to m=0 (invalid). Neither is 1:1.
    for scheme in [130i32, 1] {
        let (rc, count, specs) = plan_specs(true, 8, 4, BYTE_MAPPED, scheme, 0x9000);
        assert_eq!(
            rc, GN_MEM_MAPPED_BAD_SCHEME,
            "scheme {scheme} in the mapped plan must be -22"
        );
        assert_eq!(count, 0, "no count is published on a bad scheme");
        assert!(specs.is_empty());
        assert!(
            last_error().to_lowercase().contains("scheme"),
            "the failure explains the scheme: {}",
            last_error()
        );

        // The legacy plan is unchanged: -0 with the constant data2, no scheme
        // validation (its -2 refusals live in Plan::split, not here).
        let (rc, count, specs) = plan_specs(false, 8, 4, BYTE_MAPPED, scheme, 0x9000);
        assert_eq!(rc, GN_OK, "legacy plan stays unchanged: {}", last_error());
        assert_eq!(count, 2);
        assert_eq!(
            specs.iter().map(|s| (s.data1, s.data2)).collect::<Vec<_>>(),
            vec![(scheme, 0x9000), (scheme, 0x9000)],
            "legacy data2 stays constant at the base"
        );
    }
}

#[test]
fn c5b_mapped_plan_file_bytes_and_buffer_keep_the_legacy_constant_data2() {
    for (kind, base) in [(FILE_BYTES, 0x5000i64), (BUFFER, 0x6000i64)] {
        let (rc, count, mapped) = plan_specs(true, 12, 4, kind, 0, base);
        assert_eq!(rc, GN_OK, "kind {kind}: {}", last_error());
        assert_eq!(count, 3);
        let (rc, old_count, legacy) = plan_specs(false, 12, 4, kind, 0, base);
        assert_eq!(rc, GN_OK, "legacy kind {kind}: {}", last_error());
        assert_eq!(old_count, count);
        assert_eq!(
            mapped, legacy,
            "kind {kind}: the mapped plan must keep the legacy constant data2"
        );
        let expected = if kind == BUFFER { 0 } else { base };
        assert_eq!(
            mapped.iter().map(|s| s.data2).collect::<Vec<_>>(),
            vec![expected, expected, expected]
        );
    }
}

// ---- C5b: to_uninitialized mapped message (OQ-2) ----

#[test]
fn c5b_to_uninitialized_mapped_refuses_with_the_oracle_message() {
    let fx = Fixture::new();
    let bit_block =
        Blk::new(150, "BM", 0x8000, 8).with_sub(550, sub_row(150, BIT_MAPPED, 8, 0, 0, 0x8000));
    let byte_block =
        Blk::new(151, "BY", 0x8100, 8).with_sub(551, sub_row(151, BYTE_MAPPED, 8, 0, 0, 0x8100));
    fx.write_block(&bit_block);
    fx.write_block(&byte_block);

    for (block, id) in [(&bit_block, 150i32), (&byte_block, 151)] {
        // convertToUninitialized on a mapped block: the oracle's first check
        // fails because a mapped block is not initialized.
        let (rc, result) = plan_op(&fx, op(OP_TO_UNINIT, id), block, None, &[], &[], 0);
        assert_eq!(rc, GN_MEM_ILLEGAL_ARG, "mapped to-uninit stays refused");
        assert_eq!(result.plan, u64::MAX, "no plan handle on failure");
        assert_eq!(
            last_error(),
            "Only an Initialized Block may be converted to an Uninitialized Block",
            "the mapped precheck message must match the oracle"
        );

        // convertToInitialized is unchanged (already the oracle's wording).
        let (rc, result) = plan_op(&fx, op(OP_TO_INIT, id), block, None, &[], &[], 0);
        assert_eq!(rc, GN_MEM_ILLEGAL_ARG, "mapped to-init stays refused");
        assert_eq!(result.plan, u64::MAX, "no plan handle on failure");
        assert_eq!(
            last_error(),
            "Block is of a type that cannot be initialized",
            "the mapped to-init message is unchanged"
        );
    }
}
