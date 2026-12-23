//! The G1 direct-write seam (D015/D016/D017/D018): the kernel raises and
//! persists a table's high-water mark (master-record column 7) on every row it
//! writes, while the Java `TableRecord` mirror is raised only by
//! `Table.putRecord`. A direct write (A13 `File Bytes` / `Address Map`, and the
//! structure commit) therefore leaves the mirror behind, and the next
//! `MasterTable.flush()` writes the stale value back. On reopen
//! `gn_table_bind_master` loads that stale mark, `gn_table_alloc_key` names a
//! key an existing row already owns, and the kernel's `put` is
//! insert-or-replace - so the row is silently replaced.
//!
//! These cases pin the *kernel* half of that chain, because the fix lives in
//! the shell (`Table.syncMaxKeyFromNative` after each direct write). They do
//! not fail on the unfixed shell: they are the contract the shell must satisfy,
//! namely (a) `gn_table_key_state` reports the mark the master record holds, so
//! a stale flush lowers it and the shell has to adopt the kernel's value before
//! saving, (b) a structure commit given an occupied fresh key replaces the row
//! instead of refusing it, and (c) `gn_fb_append_row` refuses the same
//! collision with `GN_E_DUPLICATE_KEY` instead of replacing.
//!
//! Shape mirrors `subs_key_stale_mark_no_jvm.rs`: a real persisted master table,
//! a flush that writes the stale mark back, a close/reopen at the roots the
//! master names, then the write that collides.

#![allow(unused_unsafe)]

use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_open};
use ghidra_native::db::ffi_table::{
    gn_table_alloc_key, gn_table_bind_master, gn_table_close, gn_table_get, gn_table_get_shape,
    gn_table_has, gn_table_key_state, gn_table_open, gn_table_put, GnKeyState, GnTableShape,
};
use ghidra_native::db::file_bytes_row::{gn_fb_append_row, GnFileBytesRowV0};
use ghidra_native::db::mem_struct::{
    gn_mem_struct_commit_roots, gn_mem_struct_plan, GnMemStructOp, GnMemStructPlanRequest,
    GnMemStructResult,
};
use ghidra_native::db::row_codec_memory::{
    gn_mem_encode_block_row_v3, gn_mem_encode_sub_row_v3, GnMemBlockRowV3, GnMemSubRowV3,
};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_E_DUPLICATE_KEY: i32 = -12;

const MASTER_FIELDS: [u8; 9] = [4, 2, 2, 0, 5, 4, 2, 3, 2];
const BLOCK_FIELDS: [u8; 7] = [4, 4, 4, 0, 3, 3, 2];
const SUB_FIELDS: [u8; 6] = [3, 0, 3, 3, 2, 3];
/// The real V0 `File Bytes` schema: String, Long, Long, Binary, Binary.
const FILE_BYTES_FIELDS: [u8; 5] = [4, 3, 3, 5, 5];

const BLOCKS_TABLE_NUM: i64 = 2;
const SUBS_TABLE_NUM: i64 = 3;
const FILE_BYTES_TABLE_NUM: i64 = 5;

const OP_SPLIT: u32 = 1;
const UNINITIALIZED: u8 = 3;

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
    assert_eq!(len, 37, "a V3 sub row body is 37 bytes");
    out.truncate(len as usize);
    out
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

/// @return `(rc, root, inserted)` for one raw put.
fn try_put_row(table: u64, key: i64, body: &[u8]) -> (i32, i32, u8) {
    let mut root = -1i32;
    let mut inserted = 9u8;
    let rc = unsafe {
        gn_table_put(
            table,
            key,
            body.as_ptr(),
            body.len() as i32,
            &mut root,
            &mut inserted,
        )
    };
    (rc, root, inserted)
}

fn put_master(master: u64, table_num: i64, max_key: i64) -> i32 {
    put_row(master, table_num, &master_body(max_key))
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

fn key_state(table: u64) -> (i64, i64) {
    let mut state = GnKeyState::default();
    assert_eq!(
        gn_table_key_state(table, &mut state),
        GN_OK,
        "key state: {}",
        last_error()
    );
    (state.max_key, state.next_key)
}

fn alloc_key(table: u64) -> i64 {
    let mut key = 0i64;
    assert_eq!(
        gn_table_alloc_key(table, &mut key),
        GN_OK,
        "alloc key: {}",
        last_error()
    );
    key
}

fn is_occupied(table: u64, key: i64) -> bool {
    let mut found = 9u8;
    assert_eq!(
        gn_table_has(table, key, &mut found),
        GN_OK,
        "has {key}: {}",
        last_error()
    );
    found == 1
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

struct Tables {
    bm: u64,
    blocks: u64,
    subs: u64,
    master: u64,
}

impl Drop for Tables {
    fn drop(&mut self) {
        unsafe {
            assert_eq!(gn_table_close(self.subs), GN_OK);
            assert_eq!(gn_table_close(self.blocks), GN_OK);
            assert_eq!(gn_table_close(self.master), GN_OK);
            gn_bmgr_close(self.bm);
        }
    }
}

/// The row the first (kernel-written) split left at block key 8. Its name is
/// deliberately distinct from the second split's `BASE_1.split`, so a replace
/// is visible in the body.
fn first_split_block() -> GnMemBlockRowV3 {
    block_row("DUP", 0x2100, 0x10)
}

/// Seed `Memory Blocks` keys 0..7 and `Sub Memory Blocks` keys 0..7 (one
/// uninitialized sub row per block), let the kernel write the first split at
/// keys 8/8 (which raises and persists column 7), then emulate the Java
/// `MasterTable.flush()` writing `flush_blocks` / `flush_subs` back, and reopen
/// both tables bound to that master.
fn build(flush_blocks: i64, flush_subs: i64) -> Tables {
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
    // The mark the shell holds before the structure work: the highest seeded key.
    put_master(master, BLOCKS_TABLE_NUM, 7);
    let master_root = put_master(master, SUBS_TABLE_NUM, 7);

    let blocks = reopen(bm, -1, &BLOCK_FIELDS, master_root, BLOCKS_TABLE_NUM);
    let subs = reopen(bm, -1, &SUB_FIELDS, master_root, SUBS_TABLE_NUM);

    put_row(blocks, 0, &encode_block(&block_row("Header", 0x1000, 0x20)));
    put_row(subs, 0, &encode_sub(&sub_row(0, 0x20, 0)));
    for i in 1..8i64 {
        put_row(
            blocks,
            i,
            &encode_block(&block_row(&format!("BASE_{i}"), 0x2000 + i * 0x40, 0x10)),
        );
        put_row(subs, i, &encode_sub(&sub_row(i, 0x10, 0)));
    }
    assert_eq!(record_count(blocks), 8, "0..7 block rows are seeded");
    assert_eq!(record_count(subs), 8, "0..7 sub rows are seeded");

    // The first structure write: the kernel allocates 8/8, writes both rows and
    // persists the raised mark into column 7.
    let blocks_root = put_row(blocks, 8, &encode_block(&first_split_block()));
    let subs_root = put_row(subs, 8, &encode_sub(&sub_row(8, 0x10, 0)));
    assert_eq!(
        key_state(blocks),
        (8, 9),
        "the kernel raised the block mark"
    );
    assert_eq!(key_state(subs), (8, 9), "the kernel raised the sub mark");

    // The save-time flush: the shell's TableRecord is dirty (its root moved) and
    // every column is written back, `maxKey` included.
    put_master(master, BLOCKS_TABLE_NUM, flush_blocks);
    let flushed_master_root = put_master(master, SUBS_TABLE_NUM, flush_subs);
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
        master,
    }
}

/// Plan and commit one SPLIT of block 1 at offset 8 under the caller's fresh
/// keys, exactly the way `MemoryMapDBBase.runStructure` does it (`main` and
/// `other` are NULL - the kernel re-reads both blocks from the tables).
fn split_block_one(tables: &Tables, block_key: i64, sub_key: i64) -> (i32, i32, [i64; 2]) {
    let op = GnMemStructOp {
        kind: OP_SPLIT,
        block_id: 1,
        other_block_id: -1,
        _pad: 0,
        split_offset: 8,
        initial_value: 0,
        space_flags: 0,
        _pad2: [0; 6],
    };
    let block_keys = [block_key];
    let sub_keys = [sub_key];
    let request = GnMemStructPlanRequest {
        op,
        blocks_table: tables.blocks,
        subs_table: tables.subs,
        main: std::ptr::null(),
        other: std::ptr::null(),
        block_keys: block_keys.as_ptr(),
        block_key_count: block_keys.len() as i32,
        sub_key_count: sub_keys.len() as i32,
        sub_keys: sub_keys.as_ptr(),
        gbyte: 0,
    };
    let mut result = GnMemStructResult {
        plan: u64::MAX,
        mutations: std::ptr::null(),
        events: std::ptr::null(),
        mutation_count: u32::MAX,
        event_count: u32::MAX,
        mirror_action: 0xff,
        rebuild: 0xff,
        state: 0xff,
        _pad: [0xff; 5],
        new_block_id: -99,
        needed_keys: u32::MAX,
    };
    let rc = unsafe { gn_mem_struct_plan(tables.bm, &request, &mut result) };
    if rc != GN_OK {
        return (rc, -99, [-1; 2]);
    }
    assert_eq!(result.needed_keys, 2, "one block key and one sub key");
    let mut new_block = -99i32;
    let mut roots = [-1i64; 2];
    let rc = unsafe {
        gn_mem_struct_commit_roots(tables.bm, result.plan, &mut new_block, roots.as_mut_ptr())
    };
    (rc, new_block, roots)
}

/// D018, kernel half: a stale block/sub mark makes the next structure key name
/// a live row, and the commit silently replaces it.
#[test]
fn stale_marks_make_the_next_structure_write_replace_rows() {
    // The flush wrote the pre-split marks back (7/7) although rows 8/8 exist.
    let tables = build(7, 7);
    assert_eq!(
        key_state(tables.blocks),
        (7, 8),
        "the reopened table reports the stale persisted mark"
    );
    assert_eq!(key_state(tables.subs), (7, 8));

    let stale_block_key = alloc_key(tables.blocks);
    let stale_sub_key = alloc_key(tables.subs);
    assert_eq!((stale_block_key, stale_sub_key), (8, 8));
    assert!(
        is_occupied(tables.blocks, stale_block_key),
        "the key getKey() hands out already owns a block row"
    );
    assert!(
        is_occupied(tables.subs, stale_sub_key),
        "the key getKey() hands out already owns a sub row"
    );
    let displaced_block = read_body(tables.blocks, 8).expect("the first split wrote block 8");
    let displaced_sub = read_body(tables.subs, 8).expect("the first split wrote sub 8");

    let (rc, new_block, _roots) = split_block_one(&tables, stale_block_key, stale_sub_key);
    assert_eq!(
        rc,
        GN_OK,
        "the commit does not refuse an occupied key: {}",
        last_error()
    );
    assert_eq!(new_block, 8);

    // The second split's fresh half landed on the first split's key: the row
    // count did not grow and the old row is gone.
    assert_eq!(record_count(tables.blocks), 9, "0..8, not 0..9");
    assert_eq!(record_count(tables.subs), 9);
    let overwritten = read_body(tables.blocks, 8).expect("key 8 is still populated");
    assert_ne!(
        overwritten, displaced_block,
        "the row key 8 named was replaced, not appended to"
    );
    assert_eq!(
        overwritten,
        encode_block(&block_row("BASE_1.split", 0x2048, 8)),
        "the displaced row now carries the second split's half"
    );
    assert_ne!(
        read_body(tables.subs, 8).as_deref(),
        Some(displaced_sub.as_slice()),
        "the displaced sub row was replaced too"
    );
    assert_eq!(
        read_body(tables.subs, 8),
        Some(encode_sub(&sub_row(8, 8, 0)))
    );

    // The replace raised the kernel mark, which is exactly the value the shell
    // has to adopt before `MasterTable.flush()` runs.
    assert_eq!(key_state(tables.blocks), (8, 9));
}

/// Control: the same workload with the mark the kernel itself persisted still
/// appends - both fresh halves land above the existing rows.
#[test]
fn intact_marks_make_the_next_structure_write_append() {
    let tables = build(8, 8);
    assert_eq!(key_state(tables.blocks), (8, 9));
    assert_eq!(key_state(tables.subs), (8, 9));

    let block_key = alloc_key(tables.blocks);
    let sub_key = alloc_key(tables.subs);
    assert_eq!((block_key, sub_key), (9, 9));
    assert!(!is_occupied(tables.blocks, block_key));
    assert!(!is_occupied(tables.subs, sub_key));
    let intact_block = read_body(tables.blocks, 8);
    let intact_sub = read_body(tables.subs, 8);

    let (rc, new_block, _roots) = split_block_one(&tables, block_key, sub_key);
    assert_eq!(rc, GN_OK, "commit: {}", last_error());
    assert_eq!(new_block, 9);

    assert_eq!(
        record_count(tables.blocks),
        10,
        "0..9, both halves are present"
    );
    assert_eq!(record_count(tables.subs), 10);
    assert_eq!(
        read_body(tables.blocks, 8),
        intact_block,
        "the first split's row must survive"
    );
    assert_eq!(read_body(tables.subs, 8), intact_sub);
    assert_eq!(
        read_body(tables.blocks, 9),
        Some(encode_block(&block_row("BASE_1.split", 0x2048, 8)))
    );
}

/* ==================== D016: File Bytes ==================== */

fn push_int_array(body: &mut Vec<u8>, ids: &[i32]) {
    body.extend_from_slice(&((2 + 4 * ids.len()) as i32).to_be_bytes());
    body.push(4);
    body.push(0);
    for id in ids {
        body.extend_from_slice(&id.to_be_bytes());
    }
}

/// The five-column body `FileBytesAdapterV0`/`gn_fb_append_row` store.
fn file_bytes_body(name: &[u8], offset: i64, size: i64, chain: &[i32], layered: &[i32]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&(name.len() as i32).to_be_bytes());
    body.extend_from_slice(name);
    body.extend_from_slice(&offset.to_be_bytes());
    body.extend_from_slice(&size.to_be_bytes());
    push_int_array(&mut body, chain);
    push_int_array(&mut body, layered);
    body
}

fn append_file_bytes(
    table: u64,
    name: &[u8],
    offset: i64,
    size: i64,
    chain: &[i32],
    layered: &[i32],
) -> (i32, i64, u8, i64) {
    let row = GnFileBytesRowV0 {
        filename_utf8: name.as_ptr(),
        filename_len: name.len() as i32,
        offset,
        size,
        chain_ids: chain.as_ptr(),
        chain_count: chain.len() as i32,
        layered_ids: layered.as_ptr(),
        layered_count: layered.len() as i32,
    };
    let mut key = -1i64;
    let mut inserted = 9u8;
    let mut root = -9i64;
    let rc = gn_fb_append_row(table, &row, &mut key, &mut inserted, &mut root);
    (rc, key, inserted, root)
}

/// D016, kernel half: after a stale flush the create's peek names the live row.
/// `gn_fb_append_row` refuses it with -12 (never a replace); the Java row writer
/// the same key would feed is `gn_table_put`, which replaces silently.
#[test]
fn file_bytes_create_after_a_stale_mark_refuses_but_raw_put_replaces() {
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
    // A fresh table: the mark sits below every key, so the first create's put
    // raises and persists it.
    let master_root = put_master(master, FILE_BYTES_TABLE_NUM, -1);

    let file_bytes = reopen(
        bm,
        -1,
        &FILE_BYTES_FIELDS,
        master_root,
        FILE_BYTES_TABLE_NUM,
    );
    let (rc, key, inserted, root) = append_file_bytes(file_bytes, b"a.bin", 0, 16, &[3], &[4]);
    assert_eq!(rc, GN_OK, "first create: {}", last_error());
    assert_eq!((key, inserted), (0, 1));
    assert!(root >= 0, "a successful create publishes a root");
    assert_eq!(key_state(file_bytes), (0, 1));
    let file_bytes_root = root as i32;
    let stored_a = read_body(file_bytes, 0).expect("the create wrote row 0");

    // The flush writes the pre-create mark back.
    let flushed_master_root = put_master(master, FILE_BYTES_TABLE_NUM, i64::MIN);
    assert_eq!(flushed_master_root, master_root);
    unsafe {
        assert_eq!(gn_table_close(file_bytes), GN_OK);
    }
    let file_bytes = reopen(
        bm,
        file_bytes_root,
        &FILE_BYTES_FIELDS,
        flushed_master_root,
        FILE_BYTES_TABLE_NUM,
    );
    assert_eq!(
        key_state(file_bytes),
        (i64::MIN, 0),
        "the reopen loads the stale column 7"
    );
    assert!(is_occupied(file_bytes, 0), "row 0 survived the reopen");

    // A13 on: the atomic peek-and-put refuses the collision.
    let (rc, refused_key, refused_inserted, _) =
        append_file_bytes(file_bytes, b"b.bin", 16, 16, &[5], &[6]);
    assert_eq!(
        rc,
        GN_E_DUPLICATE_KEY,
        "the create must refuse: {}",
        last_error()
    );
    assert_eq!((refused_key, refused_inserted), (0, 0));
    assert_eq!(record_count(file_bytes), 1, "the refusal wrote nothing");
    assert_eq!(
        read_body(file_bytes, 0).as_deref(),
        Some(stored_a.as_slice()),
        "the refused create left row 0 byte for byte"
    );

    // A13 off: the shell's `Table.getKey()` + `putRecord` pair reaches
    // `gn_table_put` with the same key, and that insert-or-replace overwrites.
    let body_b = file_bytes_body(b"b.bin", 16, 16, &[5], &[6]);
    let (rc, _root, inserted) = try_put_row(file_bytes, 0, &body_b);
    assert_eq!(rc, GN_OK, "the raw put does not refuse: {}", last_error());
    assert_eq!(inserted, 0, "the put replaced the existing row");
    assert_eq!(record_count(file_bytes), 1, "the replace did not add a row");
    assert_eq!(
        read_body(file_bytes, 0).as_deref(),
        Some(body_b.as_slice()),
        "row 0 now carries the second create's columns"
    );
    assert_eq!(
        key_state(file_bytes),
        (0, 1),
        "the replace raised the mark; the shell must adopt it before flushing"
    );

    unsafe {
        assert_eq!(gn_table_close(file_bytes), GN_OK);
        assert_eq!(gn_table_close(master), GN_OK);
        gn_bmgr_close(bm);
    }
}
