#![allow(unused_unsafe)]
use super::*;

#[test]
fn r0_structure_abi_is_the_wire_format() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnMemStructOp>(), 32);
    assert_eq!(offset_of!(GnMemStructOp, kind), 0);
    assert_eq!(offset_of!(GnMemStructOp, block_id), 4);
    assert_eq!(offset_of!(GnMemStructOp, other_block_id), 8);
    assert_eq!(offset_of!(GnMemStructOp, split_offset), 16);
    assert_eq!(offset_of!(GnMemStructOp, initial_value), 24);
    assert_eq!(offset_of!(GnMemStructOp, space_flags), 25);

    assert_eq!(size_of::<GnMemStructMutation>(), 48);
    assert_eq!(align_of::<GnMemStructMutation>(), 8);
    assert_eq!(offset_of!(GnMemStructMutation, op), 0);
    assert_eq!(offset_of!(GnMemStructMutation, key_kind), 4);
    assert_eq!(offset_of!(GnMemStructMutation, table), 8);
    assert_eq!(offset_of!(GnMemStructMutation, block_id), 12);
    assert_eq!(offset_of!(GnMemStructMutation, chain_id), 16);
    assert_eq!(offset_of!(GnMemStructMutation, key), 24);
    assert_eq!(offset_of!(GnMemStructMutation, byte_len), 32);
    assert_eq!(offset_of!(GnMemStructMutation, fill), 40);

    assert_eq!(size_of::<GnMemStructEvent>(), 32);
    assert_eq!(align_of::<GnMemStructEvent>(), 8);
    assert_eq!(offset_of!(GnMemStructEvent, kind), 0);
    assert_eq!(offset_of!(GnMemStructEvent, block_id), 4);
    assert_eq!(offset_of!(GnMemStructEvent, other_block_id), 8);
    assert_eq!(offset_of!(GnMemStructEvent, start), 16);
    assert_eq!(offset_of!(GnMemStructEvent, length), 24);

    assert_eq!(size_of::<GnMemStructResult>(), 48);
    assert_eq!(align_of::<GnMemStructResult>(), 8);
    assert_eq!(offset_of!(GnMemStructResult, plan), 0);
    assert_eq!(offset_of!(GnMemStructResult, mutations), 8);
    assert_eq!(offset_of!(GnMemStructResult, events), 16);
    assert_eq!(offset_of!(GnMemStructResult, mutation_count), 24);
    assert_eq!(offset_of!(GnMemStructResult, event_count), 28);
    assert_eq!(offset_of!(GnMemStructResult, mirror_action), 32);
    assert_eq!(offset_of!(GnMemStructResult, rebuild), 33);
    assert_eq!(offset_of!(GnMemStructResult, state), 34);
    assert_eq!(offset_of!(GnMemStructResult, new_block_id), 40);
    assert_eq!(offset_of!(GnMemStructResult, needed_keys), 44);

    // `GnMemStructBlockReq` embeds one 72-byte block row between two i32s and
    // two pointers: 8 + 72 + 8 + 8 = 96.
    assert_eq!(size_of::<GnMemBlockRowV3>(), 72);
    assert_eq!(size_of::<GnMemStructBlockReq>(), 96);
    assert_eq!(align_of::<GnMemStructBlockReq>(), 8);
    assert_eq!(offset_of!(GnMemStructBlockReq, row), 8);
    assert_eq!(offset_of!(GnMemStructBlockReq, subs), 80);
    assert_eq!(offset_of!(GnMemStructBlockReq, sub_keys), 88);
}

// ---- R1: split in the middle of a Buffer sub-block ----

#[test]
fn r1_split_mid_buffer_makes_two_blocks_two_chains() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x11; 8]);
    let c2 = fx.chain(&[0x22; 8]);
    let block = Blk::new(100, "A", 0x1000, 16)
        .with_sub(500, sub_row(100, BUFFER, 8, 0, c1, 0))
        .with_sub(501, sub_row(100, BUFFER, 8, 8, c2, 0));
    fx.write_block(&block);
    fx.attach(
        100,
        &[
            GnMemSub {
                kind: 2,
                chain_id: c1,
                byte_len: 8,
                block_offset: 0,
                chain_base: 0,
            },
            GnMemSub {
                kind: 2,
                chain_id: c2,
                byte_len: 8,
                block_offset: 8,
                chain_base: 0,
            },
        ],
    );

    let new_block_key = fx.alloc_block_key();
    let new_sub_key = fx.alloc_sub_key();
    let mut o = op(OP_SPLIT, 100);
    o.split_offset = 4;
    let (rc, result) = plan_op(&fx, o, &block, None, &[new_block_key], &[new_sub_key], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(result.state, 0, "a plan is not committed");
    assert_eq!(result.mirror_action, MIRROR_RELOAD_BOTH);
    assert_eq!(result.rebuild, 1, "split runs initializeBlocks in Java");
    assert_eq!(result.needed_keys, 2, "one block key and one sub key");

    let muts = mutations(&result);
    assert_eq!(muts[0].op, MUT_PUT_BLOCK);
    assert_eq!(muts[0].key, 100);
    assert_eq!(
        (muts[1].op, muts[1].key_kind, muts[1].table, muts[1].key),
        (MUT_PUT_BLOCK, KEY_FRESH_BLOCK, TABLE_BLOCKS, 0),
        "the new block row is written under the caller's fresh key"
    );
    assert!(
        muts.iter()
            .any(|m| m.op == MUT_PUT_SUB && m.key == 500 && m.byte_len == 4),
        "the seam sub row is truncated: {muts:?}"
    );
    assert!(
        muts.iter()
            .any(|m| m.op == MUT_PUT_SUB && m.key_kind == KEY_FRESH_SUB && m.byte_len == 4),
        "the tail sub row gets a fresh key: {muts:?}"
    );
    assert!(
        muts.iter()
            .any(|m| m.op == MUT_PUT_SUB && m.key == 501 && m.byte_len == 8),
        "the following sub row keeps its key and length: {muts:?}"
    );

    let evs = events(&result);
    assert_eq!(evs.len(), 1);
    assert_eq!((evs[0].kind, evs[0].block_id), (EVENT_SPLIT, NEW_BLOCK));
    assert_eq!(evs[0].start, 0x1004, "the event carries the split address");

    let (rc, new_block) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, new_block_key as i32);

    // Block rows: the original keeps `offset` bytes, the new row is `.split`.
    let (_, _, start, length, segment) = fx.block_row(100);
    assert_eq!((start, length), (0x1000, 4));
    let (name, flags, start, length, new_segment) = fx.block_row(new_block_key);
    assert_eq!(name, "A.split");
    assert_eq!(flags, block.flags);
    assert_eq!((start, length), (0x1004, 12));
    assert_eq!(new_segment, segment);

    // Sub rows: seam truncated, tail reparented, following row moved.
    let head = fx.sub_row(500);
    assert_eq!(
        (head.parent_id, head.length, head.start_offset),
        (100, 4, 0)
    );
    let tail = fx.sub_row(new_sub_key);
    assert_eq!(
        (tail.parent_id, tail.length, tail.start_offset),
        (new_block_key, 4, 0)
    );
    assert_ne!(tail.data1, c1, "the tail lives in a chain of its own");
    assert_eq!(tail.kind, BUFFER);
    let moved = fx.sub_row(501);
    assert_eq!(
        (
            moved.parent_id,
            moved.length,
            moved.start_offset,
            moved.data1
        ),
        (new_block_key, 8, 4, c2)
    );

    // Images: the head chain keeps the first four bytes, the new block carries
    // the truncated tail and the moved second chain (design R13).
    assert_eq!(fx.read(100, 0, 4), Ok(vec![0x11; 4]));
    assert_eq!(fx.read(new_block_key as i32, 0, 4), Ok(vec![0x11; 4]));
    assert_eq!(fx.read(new_block_key as i32, 4, 8), Ok(vec![0x22; 8]));
    assert!(fx.opened(tail.data1), "the new chain is owned by the store");
}

// ---- R2: split exactly on a sub-block boundary ----

#[test]
fn r2_split_on_sub_boundary_only_reparents() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x33; 8]);
    let c2 = fx.chain(&[0x44; 8]);
    let block = Blk::new(110, "B", 0x2000, 16)
        .with_sub(510, sub_row(110, BUFFER, 8, 0, c1, 0))
        .with_sub(511, sub_row(110, BUFFER, 8, 8, c2, 0));
    fx.write_block(&block);

    let new_block_key = fx.alloc_block_key();
    let mut o = op(OP_SPLIT, 110);
    o.split_offset = 8;
    let (rc, result) = plan_op(&fx, o, &block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    let muts = mutations(&result);
    assert!(
        !muts.iter().any(|m| m.key_kind == KEY_FRESH_SUB),
        "a split on a boundary creates no sub row: {muts:?}"
    );
    assert_eq!(result.needed_keys, 1, "only the block key is needed");

    let (rc, new_block) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, new_block_key as i32);

    assert_eq!(fx.sub_row(510).length, 8);
    let moved = fx.sub_row(511);
    assert_eq!(
        (
            moved.parent_id,
            moved.start_offset,
            moved.length,
            moved.data1
        ),
        (new_block_key, 0, 8, c2)
    );
    assert_eq!(fx.read(110, 0, 8), Ok(vec![0x33; 8]));
    assert_eq!(fx.read(new_block_key as i32, 0, 8), Ok(vec![0x44; 8]));
}

// ---- R3: split across a Buffer seam plus a FileBytes segment ----

#[test]
fn r3_split_keeps_file_bytes_chain_and_advances_the_offset() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x55; 8]);
    let block = Blk::new(120, "C", 0x3000, 16)
        .with_sub(520, sub_row(120, BUFFER, 8, 0, c1, 0))
        .with_sub(521, sub_row(120, FILE_BYTES, 8, 8, 7, 100));
    fx.write_block(&block);

    let new_block_key = fx.alloc_block_key();
    let new_sub_key = fx.alloc_sub_key();
    let mut o = op(OP_SPLIT, 120);
    o.split_offset = 12;
    let (rc, result) = plan_op(&fx, o, &block, None, &[new_block_key], &[new_sub_key], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    let (rc, new_block) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, new_block_key as i32);

    let head = fx.sub_row(521);
    assert_eq!(
        (head.parent_id, head.length, head.start_offset),
        (120, 4, 8)
    );
    assert_eq!((head.kind, head.data1, head.data2), (FILE_BYTES, 7, 100));
    let tail = fx.sub_row(new_sub_key);
    assert_eq!(
        (tail.parent_id, tail.kind, tail.length, tail.start_offset),
        (new_block_key, FILE_BYTES, 4, 0)
    );
    assert_eq!(
        (tail.data1, tail.data2),
        (7, 104),
        "the segment keeps the fileBytes id and advances its offset"
    );

    // A FileBytes segment is not served by this path (`-12`), so the read back
    // only covers the Buffer part.
    assert_eq!(fx.read(120, 0, 8), Ok(vec![0x55; 8]));
    assert_eq!(fx.read(new_block_key as i32, 0, 0), Ok(Vec::new()));
}

// ---- R4: split failure surface ----

#[test]
fn r4_split_refusals_leave_the_tables_and_images_alone() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x66; 8]);
    let buffer_block =
        Blk::new(130, "D", 0x4000, 8).with_sub(530, sub_row(130, BUFFER, 8, 0, c1, 0));
    fx.write_block(&buffer_block);
    let bit_block =
        Blk::new(131, "E", 0x5000, 8).with_sub(531, sub_row(131, BIT_MAPPED, 8, 0, 1, 0x5000));
    fx.write_block(&bit_block);
    let byte_block =
        Blk::new(132, "F", 0x6000, 8).with_sub(532, sub_row(132, BYTE_MAPPED, 8, 0, 2, 0x6000));
    fx.write_block(&byte_block);

    let blocks_before = fx.table_keys(fx.blocks);
    let subs_before = fx.table_keys(fx.subs);

    let new_block_key = fx.alloc_block_key();
    // Split on the block start address.
    let mut o = op(OP_SPLIT, 130);
    o.split_offset = 0;
    let (rc, result) = plan_op(&fx, o, &buffer_block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert_eq!(result.plan, u64::MAX, "no plan handle on failure");
    assert!(
        last_error().contains("Split cannot be done on block start address"),
        "{}",
        last_error()
    );

    // Split outside the block.
    let mut o = op(OP_SPLIT, 130);
    o.split_offset = 8;
    let (rc, _) = plan_op(&fx, o, &buffer_block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(
        last_error().contains("Block must contain split address"),
        "{}",
        last_error()
    );

    // Bit-mapped block.
    let mut o = op(OP_SPLIT, 131);
    o.split_offset = 4;
    let (rc, _) = plan_op(&fx, o, &bit_block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(last_error().contains("bit-mapped"), "{}", last_error());

    // Byte-mapped block whose scheme is not one-to-one.
    let mut o = op(OP_SPLIT, 132);
    o.split_offset = 4;
    let (rc, _) = plan_op(&fx, o, &byte_block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(
        last_error().contains("byte-mapped block with 2"),
        "{}",
        last_error()
    );

    // OTHER overlay space (Java refuses before touching the block).
    let mut o = op(OP_SPLIT, 130);
    o.split_offset = 4;
    o.space_flags = 0x1;
    let (rc, _) = plan_op(&fx, o, &buffer_block, None, &[new_block_key], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(
        last_error().contains("OTHER overlay block"),
        "{}",
        last_error()
    );

    // No row was written and no image moved.
    assert_eq!(fx.block_row(130).3, 8, "the block row is untouched");
    assert_eq!(fx.table_keys(fx.blocks), blocks_before);
    assert_eq!(fx.table_keys(fx.subs), subs_before);
}

#[test]
fn r4b_plan_refuses_a_short_key_pool_before_writing() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x77; 8]);
    let block = Blk::new(140, "G", 0x7000, 8).with_sub(540, sub_row(140, BUFFER, 8, 0, c1, 0));
    fx.write_block(&block);

    let mut o = op(OP_SPLIT, 140);
    o.split_offset = 4;
    let (rc, result) = plan_op(&fx, o, &block, None, &[], &[], 0);
    assert_eq!(rc, GN_E_BUFFER_TOO_SMALL, "short key pool is a size retry");
    assert_eq!(result.needed_keys, 2);
    assert!(last_error().contains("key"), "{}", last_error());
    assert_eq!(fx.block_row(140).3, 8);
}

// ---- R5: join two Uninitialized blocks ----

#[test]
fn r5_join_of_two_uninitialized_blocks_merges_the_rows() {
    let fx = Fixture::new();
    let a = Blk::new(150, "H", 0x8000, 4).with_sub(550, sub_row(150, UNINITIALIZED, 4, 0, 0, 0));
    let b = Blk::new(151, "H2", 0x8004, 4).with_sub(551, sub_row(151, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&a);
    fx.write_block(&b);

    let mut o = op(OP_JOIN, 150);
    o.other_block_id = 151;
    let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(result.mirror_action, MIRROR_RELOAD_AND_DETACH_SECOND);
    assert_eq!(result.rebuild, 0, "join does not run initializeBlocks");
    assert_eq!(result.needed_keys, 0);

    let evs = events(&result);
    assert_eq!(evs.len(), 1);
    assert_eq!(
        (
            evs[0].kind,
            evs[0].block_id,
            evs[0].other_block_id,
            evs[0].start
        ),
        (EVENT_JOINED, 150, 151, 0x8004)
    );

    let (rc, new_block) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, -1, "join creates no block");

    assert_eq!(fx.block_row(150).3, 8);
    assert!(
        !fx.row_exists(fx.blocks, 151),
        "the second block row is gone"
    );
    assert!(!fx.row_exists(fx.subs, 551), "the merged sub row is gone");
    let merged = fx.sub_row(550);
    assert_eq!(
        (merged.parent_id, merged.length, merged.start_offset),
        (150, 8, 0)
    );
    assert_eq!(fx.read(150, 0, 0), Ok(Vec::new()));
    assert!(
        fx.read(151, 0, 1).is_err(),
        "the absorbed block image is detached"
    );
}

// ---- R6: Buffer join, at and over the GBYTE merge limit ----

#[test]
fn r6_buffer_join_merges_below_the_limit_and_keeps_two_rows_above_it() {
    // Below the limit: the chains append and the second row disappears.
    {
        let fx = Fixture::new();
        let c1 = fx.chain(&[0xAA; 4]);
        let c2 = fx.chain(&[0xBB; 4]);
        let a = Blk::new(160, "I", 0x9000, 4).with_sub(560, sub_row(160, BUFFER, 4, 0, c1, 0));
        let b = Blk::new(161, "J", 0x9004, 4).with_sub(561, sub_row(161, BUFFER, 4, 0, c2, 0));
        fx.write_block(&a);
        fx.write_block(&b);
        fx.attach(
            160,
            &[GnMemSub {
                kind: 2,
                chain_id: c1,
                byte_len: 4,
                block_offset: 0,
                chain_base: 0,
            }],
        );
        fx.attach(
            161,
            &[GnMemSub {
                kind: 2,
                chain_id: c2,
                byte_len: 4,
                block_offset: 0,
                chain_base: 0,
            }],
        );

        let mut o = op(OP_JOIN, 160);
        o.other_block_id = 161;
        let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
        assert_eq!(rc, GN_OK, "plan: {}", last_error());
        let (rc, _) = commit(&fx, &result);
        assert_eq!(rc, GN_OK, "commit: {}", last_error());

        assert!(
            !fx.row_exists(fx.subs, 561),
            "the second row is merged away"
        );
        let merged = fx.sub_row(560);
        assert_eq!(
            (merged.length, merged.start_offset, merged.data1),
            (8, 0, c1)
        );
        let mut want = vec![0xAA; 4];
        want.extend_from_slice(&[0xBB; 4]);
        assert_eq!(fx.read(160, 0, 8), Ok(want));
    }

    // Over the limit: `BufferSubMemoryBlock.join` refuses, both rows survive.
    {
        let fx = Fixture::new();
        let c1 = fx.chain(&[0xCC; 4]);
        let c2 = fx.chain(&[0xDD; 5]);
        let a = Blk::new(170, "K", 0xA000, 4).with_sub(570, sub_row(170, BUFFER, 4, 0, c1, 0));
        let b = Blk::new(171, "L", 0xA004, 5).with_sub(571, sub_row(171, BUFFER, 5, 0, c2, 0));
        fx.write_block(&a);
        fx.write_block(&b);

        let mut o = op(OP_JOIN, 170);
        o.other_block_id = 171;
        // A `gbyte` of 8 is below 4 + 5, so the merge is refused.
        let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 8);
        assert_eq!(rc, GN_OK, "plan: {}", last_error());
        let (rc, _) = commit(&fx, &result);
        assert_eq!(rc, GN_OK, "commit: {}", last_error());

        let first = fx.sub_row(570);
        let second = fx.sub_row(571);
        assert_eq!((first.length, first.start_offset, first.data1), (4, 0, c1));
        assert_eq!(
            (second.length, second.start_offset, second.data1),
            (5, 4, c2)
        );
        let mut want = vec![0xCC; 4];
        want.extend_from_slice(&[0xDD; 5]);
        assert_eq!(fx.read(170, 0, 9), Ok(want));
    }
}

// ---- R7: FileBytes join ----

#[test]
fn r7_file_bytes_join_merges_only_a_contiguous_same_object_pair() {
    // Same fileBytes object, contiguous -> merged.
    {
        let fx = Fixture::new();
        let a = Blk::new(180, "M", 0xB000, 4).with_sub(580, sub_row(180, FILE_BYTES, 4, 0, 7, 100));
        let b = Blk::new(181, "N", 0xB004, 4).with_sub(581, sub_row(181, FILE_BYTES, 4, 0, 7, 104));
        fx.write_block(&a);
        fx.write_block(&b);
        let mut o = op(OP_JOIN, 180);
        o.other_block_id = 181;
        let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
        assert_eq!(rc, GN_OK, "plan: {}", last_error());
        let (rc, _) = commit(&fx, &result);
        assert_eq!(rc, GN_OK, "commit: {}", last_error());
        assert!(!fx.row_exists(fx.subs, 581));
        let merged = fx.sub_row(580);
        assert_eq!(
            (merged.kind, merged.length, merged.data1, merged.data2),
            (FILE_BYTES, 8, 7, 100)
        );
    }

    // Different fileBytes object -> two rows.
    {
        let fx = Fixture::new();
        let a = Blk::new(182, "O", 0xB100, 4).with_sub(582, sub_row(182, FILE_BYTES, 4, 0, 7, 100));
        let b = Blk::new(183, "P", 0xB104, 4).with_sub(583, sub_row(183, FILE_BYTES, 4, 0, 8, 104));
        fx.write_block(&a);
        fx.write_block(&b);
        let mut o = op(OP_JOIN, 182);
        o.other_block_id = 183;
        let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
        assert_eq!(rc, GN_OK, "plan: {}", last_error());
        let (rc, _) = commit(&fx, &result);
        assert_eq!(rc, GN_OK, "commit: {}", last_error());
        assert_eq!(fx.sub_row(582).length, 4);
        assert_eq!(
            (
                fx.sub_row(583).length,
                fx.sub_row(583).start_offset,
                fx.sub_row(583).data1
            ),
            (4, 4, 8)
        );
    }

    // Same object, but the offsets are not contiguous -> two rows.
    {
        let fx = Fixture::new();
        let a = Blk::new(184, "Q", 0xB200, 4).with_sub(584, sub_row(184, FILE_BYTES, 4, 0, 7, 100));
        let b = Blk::new(185, "R", 0xB204, 4).with_sub(585, sub_row(185, FILE_BYTES, 4, 0, 7, 200));
        fx.write_block(&a);
        fx.write_block(&b);
        let mut o = op(OP_JOIN, 184);
        o.other_block_id = 185;
        let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
        assert_eq!(rc, GN_OK, "plan: {}", last_error());
        let (rc, _) = commit(&fx, &result);
        assert_eq!(rc, GN_OK, "commit: {}", last_error());
        assert_eq!(fx.sub_row(584).length, 4);
        assert_eq!(
            (fx.sub_row(585).length, fx.sub_row(585).start_offset),
            (4, 4)
        );
    }
}

// ---- R8: join failure surface ----

#[test]
fn r8_join_refusals_match_the_oracle_messages() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x88; 4]);
    let init = Blk::new(190, "S", 0xC000, 4).with_sub(590, sub_row(190, BUFFER, 4, 0, c1, 0));
    let uninit =
        Blk::new(191, "T", 0xC004, 4).with_sub(591, sub_row(191, UNINITIALIZED, 4, 0, 0, 0));
    // Same initialized state as `init`, so the contiguity check is the one
    // that fires (Java checks the mixed initialized/uninitialized pair first).
    let gap = Blk::new(192, "U", 0xC010, 4).with_sub(592, sub_row(192, BUFFER, 4, 0, c1, 0));
    let mapped =
        Blk::new(193, "V", 0xC008, 4).with_sub(593, sub_row(193, BYTE_MAPPED, 4, 0, 1, 0xC008));
    for block in [&init, &uninit, &gap, &mapped] {
        fx.write_block(block);
    }

    let mut o = op(OP_JOIN, 190);
    o.other_block_id = 191;
    let (rc, result) = plan_op(&fx, o, &init, Some(&uninit), &[], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert_eq!(result.plan, u64::MAX);
    assert!(
        last_error().contains("Both blocks must be either initialized or uninitialized"),
        "{}",
        last_error()
    );

    let mut o = op(OP_JOIN, 190);
    o.other_block_id = 192;
    let (rc, _) = plan_op(&fx, o, &init, Some(&gap), &[], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(
        last_error().contains("Blocks are not contiguous"),
        "{}",
        last_error()
    );

    let mut o = op(OP_JOIN, 190);
    o.other_block_id = 193;
    let (rc, _) = plan_op(&fx, o, &init, Some(&mapped), &[], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(
        last_error().contains("Cannot join mapped blocks"),
        "{}",
        last_error()
    );

    assert_eq!(fx.block_row(190).3, 4, "no row was written");
    assert_eq!(fx.block_row(191).3, 4);
}

// ---- R9: convertToInitialized ----

#[test]
fn r9_to_initialized_cuts_gbyte_segments_and_fills_them() {
    let fx = Fixture::new();
    let block =
        Blk::new(200, "W", 0xD000, 10).with_sub(600, sub_row(200, UNINITIALIZED, 10, 0, 0, 0));
    fx.write_block(&block);

    // `gn_table_alloc_key` reports the next free key without reserving it, so
    // the three fresh sub keys are taken as a run from that point.
    let base = fx.alloc_sub_key();
    let sub_keys = vec![base, base + 1, base + 2];
    let mut o = op(OP_TO_INIT, 200);
    o.initial_value = 0x5A;
    // A `gbyte` of 4 keeps the trace small; the real constant is 1 GiB.
    let (rc, result) = plan_op(&fx, o, &block, None, &[], &sub_keys, 4);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(result.mirror_action, MIRROR_RELOAD);
    assert_eq!(result.rebuild, 1);
    assert_eq!(result.needed_keys, 3);

    let muts = mutations(&result);
    assert_eq!(muts.len(), 4, "delete + three puts: {muts:?}");
    assert_eq!((muts[0].op, muts[0].key), (MUT_DELETE_SUB, 600));
    for (idx, m) in muts[1..].iter().enumerate() {
        assert_eq!((m.op, m.table), (MUT_PUT_SUB, TABLE_SUBS));
        assert_eq!(m.byte_len, [4i64, 4, 2][idx]);
        assert_eq!(m.fill, 0x5A);
    }

    let evs = events(&result);
    assert_eq!(
        evs.iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![EVENT_CHANGED, EVENT_BYTES_CHANGED]
    );
    assert_eq!(
        (evs[1].block_id, evs[1].start, evs[1].length),
        (200, 0xD000, 10)
    );

    let (rc, _) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());

    assert!(!fx.row_exists(fx.subs, 600), "the old sub row is gone");
    assert_eq!(fx.block_row(200).3, 10, "the block length is unchanged");
    let mut want = vec![0x5A; 10];
    assert_eq!(fx.read(200, 0, 10), Ok(want.clone()));
    for (idx, key) in sub_keys.iter().enumerate() {
        let row = fx.sub_row(*key);
        assert_eq!(row.kind, BUFFER);
        assert_eq!(row.start_offset, [0i64, 4, 8][idx]);
        assert_eq!(row.length, [4i64, 4, 2][idx]);
        assert!(fx.opened(row.data1), "a created chain stays openable");
    }
    want.truncate(0);
}

// ---- R10: convertToUninitialized ----

#[test]
fn r10_to_uninitialized_drops_the_rows_and_the_chain() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x99; 8]);
    let block = Blk::new(210, "X", 0xE000, 8).with_sub(610, sub_row(210, BUFFER, 8, 0, c1, 0));
    fx.write_block(&block);
    fx.attach(
        210,
        &[GnMemSub {
            kind: 2,
            chain_id: c1,
            byte_len: 8,
            block_offset: 0,
            chain_base: 0,
        }],
    );

    let new_sub_key = fx.alloc_sub_key();
    let o = op(OP_TO_UNINIT, 210);
    let (rc, result) = plan_op(&fx, o, &block, None, &[], &[new_sub_key], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(result.mirror_action, MIRROR_RELOAD);
    assert_eq!(result.rebuild, 1);
    assert_eq!(
        events(&result).iter().map(|e| e.kind).collect::<Vec<_>>(),
        vec![EVENT_CHANGED, EVENT_BYTES_CHANGED]
    );

    let (rc, _) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());

    assert!(!fx.row_exists(fx.subs, 610), "the old sub row is gone");
    let row = fx.sub_row(new_sub_key);
    assert_eq!(
        (
            row.parent_id,
            row.kind,
            row.length,
            row.start_offset,
            row.data1,
            row.data2
        ),
        (210, UNINITIALIZED, 8, 0, 0, 0)
    );
    // The kernel's storage layer serves an Uninitialized span as zeros (the
    // Java shell is the layer that throws `MemoryAccessException`, DA74), and
    // the old chain is gone with its row.
    assert_eq!(fx.read(210, 0, 1), Ok(vec![0u8]));
    assert!(!fx.opened(c1), "the old chain is released");
}

// ---- R11: removeBlock ----

#[test]
fn r11_remove_deletes_rows_chains_and_the_image() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0xAB; 4]);
    let c2 = fx.chain(&[0xCD; 4]);
    let block = Blk::new(220, "Y", 0xF000, 8)
        .with_sub(620, sub_row(220, BUFFER, 4, 0, c1, 0))
        .with_sub(621, sub_row(220, BUFFER, 4, 4, c2, 0));
    fx.write_block(&block);
    fx.attach(
        220,
        &[
            GnMemSub {
                kind: 2,
                chain_id: c1,
                byte_len: 4,
                block_offset: 0,
                chain_base: 0,
            },
            GnMemSub {
                kind: 2,
                chain_id: c2,
                byte_len: 4,
                block_offset: 4,
                chain_base: 0,
            },
        ],
    );
    assert_eq!(fx.read(220, 0, 4), Ok(vec![0xAB; 4]));

    let o = op(OP_REMOVE, 220);
    let (rc, result) = plan_op(&fx, o, &block, None, &[], &[], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(result.mirror_action, MIRROR_DETACH);
    assert_eq!(result.rebuild, 1);
    let evs = events(&result);
    assert_eq!(evs.len(), 1);
    assert_eq!(
        (evs[0].kind, evs[0].block_id, evs[0].start),
        (EVENT_REMOVED, 220, 0xF000)
    );

    let (rc, _) = commit(&fx, &result);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());

    assert!(!fx.row_exists(fx.blocks, 220));
    assert!(!fx.row_exists(fx.subs, 620));
    assert!(!fx.row_exists(fx.subs, 621));
    assert!(fx.read(220, 0, 4).is_err(), "the image is detached");
    assert!(!fx.opened(c1), "the first chain is released");
    assert!(!fx.opened(c2), "the second chain is released");
}

// ---- R12: initializeBlocks-style full rebuild from the two tables ----

#[test]
fn r12_rebuild_reloads_every_image_from_the_tables() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x01; 4]);
    let c2 = fx.chain(&[0x02; 4]);
    let first = Blk::new(230, "Z1", 0x1_0000, 8)
        .with_sub(630, sub_row(230, BUFFER, 4, 0, c1, 0))
        .with_sub(631, sub_row(230, BUFFER, 4, 4, c2, 0));
    let second =
        Blk::new(231, "Z2", 0x2_0000, 4).with_sub(632, sub_row(231, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&first);
    fx.write_block(&second);
    assert_eq!(gn_mem_detach(fx.bm, 230), GN_OK);
    assert!(fx.read(230, 0, 1).is_err(), "no image before the rebuild");

    let mut blocks = -1i32;
    assert_eq!(
        unsafe { gn_mem_rebuild_from_tables(fx.bm, fx.blocks, fx.subs, &mut blocks) },
        GN_OK,
        "rebuild: {}",
        last_error()
    );
    assert_eq!(blocks, 2, "two block rows were rebuilt");

    let mut want = vec![0x01; 4];
    want.extend_from_slice(&[0x02; 4]);
    assert_eq!(fx.read(230, 0, 8), Ok(want));
    assert_eq!(
        fx.read(231, 0, 4),
        Ok(vec![0u8; 4]),
        "the rebuilt uninitialized block serves zeros"
    );

    // A block that has no row any more is not left behind in the mirror.
    fx.delete_row(fx.blocks, 231);
    assert_eq!(gn_mem_detach(fx.bm, 231), GN_OK);
    assert_eq!(
        unsafe { gn_mem_rebuild_from_tables(fx.bm, fx.blocks, fx.subs, &mut blocks) },
        GN_OK
    );
    assert_eq!(blocks, 1);
}

// ---- R13: bytes across a seam after a structural change ----

#[test]
fn r13_reads_after_join_cross_the_old_seam_byte_for_byte() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0x10, 0x11, 0x12, 0x13]);
    let c2 = fx.chain(&[0x20, 0x21, 0x22, 0x23]);
    let a = Blk::new(240, "AA", 0x3_0000, 4).with_sub(640, sub_row(240, BUFFER, 4, 0, c1, 0));
    let b = Blk::new(241, "BB", 0x3_0004, 4).with_sub(641, sub_row(241, BUFFER, 4, 0, c2, 0));
    fx.write_block(&a);
    fx.write_block(&b);
    let mut o = op(OP_JOIN, 240);
    o.other_block_id = 241;
    let (rc, result) = plan_op(&fx, o, &a, Some(&b), &[], &[], 0);
    assert_eq!(rc, GN_OK);
    let (rc, _) = commit(&fx, &result);
    assert_eq!(rc, GN_OK);

    assert_eq!(
        fx.read(240, 0, 8),
        Ok(vec![0x10, 0x11, 0x12, 0x13, 0x20, 0x21, 0x22, 0x23])
    );
    assert_eq!(fx.read(240, 3, 3), Ok(vec![0x13, 0x20, 0x21]));
}

// ---- R14: structure must not relax the write refusals ----

#[test]
fn r14_structural_plans_never_widen_the_write_refusals() {
    let fx = Fixture::new();
    let block =
        Blk::new(250, "CC", 0x4_0000, 4).with_sub(650, sub_row(250, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&block);
    let new_sub_key = fx.alloc_sub_key();
    let mut o = op(OP_TO_INIT, 250);
    o.initial_value = 0x7E;
    let (rc, result) = plan_op(&fx, o, &block, None, &[], &[new_sub_key], 4);
    assert_eq!(rc, GN_OK);
    let (rc, _) = commit(&fx, &result);
    assert_eq!(rc, GN_OK);

    // The block is initialized now; an uninitialized block still refuses writes
    // exactly as U3 pinned it (`-12`), and a structural plan does not touch the
    // write path at all.
    let uninit =
        Blk::new(251, "DD", 0x5_0000, 4).with_sub(651, sub_row(251, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&uninit);
    fx.attach(
        251,
        &[GnMemSub {
            kind: 3,
            chain_id: -1,
            byte_len: 4,
            block_offset: 0,
            chain_base: 0,
        }],
    );
    let written =
        unsafe { ghidra_native::db::ffi_mem::gn_mem_put_into(fx.bm, 251, 0, [0u8; 4].as_ptr(), 4) };
    assert_eq!(written, -12, "an uninitialized block still refuses writes");
    assert_eq!(
        fx.read(250, 0, 4),
        Ok(vec![0x7E; 4]),
        "the converted block serves its fill value"
    );
}

// ---- abort: a plan that is never committed leaves no trace ----

#[test]
fn abort_releases_a_plan_without_writing() {
    let fx = Fixture::new();
    let c1 = fx.chain(&[0xEE; 8]);
    let block = Blk::new(260, "EE", 0x6_0000, 8).with_sub(660, sub_row(260, BUFFER, 8, 0, c1, 0));
    fx.write_block(&block);
    let new_block_key = fx.alloc_block_key();
    let new_sub_key = fx.alloc_sub_key();
    let mut o = op(OP_SPLIT, 260);
    o.split_offset = 4;
    let (rc, result) = plan_op(&fx, o, &block, None, &[new_block_key], &[new_sub_key], 0);
    assert_eq!(rc, GN_OK, "plan: {}", last_error());
    assert_eq!(unsafe { gn_mem_struct_abort(fx.bm, result.plan) }, GN_OK);
    assert_eq!(fx.block_row(260).3, 8, "nothing was written");
    assert!(!fx.row_exists(fx.blocks, new_block_key));
    assert_eq!(
        unsafe { gn_mem_struct_abort(fx.bm, result.plan) },
        -1,
        "abort is not repeatable"
    );
}

// ---- shape checks that need no operation ----

#[test]
fn plan_rejects_a_null_request_and_an_unknown_operation() {
    let fx = Fixture::new();
    let mut result = sentinel_result();
    let rc = unsafe { gn_mem_struct_plan(fx.bm, std::ptr::null(), &mut result) };
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);

    let block =
        Blk::new(270, "FF", 0x7_0000, 4).with_sub(670, sub_row(270, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&block);
    let (rc, _) = plan_op(&fx, op(99, 270), &block, None, &[], &[], 0);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    assert!(last_error().contains("operation"), "{}", last_error());

    // A block whose rows do not cover its length is a bad row set.
    let broken =
        Blk::new(271, "GG", 0x8_0000, 8).with_sub(671, sub_row(271, UNINITIALIZED, 4, 0, 0, 0));
    fx.write_block(&broken);
    let o = op(OP_TO_UNINIT, 271);
    let (rc, _) = plan_op(&fx, o, &broken, None, &[], &[], 0);
    assert_eq!(
        rc,
        GN_MEM_BAD_ROW,
        "short coverage is a bad row set: {}",
        last_error()
    );
}
