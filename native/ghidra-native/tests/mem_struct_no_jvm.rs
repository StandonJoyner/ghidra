//! T1 LS-1 U4 (A12): block-structure operations (split / join / convert /
//! remove) planned and committed through the append-only structure ABI.
//!
//! RED phase: this file is written against
//! `docs/programdb/design/t1-ls1-u4-block-structure-design.md` §4/§5 before the
//! exports exist, so the RED run records the unresolved import of
//! `gn_mem_struct_plan` / `gn_mem_struct_commit` / `gn_mem_struct_abort` /
//! `gn_mem_rebuild_from_tables` and the new structs. The GREEN phase implements
//! `db::mem_struct` and re-runs this file unchanged.
//!
//! Every case drives the *kernel* path: rows live in the U1 V3 block/sub tables,
//! chains live in the chained-buffer engine, and the structure exports only plan
//! and commit. Nothing here calls Java; the Java `MemoryMapDB` sequences quoted
//! in the design are the oracle for **what** to assert, not part of the run.
//!
//! The two tables are built exactly like `mem_row_codec_no_jvm.rs`'s fixture: a
//! master table carrying one `TableRecord` body per table number (column 7 is
//! `maxKey`), a `Memory Blocks` table bound to table number 2 and a
//! `Sub Memory Blocks` table bound to table number 3.
#![allow(unused_unsafe)]

use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_open};
use ghidra_native::db::ffi_chained::{
    gn_chained_close, gn_chained_create, gn_chained_open, gn_chained_put,
};
use ghidra_native::db::ffi_mem::{gn_mem_attach, gn_mem_detach, gn_mem_get_into, GnMemSub};
use ghidra_native::db::ffi_table::{
    gn_table_alloc_key, gn_table_bind_master, gn_table_close, gn_table_delete, gn_table_get,
    gn_table_iter_close, gn_table_iter_next_page, gn_table_iter_open, gn_table_open, gn_table_put,
};
use ghidra_native::db::mem_struct::{
    encode_overlay_split_tail, gn_mem_rebuild_from_tables, gn_mem_struct_abort,
    gn_mem_struct_commit, gn_mem_struct_plan, GnMemStructBlockReq, GnMemStructEvent,
    GnMemStructMutation, GnMemStructOp, GnMemStructPlanRequest, GnMemStructResult,
};
use ghidra_native::db::row_codec_memory::{
    gn_mem_decode_block_row_v3, gn_mem_decode_sub_row_v3, gn_mem_encode_block_row_v3,
    gn_mem_encode_sub_row_v3, gn_mem_sub_block_plan, gn_mem_sub_block_plan_mapped, GnMemBlockRowV3,
    GnMemSubBlockSpec, GnMemSubRowV3,
};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_MEM_ILLEGAL_ARG: i32 = -2;
const GN_E_BUFFER_TOO_SMALL: i32 = -9;
const GN_MEM_BAD_ROW: i32 = -14;
/// C5a mapped sub-code (RULINGS OQ-3): only `gn_mem_sub_block_plan_mapped`
/// reports an invalid byte-mapping scheme with this code.
const GN_MEM_MAPPED_BAD_SCHEME: i32 = -22;

/// Table schemas (`MemoryMapDBAdapterV3.java:60-70`): the master table's
/// `TableRecord` list, the block schema `{String,String,String,Byte,Long,Long,Int}`
/// and the sub schema `{Long,Byte,Long,Long,Int,Long}`.
const MASTER_FIELDS: [u8; 9] = [4, 2, 2, 0, 5, 4, 2, 3, 2];
const BLOCK_FIELDS: [u8; 7] = [4, 4, 4, 0, 3, 3, 2];
const SUB_FIELDS: [u8; 6] = [3, 0, 3, 3, 2, 3];

/// Table numbers the two tables are bound at (an arbitrary but distinct pair;
/// `bind_master` only needs the record carrying column 7 `maxKey`).
const BLOCKS_TABLE_NUM: i64 = 2;
const SUBS_TABLE_NUM: i64 = 3;

/// `Memory.GBYTE` and `MAX_BLOCK_SIZE` (`Memory.java:39-45`).
const GBYTE: i64 = 1 << 30;
const MAX_BLOCK_SIZE: i64 = 16 * GBYTE;

/// Persisted `V3_SUB_TYPE_COL` values (`MemoryMapDBAdapterV3.java:54-58`).
const BIT_MAPPED: u8 = 0;
const BYTE_MAPPED: u8 = 1;
const BUFFER: u8 = 2;
const UNINITIALIZED: u8 = 3;
const FILE_BYTES: u8 = 4;

/// `GnMemStructOp.kind` values (design §4.1).
const OP_SPLIT: u32 = 1;
const OP_JOIN: u32 = 2;
const OP_TO_INIT: u32 = 3;
const OP_TO_UNINIT: u32 = 4;
const OP_REMOVE: u32 = 5;

/// `GnMemStructResult.mirror_action` values (design §4.1, extended by U4 for
/// the join case: reload the kept block and detach the absorbed one).
const MIRROR_NONE: u8 = 0;
const MIRROR_RELOAD: u8 = 1;
const MIRROR_DETACH: u8 = 2;
const MIRROR_RELOAD_BOTH: u8 = 3;
const MIRROR_RELOAD_AND_DETACH_SECOND: u8 = 4;

/// `GnMemStructEvent.kind` values (provisional; U7 owns the real event ABI).
const EVENT_SPLIT: u32 = 1;
const EVENT_JOINED: u32 = 2;
const EVENT_CHANGED: u32 = 3;
const EVENT_BYTES_CHANGED: u32 = 4;
const EVENT_REMOVED: u32 = 5;

/// `GnMemStructMutation.op` values.
const MUT_PUT_BLOCK: u32 = 1;
const MUT_PUT_SUB: u32 = 2;
const MUT_DELETE_BLOCK: u32 = 3;
const MUT_DELETE_SUB: u32 = 4;

/// `GnMemStructMutation.key_kind` / `table` values.
const KEY_EXISTING: u32 = 0;
const KEY_FRESH_BLOCK: u32 = 1;
const KEY_FRESH_SUB: u32 = 2;
const TABLE_BLOCKS: u32 = 1;
const TABLE_SUBS: u32 = 2;

/// Block id used for rows that are being created by the commit (the kernel
/// resolves it to the fresh key).
const NEW_BLOCK: i32 = -1;

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn be4(v: i32) -> [u8; 4] {
    (v as u32).to_be_bytes()
}

/// The master-table `TableRecord` body `mem_row_codec_no_jvm.rs` pins: column 7
/// (`maxKey`) is the BE8 before the trailing BE4.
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
    let rc = gn_mem_encode_block_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len);
    assert_eq!(rc, GN_OK, "encode block row: {rc}");
    out.truncate(len as usize);
    out
}

fn encode_sub(row: &GnMemSubRowV3) -> Vec<u8> {
    let mut out = vec![0u8; 64];
    let mut len = 0i32;
    let rc = gn_mem_encode_sub_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len);
    assert_eq!(rc, GN_OK, "encode sub row: {rc}");
    assert_eq!(len, 37, "a V3 sub row body is 37 bytes");
    out.truncate(len as usize);
    out
}

/// One block as the caller hands it to the planner: the row values plus the
/// sub rows and their sub-table keys.
#[derive(Clone, Debug)]
struct Blk {
    id: i32,
    name: Vec<u8>,
    flags: u8,
    start: i64,
    length: i64,
    segment: i32,
    subs: Vec<GnMemSubRowV3>,
    sub_keys: Vec<i64>,
}

impl Blk {
    fn new(id: i32, name: &str, start: i64, length: i64) -> Self {
        Self {
            id,
            name: name.as_bytes().to_vec(),
            flags: 0x05,
            start,
            length,
            segment: 1,
            subs: Vec::new(),
            sub_keys: Vec::new(),
        }
    }

    fn with_sub(mut self, key: i64, row: GnMemSubRowV3) -> Self {
        self.subs.push(row);
        self.sub_keys.push(key);
        self
    }

    fn row(&self) -> GnMemBlockRowV3 {
        GnMemBlockRowV3 {
            name: self.name.as_ptr(),
            name_len: self.name.len() as i32,
            comments: std::ptr::null(),
            comments_len: -1,
            source: std::ptr::null(),
            source_len: -1,
            flags: self.flags,
            start_addr: self.start,
            length: self.length,
            segment: self.segment,
        }
    }

    fn req(&self) -> GnMemStructBlockReq {
        GnMemStructBlockReq {
            block_id: self.id,
            sub_count: self.subs.len() as i32,
            row: self.row(),
            subs: self.subs.as_ptr(),
            sub_keys: self.sub_keys.as_ptr(),
        }
    }
}

const fn sub_row(
    parent: i64,
    kind: u8,
    length: i64,
    offset: i64,
    data1: i32,
    data2: i64,
) -> GnMemSubRowV3 {
    GnMemSubRowV3 {
        parent_id: parent,
        kind,
        length,
        start_offset: offset,
        data1,
        data2,
    }
}

struct Fixture {
    bm: u64,
    blocks: u64,
    subs: u64,
    master: u64,
}

impl Fixture {
    fn new() -> Self {
        let mut bm = 0u64;
        assert_eq!(
            gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
            GN_OK,
            "bmgr open: {}",
            last_error()
        );
        let mut master = 0u64;
        assert_eq!(
            gn_table_open(
                bm,
                -1,
                3,
                0,
                MASTER_FIELDS.as_ptr(),
                MASTER_FIELDS.len() as i32,
                &mut master,
            ),
            GN_OK,
            "master open: {}",
            last_error()
        );
        let mut blocks_root = -1i32;
        let mut inserted = 0u8;
        // A large `maxKey` keeps the child tables' high-water mark above every
        // key this file writes, so seeding rows never rewrites the master body.
        let body = master_body(4096);
        assert_eq!(
            gn_table_put(
                master,
                BLOCKS_TABLE_NUM,
                body.as_ptr(),
                body.len() as i32,
                &mut blocks_root,
                &mut inserted,
            ),
            GN_OK,
            "seed master/blocks: {}",
            last_error()
        );
        let mut subs_root = -1i32;
        assert_eq!(
            gn_table_put(
                master,
                SUBS_TABLE_NUM,
                body.as_ptr(),
                body.len() as i32,
                &mut subs_root,
                &mut inserted,
            ),
            GN_OK,
            "seed master/subs: {}",
            last_error()
        );
        let mut blocks = 0u64;
        assert_eq!(
            gn_table_open(
                bm,
                -1,
                3,
                3,
                BLOCK_FIELDS.as_ptr(),
                BLOCK_FIELDS.len() as i32,
                &mut blocks,
            ),
            GN_OK,
            "blocks open: {}",
            last_error()
        );
        assert_eq!(
            gn_table_bind_master(blocks, blocks_root, BLOCKS_TABLE_NUM),
            GN_OK,
            "bind blocks: {}",
            last_error()
        );
        let mut subs = 0u64;
        assert_eq!(
            gn_table_open(
                bm,
                -1,
                3,
                3,
                SUB_FIELDS.as_ptr(),
                SUB_FIELDS.len() as i32,
                &mut subs,
            ),
            GN_OK,
            "subs open: {}",
            last_error()
        );
        assert_eq!(
            gn_table_bind_master(subs, subs_root, SUBS_TABLE_NUM),
            GN_OK,
            "bind subs: {}",
            last_error()
        );
        Self {
            bm,
            blocks,
            subs,
            master,
        }
    }

    fn put_row(&self, table: u64, key: i64, body: &[u8]) {
        let mut root = -1i32;
        let mut inserted = 0u8;
        assert_eq!(
            gn_table_put(
                table,
                key,
                body.as_ptr(),
                body.len() as i32,
                &mut root,
                &mut inserted
            ),
            GN_OK,
            "put key {key}: {}",
            last_error()
        );
    }

    fn delete_row(&self, table: u64, key: i64) {
        let mut root = -1i32;
        let mut deleted = 0u8;
        assert_eq!(
            gn_table_delete(table, key, &mut root, &mut deleted),
            GN_OK,
            "delete key {key}"
        );
        assert_eq!(deleted, 1, "key {key} existed");
    }

    /// Write one block row plus its sub rows into the two tables.
    fn write_block(&self, block: &Blk) {
        let row = block.row();
        self.put_row(self.blocks, block.id as i64, &encode_block(&row));
        for (row, key) in block.subs.iter().zip(block.sub_keys.iter()) {
            self.put_row(self.subs, *key, &encode_sub(row));
        }
    }

    fn block_body(&self, key: i64) -> Vec<u8> {
        let mut len = 0i32;
        let mut found = 0u8;
        assert_eq!(
            gn_table_get(
                self.blocks,
                key,
                std::ptr::null_mut(),
                0,
                &mut len,
                &mut found
            ),
            GN_E_BUFFER_TOO_SMALL,
            "probe must report the exact body length"
        );
        assert_eq!(found, 1, "block key {key} exists");
        let mut body = vec![0u8; len as usize];
        assert_eq!(
            gn_table_get(
                self.blocks,
                key,
                body.as_mut_ptr(),
                len,
                &mut len,
                &mut found
            ),
            GN_OK,
            "get block {key}: {}",
            last_error()
        );
        body.truncate(len as usize);
        body
    }

    /// `(name, flags, start, length, segment)` of one block row.
    fn block_row(&self, key: i64) -> (String, u8, i64, i64, i32) {
        let body = self.block_body(key);
        let mut row = unsafe { std::mem::zeroed::<GnMemBlockRowV3>() };
        assert_eq!(
            gn_mem_decode_block_row_v3(body.as_ptr(), body.len() as i32, &mut row),
            GN_OK
        );
        let name = if row.name_len < 0 {
            String::new()
        } else {
            String::from_utf8_lossy(unsafe {
                std::slice::from_raw_parts(row.name, row.name_len as usize)
            })
            .into_owned()
        };
        (name, row.flags, row.start_addr, row.length, row.segment)
    }

    fn row_exists(&self, table: u64, key: i64) -> bool {
        let mut len = 0i32;
        let mut found = 0u8;
        let rc = gn_table_get(table, key, std::ptr::null_mut(), 0, &mut len, &mut found);
        assert!(rc == GN_OK || rc == GN_E_BUFFER_TOO_SMALL, "probe rc {rc}");
        found == 1
    }

    fn sub_row(&self, key: i64) -> GnMemSubRowV3 {
        let mut len = 0i32;
        let mut found = 0u8;
        assert_eq!(
            gn_table_get(
                self.subs,
                key,
                std::ptr::null_mut(),
                0,
                &mut len,
                &mut found
            ),
            GN_E_BUFFER_TOO_SMALL,
            "sub key {key} exists"
        );
        assert_eq!(len, 37);
        let mut body = vec![0u8; 37];
        assert_eq!(
            gn_table_get(self.subs, key, body.as_mut_ptr(), 37, &mut len, &mut found),
            GN_OK
        );
        let mut row = unsafe { std::mem::zeroed::<GnMemSubRowV3>() };
        assert_eq!(gn_mem_decode_sub_row_v3(body.as_ptr(), 37, &mut row), GN_OK);
        row
    }

    fn table_keys(&self, table: u64) -> Vec<i64> {
        let mut page = vec![0u8; 4096];
        let mut bytes = 0i32;
        let mut count = 0i32;
        let mut has_more = 0u8;
        let mut cursor = 0u64;
        assert_eq!(
            gn_table_iter_open(
                table,
                i64::MIN,
                i64::MAX,
                i64::MIN,
                1,
                0,
                page.as_mut_ptr(),
                page.len() as i32,
                &mut bytes,
                &mut count,
                &mut has_more,
                &mut cursor,
            ),
            GN_OK,
            "iter open: {}",
            last_error()
        );
        let mut keys = page_keys(&page[..bytes as usize], count);
        while has_more != 0 {
            assert_eq!(
                gn_table_iter_next_page(
                    cursor,
                    0,
                    page.as_mut_ptr(),
                    page.len() as i32,
                    &mut bytes,
                    &mut count,
                    &mut has_more,
                ),
                GN_OK
            );
            keys.extend(page_keys(&page[..bytes as usize], count));
        }
        assert_eq!(gn_table_iter_close(cursor), GN_OK);
        keys
    }

    fn alloc_block_key(&self) -> i64 {
        let mut key = 0i64;
        assert_eq!(
            gn_table_alloc_key(self.blocks, &mut key),
            GN_OK,
            "alloc block key: {}",
            last_error()
        );
        key
    }

    fn alloc_sub_key(&self) -> i64 {
        let mut key = 0i64;
        assert_eq!(
            gn_table_alloc_key(self.subs, &mut key),
            GN_OK,
            "alloc sub key: {}",
            last_error()
        );
        key
    }

    fn chain(&self, bytes: &[u8]) -> i32 {
        let mut id = -1i32;
        assert_eq!(
            gn_chained_create(self.bm, bytes.len() as i32, &mut id),
            GN_OK,
            "chain create: {}",
            last_error()
        );
        assert_eq!(
            gn_chained_put(self.bm, id, 0, bytes.as_ptr(), bytes.len() as i32),
            GN_OK,
            "chain put: {}",
            last_error()
        );
        id
    }

    fn attach(&self, block_id: i32, subs: &[GnMemSub]) {
        assert_eq!(
            unsafe { gn_mem_attach(self.bm, block_id, subs.as_ptr(), subs.len() as i32) },
            GN_OK,
            "attach block {block_id}: {}",
            last_error()
        );
    }

    /// Read `len` bytes of a block image; negative `i64` values are errors.
    fn read(&self, block_id: i32, offset: i64, len: i64) -> Result<Vec<u8>, i64> {
        #[repr(align(8))]
        struct Dst([u8; 64]);
        let mut out = Dst([0u8; 64]);
        assert!(len <= 64, "test destination is 64 bytes");
        let count = unsafe { gn_mem_get_into(self.bm, block_id, offset, out.0.as_mut_ptr(), len) };
        if count < 0 {
            return Err(count);
        }
        assert_eq!(count, len, "short read of block {block_id} at {offset}");
        Ok(out.0[..len as usize].to_vec())
    }

    fn opened(&self, chain_id: i32) -> bool {
        let rc = gn_chained_open(self.bm, chain_id);
        if rc == GN_OK {
            assert_eq!(gn_chained_close(self.bm, chain_id), GN_OK);
            true
        } else {
            false
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(gn_table_close(self.subs), GN_OK);
        assert_eq!(gn_table_close(self.blocks), GN_OK);
        assert_eq!(gn_table_close(self.master), GN_OK);
        assert_eq!(gn_bmgr_close(self.bm), GN_OK);
    }
}

fn page_keys(bytes: &[u8], count: i32) -> Vec<i64> {
    let mut keys = Vec::new();
    let mut at = 0usize;
    for _ in 0..count {
        let key = i64::from_be_bytes(bytes[at..at + 8].try_into().expect("key"));
        let body_len = i32::from_be_bytes(bytes[at + 8..at + 12].try_into().expect("len")) as usize;
        keys.push(key);
        at += 12 + body_len;
    }
    assert_eq!(at, bytes.len(), "page fully consumed");
    keys
}

fn op(kind: u32, block_id: i32) -> GnMemStructOp {
    GnMemStructOp {
        kind,
        block_id,
        other_block_id: -1,
        _pad: 0,
        split_offset: 0,
        initial_value: 0,
        space_flags: 0,
        _pad2: [0; 6],
    }
}

fn sentinel_result() -> GnMemStructResult {
    GnMemStructResult {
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
    }
}

/// Plan one operation and return `(rc, result)`.
fn plan_op(
    fixture: &Fixture,
    op: GnMemStructOp,
    main: &Blk,
    other: Option<&Blk>,
    block_keys: &[i64],
    sub_keys: &[i64],
    gbyte: i64,
) -> (i32, GnMemStructResult) {
    let main_req = main.req();
    let other_req = other.map(|b| b.req());
    let request = GnMemStructPlanRequest {
        op,
        blocks_table: fixture.blocks,
        subs_table: fixture.subs,
        main: &main_req,
        other: other_req.as_ref().map_or(std::ptr::null(), |r| r),
        block_keys: block_keys.as_ptr(),
        block_key_count: block_keys.len() as i32,
        sub_keys: sub_keys.as_ptr(),
        sub_key_count: sub_keys.len() as i32,
        gbyte,
    };
    let mut result = sentinel_result();
    let rc = unsafe { gn_mem_struct_plan(fixture.bm, &request, &mut result) };
    (rc, result)
}

fn mutations(result: &GnMemStructResult) -> Vec<GnMemStructMutation> {
    unsafe { std::slice::from_raw_parts(result.mutations, result.mutation_count as usize).to_vec() }
}

fn events(result: &GnMemStructResult) -> Vec<GnMemStructEvent> {
    unsafe { std::slice::from_raw_parts(result.events, result.event_count as usize).to_vec() }
}

fn commit(fixture: &Fixture, result: &GnMemStructResult) -> (i32, i32) {
    let mut new_block = -99i32;
    let rc = unsafe { gn_mem_struct_commit(fixture.bm, result.plan, &mut new_block) };
    (rc, new_block)
}

// ---- R0: ABI layout guards (design §4.1) ----

#[path = "mem_struct_no_jvm/convert.rs"]
mod convert;
#[path = "mem_struct_no_jvm/structure.rs"]
mod structure;
