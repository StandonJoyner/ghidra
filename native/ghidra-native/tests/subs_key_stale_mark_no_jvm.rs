//! `gn_mem_struct_add_block` against a table whose persisted high-water mark
//! lags behind its rows.
//!
//! The shell mirrors the mark it persists in the table's master record (column
//! 7) inside a Java `TableRecord`; a row the kernel writes never reaches the
//! Java `putRecord` that raises it, so a save can write the stale mark back. On
//! the next open `Table.getKey()` therefore names a key an existing row already
//! owns, and because `put` is insert-or-replace the new row used to replace that
//! row: the `Sub Memory Blocks` row of the `Header` block (key 0) was the
//! victim, leaving block 0 with no sub row (`orphanBlocks=1`).
//!
//! These cases pin the kernel half: [`alloc_put_key`] must not hand a put an
//! occupied key, and the row it would have replaced must survive byte for byte.

#![allow(unused_unsafe)]

use ghidra_native::db::address_map::{DESC_FLAG_MEMORY, TYPE_RAM};
use ghidra_native::db::ffi_address_map::{
    gn_addr_map_close, gn_addr_map_encode, gn_addr_map_open, STATUS_OK,
};
use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_open};
use ghidra_native::db::ffi_mem::{gn_mem_bind_sources, GnMemSources, GN_MEM_SOURCES_SIZE};
use ghidra_native::db::ffi_table::{
    gn_table_bind_master, gn_table_close, gn_table_get, gn_table_get_shape,
    gn_table_last_key_in_range, gn_table_open, gn_table_put, GnTableShape,
};
use ghidra_native::db::mem_struct::{gn_mem_struct_add_block, GnMemAddBlockReq, GnMemAddBlockRes};
use ghidra_native::db::row_codec_memory::{
    gn_mem_encode_block_row_v3, gn_mem_encode_sub_row_v3, GnMemBlockRowV3, GnMemSubRowV3,
};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const MASTER_FIELDS: [u8; 9] = [4, 2, 2, 0, 5, 4, 2, 3, 2];
const BLOCK_FIELDS: [u8; 7] = [4, 4, 4, 0, 3, 3, 2];
const SUB_FIELDS: [u8; 6] = [3, 0, 3, 3, 2, 3];
const ADDR_MAP_FIELDS: [u8; 3] = [4, 2, 6];
const BLOCKS_TABLE_NUM: i64 = 2;
const SUBS_TABLE_NUM: i64 = 3;
const ADDR_MAP_TABLE_NUM: i64 = 4;
const UNINITIALIZED: u8 = 3;
const RAM_SPACE_ID: u32 = 3;

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}
fn be4(v: i32) -> [u8; 4] {
    (v as u32).to_be_bytes()
}

/// A master-table `TableRecord` body with `maxKey` in column 7.
fn master_body(max_key: i64) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&be4(4));
    body.extend_from_slice(b"Data");
    body.extend_from_slice(&be4(0));
    body.extend_from_slice(&(-1i32).to_be_bytes());
    body.push(3);
    body.extend_from_slice(&be4(1));
    body.push(2);
    body.extend_from_slice(&be4(5));
    body.extend_from_slice(b"Value");
    body.extend_from_slice(&(-1i32).to_be_bytes());
    body.extend_from_slice(&max_key.to_be_bytes());
    body.extend_from_slice(&be4(0));
    body
}

fn addr_map_row() -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&be4(3));
    body.extend_from_slice(b"ram");
    body.extend_from_slice(&0i32.to_be_bytes());
    body.push(0);
    body
}

/// AMAP v1 snapshot: one 64-bit unsigned RAM space (rank 0), one base at 0.
fn snapshot_blob() -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(b"AMAP");
    blob.extend_from_slice(&1u32.to_le_bytes());
    blob.extend_from_slice(&0i64.to_le_bytes());
    blob.extend_from_slice(&0i32.to_le_bytes());
    blob.extend_from_slice(&(-1i32).to_le_bytes());
    blob.extend_from_slice(&0i64.to_le_bytes());
    blob.extend_from_slice(&(-1i64).to_le_bytes());
    blob.extend_from_slice(&1u32.to_le_bytes());
    blob.extend_from_slice(&1u32.to_le_bytes());
    blob.extend_from_slice(&0i32.to_le_bytes());
    blob.extend_from_slice(&TYPE_RAM.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes());
    blob.extend_from_slice(&64i32.to_le_bytes());
    blob.extend_from_slice(&(-1i64).to_le_bytes());
    blob.extend_from_slice(&0i64.to_le_bytes());
    blob.extend_from_slice(&0i32.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes());
    blob.extend_from_slice(&0i64.to_le_bytes());
    blob
}

fn record_count(table: u64) -> i64 {
    let mut shape = GnTableShape {
        buffer_count: 0,
        size: 0,
        interior_node_count: 0,
        record_node_count: 0,
        chained_buffer_count: 0,
        record_count: 0,
    };
    assert_eq!(
        gn_table_get_shape(table, &mut shape),
        GN_OK,
        "shape: {}",
        last_error()
    );
    shape.record_count
}

fn read_body(table: u64, key: i64) -> Option<Vec<u8>> {
    let mut len = 0i32;
    let mut found = 0u8;
    let rc = unsafe { gn_table_get(table, key, std::ptr::null_mut(), 0, &mut len, &mut found) };
    if rc == -9 {
        if found == 0 {
            return None;
        }
        let mut body = vec![0u8; len.max(0) as usize];
        let mut got = len;
        let rc = unsafe { gn_table_get(table, key, body.as_mut_ptr(), got, &mut got, &mut found) };
        assert_eq!(rc, GN_OK, "get {key}: {}", last_error());
        body.truncate(got.max(0) as usize);
        return Some(body);
    }
    assert_eq!(rc, GN_OK, "probe {key}: {}", last_error());
    if found == 0 {
        None
    } else {
        Some(Vec::new())
    }
}

fn encode_block(row: &GnMemBlockRowV3) -> Vec<u8> {
    let mut out = vec![0u8; 256];
    let mut len = 0i32;
    assert_eq!(
        gn_mem_encode_block_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len),
        GN_OK
    );
    out.truncate(len as usize);
    out
}

fn encode_sub(row: &GnMemSubRowV3) -> Vec<u8> {
    let mut out = vec![0u8; 64];
    let mut len = 0i32;
    assert_eq!(
        gn_mem_encode_sub_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len),
        GN_OK
    );
    out.truncate(len as usize);
    out
}

fn sub_row(parent: i64, length: i64, offset: i64) -> GnMemSubRowV3 {
    GnMemSubRowV3 {
        parent_id: parent,
        kind: UNINITIALIZED,
        length,
        start_offset: offset,
        data1: 0,
        data2: 0,
    }
}

fn block_row(name: &str, start: i64, length: i64) -> GnMemBlockRowV3 {
    GnMemBlockRowV3 {
        name: name.as_ptr(),
        name_len: name.len() as i32,
        comments: std::ptr::null(),
        comments_len: -1,
        source: std::ptr::null(),
        source_len: -1,
        flags: 7,
        start_addr: start,
        length,
        segment: 0,
    }
}

fn parent_of(body: &[u8]) -> i64 {
    i64::from_be_bytes(
        body[0..8]
            .try_into()
            .expect("a sub row starts with its parent id"),
    )
}

fn tree_max_key(table: u64) -> i64 {
    let mut key = 0i64;
    let mut found = 0u8;
    assert_eq!(
        gn_table_last_key_in_range(table, i64::MIN, i64::MAX, &mut key, &mut found),
        GN_OK,
        "last key: {}",
        last_error()
    );
    assert_eq!(found, 1, "the table must not be empty");
    key
}

/// Every block row that has no sub row naming it, exactly the `orphanBlocks`
/// count the reopening shell computes from `Parent ID`.
fn orphan_blocks(blocks: u64, subs: u64) -> Vec<i64> {
    let mut out = Vec::new();
    for block in 0..=20i64 {
        if read_body(blocks, block).is_none() {
            continue;
        }
        let has_child = (0..=20i64).any(|key| {
            read_body(subs, key)
                .map(|body| parent_of(&body) == block)
                .unwrap_or(false)
        });
        if !has_child {
            out.push(block);
        }
    }
    out
}

struct Tables {
    bm: u64,
    blocks: u64,
    subs: u64,
    addr_map_table: u64,
    addr_map: u64,
}

impl Drop for Tables {
    fn drop(&mut self) {
        unsafe {
            gn_addr_map_close(self.addr_map);
            gn_bmgr_close(self.bm);
        }
    }
}

fn put_row(table: u64, key: i64, body: &[u8]) -> i32 {
    let mut root = -1i32;
    let mut inserted = 0u8;
    assert_eq!(
        unsafe {
            gn_table_put(
                table,
                key,
                body.as_ptr(),
                body.len() as i32,
                &mut root,
                &mut inserted,
            )
        },
        GN_OK,
        "put {key}: {}",
        last_error()
    );
    root
}

fn put_master(master: u64, table_num: i64, max_key: i64) -> i32 {
    put_row(master, table_num, &master_body(max_key))
}

fn reopen(bm: u64, root: i32, fields: &[u8], master_root: i32, table_num: i64) -> u64 {
    let mut table = 0u64;
    assert_eq!(
        gn_table_open(
            bm,
            root,
            3,
            3,
            fields.as_ptr(),
            fields.len() as i32,
            &mut table,
        ),
        GN_OK,
        "reopen {table_num} at {root}: {}",
        last_error()
    );
    assert_eq!(
        gn_table_bind_master(table, master_root, table_num),
        GN_OK,
        "bind {table_num}: {}",
        last_error()
    );
    table
}

/// Seed the shape the failing `db.2.gbf` has - a `Header` block at key 0 plus
/// base blocks 1..7, each with two sub rows (keys 1..14) - then emulate the
/// Java `MasterTable.flush` write that puts `blocks_max` / `subs_max` back into
/// the two master records.
fn build(blocks_max: i64, subs_max: i64) -> Tables {
    let mut bm = 0u64;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
        GN_OK,
        "bmgr open: {}",
        last_error()
    );
    let mut master = 0u64;
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, MASTER_FIELDS.as_ptr(), 9, &mut master),
        GN_OK,
        "master open: {}",
        last_error()
    );
    put_master(master, ADDR_MAP_TABLE_NUM, 4096);
    put_master(master, BLOCKS_TABLE_NUM, 4096);
    let master_root = put_master(master, SUBS_TABLE_NUM, 4096);

    let blocks = reopen(bm, -1, &BLOCK_FIELDS, master_root, BLOCKS_TABLE_NUM);
    let subs = reopen(bm, -1, &SUB_FIELDS, master_root, SUBS_TABLE_NUM);
    let addr_map_table = reopen(bm, -1, &ADDR_MAP_FIELDS, master_root, ADDR_MAP_TABLE_NUM);
    put_row(addr_map_table, 0, &addr_map_row());

    let blob = snapshot_blob();
    let mut addr_map = 0u64;
    assert_eq!(
        unsafe { gn_addr_map_open(blob.as_ptr(), blob.len() as u32, &mut addr_map) },
        GN_OK,
        "addr map open: {}",
        last_error()
    );
    let mut start_key = |offset: i64| -> i64 {
        let mut key = 0i64;
        let mut status = -1i32;
        assert_eq!(
            unsafe {
                gn_addr_map_encode(
                    addr_map,
                    0,
                    TYPE_RAM,
                    offset,
                    DESC_FLAG_MEMORY,
                    0,
                    1,
                    &mut key,
                    &mut status,
                )
            },
            GN_OK,
            "encode {offset:#x}: {}",
            last_error()
        );
        assert_eq!(status, STATUS_OK);
        key
    };

    let header = block_row("Header", start_key(0x1000), 0x20);
    let mut blocks_root = put_row(blocks, 0, &encode_block(&header));
    let mut subs_root = put_row(subs, 0, &encode_sub(&sub_row(0, 0x20, 0)));
    let mut next_sub = 1i64;
    for i in 1..8i64 {
        let block = block_row("BASE", start_key(0x1000 + i * 0x40), 0x20);
        blocks_root = put_row(blocks, i, &encode_block(&block));
        for half in 0..2i64 {
            subs_root = put_row(subs, next_sub, &encode_sub(&sub_row(i, 0x10, half * 0x10)));
            next_sub += 1;
        }
    }
    assert_eq!(record_count(blocks), 8, "0..7 block rows are seeded");
    assert_eq!(record_count(subs), 15, "0..14 sub rows are seeded");

    let space_ids = [RAM_SPACE_ID as i32];
    let special = [1i32, 2, 3, 4, 5, 6, 7];
    let sources = GnMemSources {
        size: GN_MEM_SOURCES_SIZE as u32,
        subs_root: -1,
        file_bytes_root: -1,
        addr_blob_len: blob.len() as i32,
        addr_blob: blob.as_ptr(),
        space_ids_len: space_ids.len() as i32,
        special_ids_len: special.len() as i32,
        space_ids: space_ids.as_ptr(),
        special_ids: special.as_ptr(),
    };
    assert_eq!(
        unsafe { gn_mem_bind_sources(bm, &sources) },
        GN_OK,
        "bind sources: {}",
        last_error()
    );

    // The save-time flush: the shell's TableRecord is dirty (the add adopted a
    // new root) and every column is written back, `maxKey` included.
    put_master(master, BLOCKS_TABLE_NUM, blocks_max);
    let flushed_master_root = put_master(master, SUBS_TABLE_NUM, subs_max);
    assert_eq!(
        flushed_master_root, master_root,
        "the master tree did not move; the binding stays valid"
    );

    unsafe {
        assert_eq!(gn_table_close(blocks), GN_OK);
        assert_eq!(gn_table_close(subs), GN_OK);
    }
    let blocks = reopen(
        bm,
        blocks_root,
        &BLOCK_FIELDS,
        flushed_master_root,
        BLOCKS_TABLE_NUM,
    );
    let subs = reopen(
        bm,
        subs_root,
        &SUB_FIELDS,
        flushed_master_root,
        SUBS_TABLE_NUM,
    );
    Tables {
        bm,
        blocks,
        subs,
        addr_map_table,
        addr_map,
    }
}

/// One add: a 0x20 uninitialized block with a single sub row, both keys left to
/// the kernel (`NativeMemoryView.addBlockNative` writes `block_key = 0` and a
/// NULL `sub_keys`).
fn add_block(t: &Tables) -> (i32, i32, i64) {
    let row = block_row(
        "scratch",
        {
            let mut key = 0i64;
            let mut status = -1i32;
            assert_eq!(
                unsafe {
                    gn_addr_map_encode(
                        t.addr_map,
                        0,
                        TYPE_RAM,
                        0xd800,
                        DESC_FLAG_MEMORY,
                        0,
                        1,
                        &mut key,
                        &mut status,
                    )
                },
                GN_OK
            );
            assert_eq!(status, STATUS_OK);
            key
        },
        0x20,
    );
    let subs = [sub_row(0, 0x20, 0)];
    let mut keys = [0i64; 1];
    let req = GnMemAddBlockReq {
        size: 88,
        sub_count: 1,
        blocks_table: t.blocks,
        subs_table: t.subs,
        addr_map_table: t.addr_map_table,
        addr_map: t.addr_map,
        row: &row,
        subs: subs.as_ptr(),
        block_key: 0,
        sub_keys: std::ptr::null(),
        sub_keys_out: keys.as_mut_ptr(),
        sub_keys_capacity: 1,
        reserved: 0,
    };
    let mut res = GnMemAddBlockRes {
        size: 32,
        block_id: -1,
        sub_count: 0,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(t.bm, &req, &mut res) };
    (rc, res.block_id, keys[0])
}

/// The defect: the saved `Sub Memory Blocks` mark is `INT64_MIN`, so the reopen
/// hands out key 0. The add must move to a fresh key and leave row 0 alone.
#[test]
fn stale_sub_mark_does_not_overwrite_row_zero() {
    let tables = build(14, i64::MIN);
    let header_before = read_body(tables.subs, 0).expect("the Header sub row is seeded");
    assert_eq!(
        parent_of(&header_before),
        0,
        "row 0 belongs to the Header block"
    );

    let (rc, block_id, sub_key) = add_block(&tables);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    assert_eq!(
        block_id, 15,
        "the block key is the intact block mark's successor"
    );
    assert_eq!(
        sub_key, 15,
        "the sub key is freshly allocated from the tree, never the occupied 0"
    );

    assert_eq!(record_count(tables.blocks), 9);
    assert_eq!(
        record_count(tables.subs),
        16,
        "the add appends, it does not replace"
    );
    assert_eq!(
        read_body(tables.subs, 0).as_deref(),
        Some(header_before.as_slice()),
        "the row key 0 named must survive byte for byte"
    );
    assert_eq!(
        read_body(tables.subs, 15),
        Some(encode_sub(&sub_row(15, 0x20, 0))),
        "the new sub row names the new block as its parent"
    );
    assert!(
        orphan_blocks(tables.blocks, tables.subs).is_empty(),
        "orphanBlocks must be 0"
    );
    assert_eq!(
        tree_max_key(tables.subs),
        15,
        "the put raised the persisted mark"
    );
}

/// Control: the same shape with the mark the kernel itself persisted.
#[test]
fn intact_sub_mark_still_allocates_the_next_key() {
    let tables = build(14, 14);
    let header_before = read_body(tables.subs, 0).expect("the Header sub row is seeded");

    let (rc, block_id, sub_key) = add_block(&tables);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    assert_eq!((block_id, sub_key), (15, 15));
    assert_eq!(record_count(tables.subs), 16);
    assert_eq!(
        read_body(tables.subs, 0).as_deref(),
        Some(header_before.as_slice())
    );
    assert!(orphan_blocks(tables.blocks, tables.subs).is_empty());
}

/// The block allocation goes through the same helper: a stale block mark must
/// not replace an existing block row either.
#[test]
fn stale_block_mark_does_not_overwrite_a_block_row() {
    let tables = build(i64::MIN, 14);
    let block_zero_before = read_body(tables.blocks, 0).expect("the Header block row is seeded");

    let (rc, block_id, sub_key) = add_block(&tables);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    assert_eq!(block_id, 8, "the block key is the tree maximum's successor");
    assert_eq!(sub_key, 15);
    assert_eq!(record_count(tables.blocks), 9);
    assert_eq!(
        read_body(tables.blocks, 0).as_deref(),
        Some(block_zero_before.as_slice()),
        "the block row key 0 named must survive byte for byte"
    );
    assert!(orphan_blocks(tables.blocks, tables.subs).is_empty());
    assert_eq!(
        tree_max_key(tables.blocks),
        8,
        "the block row landed past the tree maximum"
    );
}
