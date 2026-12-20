//! T1 LS-1 C11 (A02): `gn_mem_struct_add_block` — the kernel half of
//! `MemoryMapDBAdapterV3Base.createMemoryBlockRecord` / `createSubBlockRecord` /
//! `memBlockTable.putRecord` / `updateAddressMapForAllAddresses`, plus the
//! `GN_EV_MEM_BLOCK_ADDED` (11) producer and the address-index projection.
//!
//! Every case drives the kernel: the rows live in the V3 `Memory Blocks` /
//! `Sub Memory Blocks` tables, the `Address Map` table holds the base rows the
//! block range names, and the address map arithmetic comes from the AMAP v1
//! snapshot handle. Java (`MemoryMapDBAdapterV3Base`, `AddressMapDB`,
//! `MemoryMapDB.fireBlockAdded`) is the oracle for **what** to assert, never
//! part of the run.
#![allow(unused_unsafe)]

use ghidra_native::db::address_map::{DESC_FLAG_MEMORY, TYPE_RAM};
use ghidra_native::db::events::{
    GnEvent, GnMemEventDetail, GN_EVENT_NO_KEY, GN_EV_MEM_BLOCK_ADDED,
};
use ghidra_native::db::ffi_address_map::{
    gn_addr_map_close, gn_addr_map_encode, gn_addr_map_key_range, gn_addr_map_open, STATUS_OK,
};
use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_dispose, gn_bmgr_open};
use ghidra_native::db::ffi_events::{
    gn_event_clear, gn_event_count, gn_event_poll, gn_event_suppressed_count,
    gn_events_set_enabled, gn_mem_event_detail,
};
use ghidra_native::db::ffi_mem::{gn_mem_bind_sources, GnMemSources, GN_MEM_SOURCES_SIZE};
use ghidra_native::db::ffi_table::{
    gn_table_bind_master, gn_table_close, gn_table_delete, gn_table_get, gn_table_get_shape,
    gn_table_open, gn_table_put, GnTableShape,
};
use ghidra_native::db::mem_addr_index::{
    gn_mem_addr_set_ranges, gn_mem_find_block as gn_mem_find_block_real, GnMemAddrBlock,
    GnMemAddrRange,
};
use ghidra_native::db::mem_struct::{
    gn_mem_struct_add_block, GnMemAddBlockReq, GnMemAddBlockRes, GN_MEM_ROW_ROOT_BLOCKS,
    GN_MEM_ROW_ROOT_SUBS,
};
use ghidra_native::db::row_codec_memory::{
    gn_mem_encode_block_row_v3, gn_mem_encode_sub_row_v3, GnMemBlockRowV3, GnMemSubRowV3,
};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_E_ILLEGAL_ARG: i32 = -4;
const GN_E_BUFFER_TOO_SMALL: i32 = -9;
const GN_MEM_BAD_ROW: i32 = -14;
const GN_E_BAD_HANDLE: i32 = -100;

/// Table schemas (`MemoryMapDBAdapterV3.java:60-70`): the master table's
/// `TableRecord` list, the block schema `{String,String,String,Byte,Long,Long,Int}`,
/// the sub schema `{Long,Byte,Long,Long,Int,Long}` and the `Address Map` V1
/// schema `{String,Int,Boolean}` (`AddressMapDBAdapterV1.java:31-33`).
const MASTER_FIELDS: [u8; 9] = [4, 2, 2, 0, 5, 4, 2, 3, 2];
const BLOCK_FIELDS: [u8; 7] = [4, 4, 4, 0, 3, 3, 2];
const SUB_FIELDS: [u8; 6] = [3, 0, 3, 3, 2, 3];
const ADDR_MAP_FIELDS: [u8; 3] = [4, 2, 6];

const BLOCKS_TABLE_NUM: i64 = 2;
const SUBS_TABLE_NUM: i64 = 3;
const ADDR_MAP_TABLE_NUM: i64 = 4;

/// Persisted `V3_SUB_TYPE_COL` values.
const BIT_MAPPED: u8 = 0;
const BYTE_MAPPED: u8 = 1;
const BUFFER: u8 = 2;
const UNINITIALIZED: u8 = 3;

/// The Java space id the bound rank/space-id array reports for rank 0.
const RAM_SPACE_ID: u32 = 3;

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

/// One `Address Map` V1 row: `StringField` name, `IntField` segment,
/// `BooleanField` deleted (`AddressMapDBAdapterV1.SCHEMA`).
fn addr_map_row(space: &str, segment: i32, deleted: bool) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&be4(space.len() as i32));
    body.extend_from_slice(space.as_bytes());
    body.extend_from_slice(&segment.to_be_bytes());
    body.push(u8::from(deleted));
    body
}

/// AMAP v1 snapshot: one 64-bit unsigned RAM space (rank 0) and one base at
/// offset 0; the image base is 0, so relative keys are `0x2000... | offset`.
fn snapshot_blob() -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(b"AMAP");
    blob.extend_from_slice(&1u32.to_le_bytes());
    blob.extend_from_slice(&0i64.to_le_bytes()); // base image offset
    blob.extend_from_slice(&0i32.to_le_bytes()); // default rank
    blob.extend_from_slice(&(-1i32).to_le_bytes()); // stack rank (none)
    blob.extend_from_slice(&0i64.to_le_bytes()); // stack min
    blob.extend_from_slice(&(-1i64).to_le_bytes()); // stack max
    blob.extend_from_slice(&1u32.to_le_bytes()); // space count
    blob.extend_from_slice(&1u32.to_le_bytes()); // base count
    blob.extend_from_slice(&0i32.to_le_bytes()); // rank
    blob.extend_from_slice(&TYPE_RAM.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes()); // unsigned
    blob.extend_from_slice(&64i32.to_le_bytes());
    blob.extend_from_slice(&(-1i64).to_le_bytes()); // max offset
    blob.extend_from_slice(&0i64.to_le_bytes()); // min offset
    blob.extend_from_slice(&0i32.to_le_bytes()); // base rank
    blob.extend_from_slice(&0u32.to_le_bytes()); // base flags
    blob.extend_from_slice(&0i64.to_le_bytes()); // base offset
    blob
}

struct Fixture {
    bm: u64,
    blocks: u64,
    subs: u64,
    addr_map_table: u64,
    addr_map: u64,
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
        let mut put_master = |table_num: i64| -> i32 {
            let body = master_body(4096);
            let mut root = -1i32;
            let mut inserted = 0u8;
            assert_eq!(
                gn_table_put(
                    master,
                    table_num,
                    body.as_ptr(),
                    body.len() as i32,
                    &mut root,
                    &mut inserted,
                ),
                GN_OK,
                "seed master/{table_num}: {}",
                last_error()
            );
            root
        };
        let blocks_root = put_master(BLOCKS_TABLE_NUM);
        let subs_root = put_master(SUBS_TABLE_NUM);
        let addr_root = put_master(ADDR_MAP_TABLE_NUM);
        let open_table = |table_num: i64, fields: &[u8], root: i32| -> u64 {
            let mut table = 0u64;
            assert_eq!(
                gn_table_open(
                    bm,
                    -1,
                    3,
                    3,
                    fields.as_ptr(),
                    fields.len() as i32,
                    &mut table,
                ),
                GN_OK,
                "open table {table_num}: {}",
                last_error()
            );
            assert_eq!(
                gn_table_bind_master(table, root, table_num),
                GN_OK,
                "bind {table_num}: {}",
                last_error()
            );
            table
        };
        let blocks = open_table(BLOCKS_TABLE_NUM, &BLOCK_FIELDS, blocks_root);
        let subs = open_table(SUBS_TABLE_NUM, &SUB_FIELDS, subs_root);
        let addr_map_table = open_table(ADDR_MAP_TABLE_NUM, &ADDR_MAP_FIELDS, addr_root);

        // The single `ram` base row, as every Java program database has for its
        // default space (`AddressMapDB.addBaseAddress`).
        let body = addr_map_row("ram", 0, false);
        let mut root = -1i32;
        let mut inserted = 0u8;
        assert_eq!(
            unsafe {
                gn_table_put(
                    addr_map_table,
                    0,
                    body.as_ptr(),
                    body.len() as i32,
                    &mut root,
                    &mut inserted,
                )
            },
            GN_OK,
            "seed Address Map: {}",
            last_error()
        );

        let blob = snapshot_blob();
        let mut addr_map = 0u64;
        assert_eq!(
            unsafe { gn_addr_map_open(blob.as_ptr(), blob.len() as u32, &mut addr_map) },
            GN_OK,
            "addr map open: {}",
            last_error()
        );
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
        let fixture = Self {
            bm,
            blocks,
            subs,
            addr_map_table,
            addr_map,
        };
        // Seeding wrote rows and therefore produced row-level events; the C11
        // cases only care about what the add produces.
        fixture.clear_events();
        fixture
    }

    fn clear_events(&self) {
        assert_eq!(unsafe { gn_event_clear(self.bm) }, GN_OK);
    }

    fn events(&self) -> Vec<GnEvent> {
        let mut count = 0i32;
        assert_eq!(unsafe { gn_event_count(self.bm, &mut count, 0) }, GN_OK);
        if count == 0 {
            return Vec::new();
        }
        let mut events = vec![GnEvent::default(); count as usize];
        let mut taken = 0i32;
        assert_eq!(
            unsafe { gn_event_poll(self.bm, events.as_mut_ptr(), count, &mut taken, 0) },
            GN_OK
        );
        events.truncate(taken.max(0) as usize);
        events
    }

    fn block_added_events(&self) -> Vec<GnEvent> {
        self.events()
            .into_iter()
            .filter(|event| event.kind == GN_EV_MEM_BLOCK_ADDED)
            .collect()
    }

    /// The encoded key `createMemoryBlockRecord` stores in `START_ADDR`.
    fn start_key(&self, offset: i64) -> i64 {
        let mut key = 0i64;
        let mut status = -1i32;
        assert_eq!(
            unsafe {
                gn_addr_map_encode(
                    self.addr_map,
                    0,
                    TYPE_RAM,
                    offset,
                    DESC_FLAG_MEMORY,
                    0,
                    1, // INDEX_MATCH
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
    }

    fn find(&self, offset: i64) -> GnMemAddrBlock {
        let mut out = GnMemAddrBlock::default();
        assert_eq!(
            unsafe { gn_mem_find_block_real(self.bm, RAM_SPACE_ID, offset, &mut out) },
            GN_OK,
            "find {offset:#x}: {}",
            last_error()
        );
        out
    }

    fn addr_ranges(&self) -> Vec<GnMemAddrRange> {
        let mut total = 0u32;
        let mut written = 0u32;
        assert_eq!(
            unsafe {
                gn_mem_addr_set_ranges(self.bm, std::ptr::null_mut(), 0, &mut total, &mut written)
            },
            GN_OK
        );
        if total == 0 {
            return Vec::new();
        }
        let mut out = vec![
            GnMemAddrRange {
                space_id: 0,
                reserved: 0,
                lo: 0,
                hi: 0,
                block_count: 0,
                reserved1: 0,
            };
            total as usize
        ];
        assert_eq!(
            unsafe {
                gn_mem_addr_set_ranges(self.bm, out.as_mut_ptr(), total, &mut total, &mut written)
            },
            GN_OK
        );
        out.truncate(written as usize);
        out
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            gn_addr_map_close(self.addr_map);
            gn_bmgr_close(self.bm);
        }
    }
}

struct Block {
    name: Vec<u8>,
    flags: u8,
    start: i64,
    length: i64,
    segment: i32,
}

impl Block {
    fn new(name: &str, start: i64, length: i64) -> Self {
        Self {
            name: name.as_bytes().to_vec(),
            flags: 0x07,
            start,
            length,
            segment: 0,
        }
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
    assert_eq!(len, 37);
    out.truncate(len as usize);
    out
}

/// One `gn_mem_add_block_req` with the fixture's tables and the caller's row
/// pointers; `sub_keys_out` and its capacity are explicit so the capacity tests
/// can under-size it.
fn request(
    f: &Fixture,
    row: *const GnMemBlockRowV3,
    subs: &[GnMemSubRowV3],
    block_key: i64,
    sub_keys: &[i64],
    sub_keys_out: *mut i64,
    sub_keys_capacity: u32,
) -> GnMemAddBlockReq {
    GnMemAddBlockReq {
        size: 88,
        sub_count: subs.len() as i32,
        blocks_table: f.blocks,
        subs_table: f.subs,
        addr_map_table: f.addr_map_table,
        addr_map: f.addr_map,
        row,
        subs: if subs.is_empty() {
            std::ptr::null()
        } else {
            subs.as_ptr()
        },
        block_key,
        sub_keys: if sub_keys.is_empty() {
            std::ptr::null()
        } else {
            sub_keys.as_ptr()
        },
        sub_keys_out,
        sub_keys_capacity,
        reserved: 0,
    }
}

/// The call plus its result and the raw `sub_keys_out` buffer.
struct AddBlockOutcome {
    rc: i32,
    res: GnMemAddBlockRes,
    keys: Vec<i64>,
}

/// One add with an explicit output capacity.
fn add_block_sized(
    f: &Fixture,
    row: *const GnMemBlockRowV3,
    subs: &[GnMemSubRowV3],
    block_key: i64,
    sub_keys: &[i64],
    capacity: u32,
) -> AddBlockOutcome {
    let mut keys = vec![0i64; capacity as usize];
    let req = request(
        f,
        row,
        subs,
        block_key,
        sub_keys,
        if capacity == 0 {
            std::ptr::null_mut()
        } else {
            keys.as_mut_ptr()
        },
        capacity,
    );
    let mut res = GnMemAddBlockRes {
        size: 16,
        block_id: 12345,
        sub_count: 12345,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(f.bm, &req, &mut res) };
    AddBlockOutcome { rc, res, keys }
}

/// One add with the production capacity (`subs.len()`).
fn add_block(
    f: &Fixture,
    row: *const GnMemBlockRowV3,
    subs: &[GnMemSubRowV3],
    block_key: i64,
    sub_keys: &[i64],
) -> (i32, i32, Vec<i64>) {
    let outcome = add_block_sized(f, row, subs, block_key, sub_keys, subs.len() as u32);
    (outcome.rc, outcome.res.block_id, outcome.keys)
}

/// Invoke the kernel with an already built request and a fresh result.
fn call_req(bm: u64, req: &GnMemAddBlockReq) -> (i32, GnMemAddBlockRes) {
    let mut res = GnMemAddBlockRes {
        size: 16,
        block_id: 12345,
        sub_count: 12345,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(bm, req, &mut res) };
    (rc, res)
}

// ---- 1. byte-identical double-table row body + parent rewrite -------------

#[test]
fn c11_add_block_writes_byte_identical_rows_and_rewrites_parent() {
    let f = Fixture::new();
    let block = Block::new("C11_ONE", f.start_key(0x1000), 0x40);
    let subs = [sub_row(0xdead, UNINITIALIZED, 0x40, 0, 0, 0)];
    let (rc, block_id, sub_keys) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    // Seeded `maxKey` is 4096, so the first kernel key of each table is 4097.
    assert_eq!(
        block_id, 4097,
        "the block key comes from gn_table_alloc_key"
    );
    assert_eq!(sub_keys, vec![4097], "the sub key comes from its own table");

    let stored_block = read_body(f.blocks, i64::from(block_id)).expect("block row written");
    assert_eq!(
        stored_block,
        encode_block(&block.row()),
        "the stored block body must be byte-identical to gn_mem_encode_block_row_v3"
    );
    let expected_sub = sub_row(i64::from(block_id), UNINITIALIZED, 0x40, 0, 0, 0);
    let stored_sub = read_body(f.subs, sub_keys[0]).expect("sub row written");
    assert_eq!(
        stored_sub,
        encode_sub(&expected_sub),
        "the stored sub body must be byte-identical to gn_mem_encode_sub_row_v3 \
         with parent_id rewritten to the final block key"
    );
    assert_eq!(stored_sub[0..8], (block_id as i64).to_be_bytes());
    assert_ne!(
        stored_sub[0..8],
        0xdeadi64.to_be_bytes(),
        "the caller's parent_id is not stored"
    );
    assert_eq!(record_count(f.blocks), 1);
    assert_eq!(record_count(f.subs), 1);
}

// ---- 2. key allocation: kernel, explicit, and mixed ----------------------

#[test]
fn c11_add_block_uses_kernel_and_explicit_keys_on_every_path() {
    let f = Fixture::new();
    // Kernel block key, mixed sub pool: the first sub key is allocated, the
    // second is the caller's 700.
    let block = Block::new("C11_KEYS", f.start_key(0x2000), 0x40);
    let subs = [
        sub_row(0, BUFFER, 0x20, 0, 11, 0),
        sub_row(0, BUFFER, 0x20, 0x20, 12, 0),
    ];
    let (rc, block_id, sub_keys) = add_block(&f, &block.row(), &subs, 0, &[0, 700]);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    assert_eq!(block_id, 4097);
    // The allocated key is the seeded mark's successor (4096 + 1), i.e. the
    // kernel key `gn_table_alloc_key` hands out — never a private counter.
    assert_eq!(sub_keys, vec![4097, 700]);
    for (key, expected) in sub_keys.iter().zip(subs.iter()) {
        let mut row = *expected;
        row.parent_id = i64::from(block_id);
        assert_eq!(read_body(f.subs, *key), Some(encode_sub(&row)));
    }

    // Explicit block key and explicit sub keys, on a second block.
    let block = Block::new("C11_EXPLICIT", f.start_key(0x3000), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let (rc, block_id, sub_keys) = add_block(&f, &block.row(), &subs, 900, &[901]);
    assert_eq!(rc, GN_OK, "explicit add: {}", last_error());
    assert_eq!((block_id, sub_keys), (900, vec![901]));
    let mut row = subs[0];
    row.parent_id = 900;
    assert_eq!(read_body(f.blocks, 900), Some(encode_block(&block.row())));
    assert_eq!(read_body(f.subs, 901), Some(encode_sub(&row)));
    assert_eq!(record_count(f.blocks), 2);
    assert_eq!(record_count(f.subs), 3);
}

// ---- 3. Address Map registration ----------------------------------------

#[test]
fn c11_add_block_registers_the_block_range_in_the_address_map() {
    let f = Fixture::new();
    let start = 0x5000;
    let length = 0x100;
    let block = Block::new("C11_ADDR", f.start_key(start), length);
    let subs = [sub_row(0, UNINITIALIZED, length, 0, 0, 0)];
    let before_rows = record_count(f.addr_map_table);

    // The oracle: the same key ranges `updateAddressMapForAllAddresses` asks
    // `addrMap.getKeyRanges(set, create=true)` for (relative encoding).
    let mut count = 0u32;
    assert_eq!(
        unsafe {
            gn_addr_map_key_range(
                f.addr_map,
                0,
                TYPE_RAM,
                start,
                DESC_FLAG_MEMORY,
                0,
                0,
                TYPE_RAM,
                start + length - 1,
                DESC_FLAG_MEMORY,
                0,
                0,
                std::ptr::null_mut(),
                0,
                &mut count,
            )
        },
        GN_OK,
        "probe key ranges: {}",
        last_error()
    );
    assert!(count > 0, "the block range must encode into key ranges");
    let mut pairs = vec![0i64; count as usize * 2];
    assert_eq!(
        unsafe {
            gn_addr_map_key_range(
                f.addr_map,
                0,
                TYPE_RAM,
                start,
                DESC_FLAG_MEMORY,
                0,
                0,
                TYPE_RAM,
                start + length - 1,
                DESC_FLAG_MEMORY,
                0,
                0,
                pairs.as_mut_ptr(),
                pairs.len() as u32,
                &mut count,
            )
        },
        GN_OK
    );
    let expected: Vec<(i64, i64)> = pairs.chunks_exact(2).map(|p| (p[0], p[1])).collect();

    let (rc, block_id, _) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());
    assert_eq!(block_id, 4097);

    // Every base row the computed ranges name is registered in `ADDRESS MAP`.
    // Java writes a base row only when the range needs a base that does not
    // exist yet (`createBaseSegments`), so this range must add none and the
    // single `ram` base row must be the one the keys point at.
    assert_eq!(
        record_count(f.addr_map_table),
        before_rows,
        "an existing base writes no Address Map row"
    );
    for (min, max) in &expected {
        for key in [*min, *max] {
            let base = ((key as u64) >> 32) as i64 & 0x0fff_ffff;
            assert_eq!(base, 0, "the range stays in the `ram` base");
            let row = read_body(f.addr_map_table, base).expect("base row present");
            assert_eq!(
                row,
                addr_map_row("ram", 0, false),
                "the registered base row is the Java-shaped one"
            );
        }
    }
    // The encoded range is anchored on the block's own start key: the row's
    // `START_ADDR` and the lowest key range share one base segment.
    assert_eq!(
        (f.start_key(start) as u64 >> 32),
        (expected[0].0 as u64 >> 32),
        "the block row's key and its Address Map key range agree on the base"
    );
}

// ---- 4. exactly one event 11 -------------------------------------------

#[test]
fn c11_add_block_produces_exactly_one_block_added_event() {
    let f = Fixture::new();
    let start = 0x6000;
    let block = Block::new("C11_EVENT", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let (rc, block_id, _) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());

    let added = f.block_added_events();
    assert_eq!(added.len(), 1, "exactly one GN_EV_MEM_BLOCK_ADDED");
    let event = added[0];
    let encoded = ((RAM_SPACE_ID as i64) << 48) | start;
    assert_eq!(event.kind, GN_EV_MEM_BLOCK_ADDED);
    assert_eq!(
        event.table_num,
        i64::from(block_id),
        "table_num is the block id"
    );
    assert_eq!(event.key, encoded, "key carries (space << 48) | offset");
    assert_eq!(event.len, 0x20, "len is the block size");
    assert_eq!(event.visible, 1, "the queue is enabled");

    let mut detail = GnMemEventDetail::default();
    assert_eq!(
        unsafe { gn_mem_event_detail(f.bm, event.seq, &mut detail) },
        GN_OK,
        "detail: {}",
        last_error()
    );
    assert_eq!(detail.seq, event.seq);
    assert_eq!(detail.addr1, encoded);
    assert_eq!(detail.addr2, GN_EVENT_NO_KEY);
    assert_eq!(detail.block_id_old, 0);
    assert_eq!(detail.block_id_new, i64::from(block_id));

    // A disabled manager still records the fact, marked invisible.
    assert_eq!(unsafe { gn_events_set_enabled(f.bm, 0) }, GN_OK);
    let block = Block::new("C11_HIDDEN", f.start_key(0x7000), 0x10);
    let subs = [sub_row(0, UNINITIALIZED, 0x10, 0, 0, 0)];
    let (rc, hidden_id, _) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "hidden add: {}", last_error());
    let hidden = f
        .block_added_events()
        .into_iter()
        .filter(|event| event.table_num == i64::from(hidden_id))
        .collect::<Vec<_>>();
    assert_eq!(
        hidden.len(),
        1,
        "the suppressed event is still recorded once"
    );
    assert_eq!(
        hidden[0].visible, 0,
        "visible is the eventsEnabled snapshot"
    );
    assert_eq!(
        hidden[0].key,
        ((RAM_SPACE_ID as i64) << 48) | 0x7000,
        "the suppressed fact still carries the encoded address"
    );
    let mut suppressed = 0i64;
    assert_eq!(
        unsafe { gn_event_suppressed_count(f.bm, &mut suppressed) },
        GN_OK
    );
    assert!(
        suppressed >= 1,
        "the disabled window's events are counted as suppressed"
    );
}

// ---- 5. address-index projection ---------------------------------------

#[test]
fn c11_add_block_updates_the_address_set_projection() {
    let f = Fixture::new();
    let start = 0x8000;
    let length = 0x80;
    assert_eq!(
        f.find(start).found,
        0,
        "the block is not in the index before the add"
    );
    let block = Block::new("C11_PROJ", f.start_key(start), length);
    let subs = [sub_row(0, BUFFER, length, 0, 23, 0)];
    let (rc, block_id, _) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "add block: {}", last_error());

    let hit = f.find(start);
    assert_eq!(hit.found, 1, "the new block range resolves");
    assert_eq!(hit.block_id, block_id);
    assert_eq!(hit.space_id, RAM_SPACE_ID);
    assert_eq!(hit.base_offset, start);
    assert_eq!(hit.length, length as u64);
    assert_eq!(hit.perm, 7, "perm is the row's READ|WRITE|EXECUTE flags");
    assert_eq!(
        hit.flags, 0x2,
        "a Buffer sub-block is initialized, not mapped"
    );
    assert_eq!(f.find(start + length - 1).block_id, block_id);
    assert_eq!(f.find(start + length).found, 0, "the range is half-open");

    let ranges = f.addr_ranges();
    assert_eq!(ranges.len(), 1, "one coalesced range");
    assert_eq!(ranges[0].space_id, RAM_SPACE_ID);
    assert_eq!(ranges[0].lo, start);
    assert_eq!(ranges[0].hi, start + length - 1);
    assert_eq!(ranges[0].block_count, 1);
}

#[test]
fn c11_add_block_marks_a_mapped_sub_row_in_the_projection() {
    let f = Fixture::new();
    let start = 0x9000;
    let block = Block::new("C11_MAPPED", f.start_key(start), 0x10);
    // A byte-mapped sub row: scheme 0 (canonical 1:1) and the encoded source.
    let source = f.start_key(0x4000);
    let subs = [sub_row(0, BYTE_MAPPED, 0x10, 0, 0, source)];
    let (rc, block_id, sub_keys) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_OK, "mapped add: {}", last_error());
    let mut row = subs[0];
    row.parent_id = i64::from(block_id);
    assert_eq!(
        read_body(f.subs, sub_keys[0]),
        Some(encode_sub(&row)),
        "the mapped sub row keeps its scheme and encoded source"
    );
    let hit = f.find(start);
    assert_eq!(hit.found, 1);
    assert_eq!(
        hit.flags, 0x1,
        "a mapped first sub-block sets the mapped bit"
    );
}

// ---- 6. failure paths leave no half-written state ----------------------

#[test]
fn c11_add_block_rejects_bad_arguments_without_side_effects() {
    let f = Fixture::new();
    let block = Block::new("C11_BAD", f.start_key(0xa000), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];

    // req == NULL / res == NULL.
    let mut res = GnMemAddBlockRes {
        size: 16,
        block_id: 12345,
        sub_count: 12345,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(f.bm, std::ptr::null(), &mut res) };
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "null request: {}", last_error());
    assert_eq!(
        (res.block_id, res.sub_count),
        (12345, 12345),
        "a null request writes nothing"
    );
    let mut keys = [0i64; 1];
    let req = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    let rc = unsafe { gn_mem_struct_add_block(f.bm, &req, std::ptr::null_mut()) };
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "null result: {}", last_error());

    // row == NULL
    let mut bad = request(&f, std::ptr::null(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "null row: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // sub_count < 0
    bad = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    bad.sub_count = -1;
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "negative sub count: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // subs == NULL with sub_count > 0
    bad = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    bad.subs = std::ptr::null();
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "null subs: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // sub_keys_out == NULL with sub_count > 0
    bad = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    bad.sub_keys_out = std::ptr::null_mut();
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "null sub_keys_out: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // reserved != 0
    bad = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    bad.reserved = 1;
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "nonzero reserved: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // block_key < 0
    bad = request(&f, &block.row(), &subs, -1, &[], keys.as_mut_ptr(), 1);
    let (rc, res) = call_req(f.bm, &bad);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "negative block key: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // sub_keys == NULL is legal and allocates every sub key (the success tests
    // above already take that path); an empty sub_keys array is the same NULL.

    // A zero-length block.
    let mut empty = block.row();
    empty.length = 0;
    let (rc, _, _) = add_block(&f, &empty, &subs, 0, &[]);
    assert_eq!(rc, GN_MEM_BAD_ROW, "zero length: {}", last_error());

    // Sub rows that do not tile the block.
    let gap = [sub_row(0, UNINITIALIZED, 0x10, 0, 0, 0)];
    let (rc, _, _) = add_block(&f, &block.row(), &gap, 0, &[]);
    assert_eq!(rc, GN_MEM_BAD_ROW, "coverage gap: {}", last_error());

    assert_eq!(record_count(f.blocks), 0, "no block row");
    assert_eq!(record_count(f.subs), 0, "no sub row");
    let mut events = 0i32;
    assert_eq!(unsafe { gn_event_count(f.bm, &mut events, 0) }, GN_OK);
    assert_eq!(events, 0, "a refusal before the first write emits no event");
    assert_eq!(f.find(0xa000).found, 0, "no projection entry");
}

#[test]
fn c11_add_block_rolls_back_a_partial_write() {
    let f = Fixture::new();
    let block = Block::new("C11_ROLLBACK", f.start_key(0xb000), 0x20);
    // Kind 9 is not a persisted V3 sub type: `encode_sub` refuses it after the
    // block row was already written, so the rollback path runs.
    let subs = [sub_row(0, 9, 0x20, 0, 0, 0)];
    let outcome = add_block_sized(&f, &block.row(), &subs, 0, &[], 1);
    assert_eq!(outcome.rc, GN_MEM_BAD_ROW, "bad sub kind: {}", last_error());
    assert_eq!(
        (outcome.res.block_id, outcome.res.sub_count),
        (-1, 0),
        "a rolled-back add fails closed"
    );
    assert_eq!(record_count(f.blocks), 0, "the block row is rolled back");
    assert_eq!(record_count(f.subs), 0);
    assert!(
        f.block_added_events().is_empty(),
        "a failed add publishes no GN_EV_MEM_BLOCK_ADDED"
    );
    assert_eq!(
        f.find(0xb000).found,
        0,
        "the projection entry is rolled back"
    );
}

#[test]
fn c11_add_block_refuses_a_range_that_needs_a_new_base() {
    let f = Fixture::new();
    // The snapshot only has the base at 0; a block that runs from the last bytes
    // of that base into 0x1_0000_0000 would need a second base row, which
    // `address_map`/UC-C1 keeps on the shell's `updateAddressMapForAllAddresses`
    // path (`createBaseSegments`).
    let block = Block::new("C11_NO_BASE", f.start_key(0xffff_ff00), 0x200);
    let subs = [sub_row(0, UNINITIALIZED, 0x200, 0, 0, 0)];
    let (rc, _, _) = add_block(&f, &block.row(), &subs, 0, &[]);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "missing base: {}", last_error());
    let message = last_error();
    assert!(
        message.contains("base"),
        "the refusal names the missing base: {message}"
    );
    assert_eq!(record_count(f.blocks), 0, "no block row");
    assert_eq!(record_count(f.subs), 0);
    assert_eq!(
        record_count(f.addr_map_table),
        1,
        "no Address Map row invented"
    );
    let mut events = 0i32;
    assert_eq!(unsafe { gn_event_count(f.bm, &mut events, 0) }, GN_OK);
    assert_eq!(events, 0);
}

#[test]
fn c11_add_block_refuses_an_occupied_or_duplicate_key() {
    let f = Fixture::new();
    let block = Block::new("C11_DUP", f.start_key(0xc000), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    // Two subs claiming the same explicit key.
    let two = [
        sub_row(0, UNINITIALIZED, 0x10, 0, 0, 0),
        sub_row(0, UNINITIALIZED, 0x10, 0x10, 0, 0),
    ];
    let (rc, _, _) = add_block(&f, &block.row(), &two, 0, &[55, 55]);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "duplicate sub key: {}", last_error());

    // The first add succeeds; the same explicit block key is then occupied.
    let (rc, _, _) = add_block(&f, &block.row(), &subs, 77, &[]);
    assert_eq!(rc, GN_OK, "first add: {}", last_error());
    let (rc, _, _) = add_block(&f, &block.row(), &subs, 77, &[]);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "occupied key: {}", last_error());
    assert_eq!(record_count(f.blocks), 1, "the refused add wrote no row");
    assert_eq!(record_count(f.subs), 1);
}

// ---- 7. request / result struct contract -------------------------------

#[test]
fn c11_add_block_accepts_an_exact_output_capacity() {
    let f = Fixture::new();
    let start = 0xd000;
    let block = Block::new("C11_CAP_EXACT", f.start_key(start), 0x20);
    let subs = [
        sub_row(0, UNINITIALIZED, 0x10, 0, 0, 0),
        sub_row(0, UNINITIALIZED, 0x10, 0x10, 0, 0),
    ];
    let outcome = add_block_sized(&f, &block.row(), &subs, 0, &[], 2);
    assert_eq!(outcome.rc, GN_OK, "exact capacity: {}", last_error());
    assert_eq!(outcome.res.block_id, 4097);
    assert_eq!(outcome.res.sub_count, 2);
    assert_eq!(outcome.keys.len(), 2);
    assert_eq!(record_count(f.blocks), 1);
    assert_eq!(record_count(f.subs), 2);
    assert_eq!(f.find(start).found, 1);
}

#[test]
fn c11_add_block_rejects_a_short_output_capacity_before_writing() {
    let f = Fixture::new();
    let start = 0xd100;
    let before_addr = record_count(f.addr_map_table);
    let block = Block::new("C11_CAP_SHORT", f.start_key(start), 0x20);
    let subs = [
        sub_row(0, UNINITIALIZED, 0x10, 0, 0, 0),
        sub_row(0, UNINITIALIZED, 0x10, 0x10, 0, 0),
    ];
    let outcome = add_block_sized(&f, &block.row(), &subs, 0, &[], 1);
    assert_eq!(
        outcome.rc,
        GN_E_BUFFER_TOO_SMALL,
        "short capacity: {}",
        last_error()
    );
    assert_eq!(outcome.res.block_id, -1);
    assert_eq!(
        outcome.res.sub_count, 2,
        "the result reports the required capacity"
    );
    assert_eq!(record_count(f.blocks), 0, "no block row");
    assert_eq!(record_count(f.subs), 0, "no sub row");
    assert_eq!(
        record_count(f.addr_map_table),
        before_addr,
        "no Address Map row"
    );
    assert!(
        f.block_added_events().is_empty(),
        "a capacity refusal emits no event"
    );
    assert_eq!(f.find(start).found, 0, "no projection entry");
}

#[test]
fn c11_add_block_rejects_undersized_structures_without_writing() {
    let f = Fixture::new();
    let start = 0xd200;
    let block = Block::new("C11_SIZE", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let mut keys = [0i64; 1];

    // req.size = 87 is below the 88-byte minimum.
    let mut req = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    req.size = 87;
    let (rc, res) = call_req(f.bm, &req);
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "req.size 87: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));
    assert_eq!(record_count(f.blocks), 0);
    assert_eq!(record_count(f.subs), 0);
    assert!(f.block_added_events().is_empty());
    assert_eq!(f.find(start).found, 0);

    // res.size = 15: not even the fail-closed -1/0 may be written.
    let req = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);
    let mut res = GnMemAddBlockRes {
        size: 15,
        block_id: 12345,
        sub_count: 12345,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(f.bm, &req, &mut res) };
    assert_eq!(rc, GN_E_ILLEGAL_ARG, "res.size 15: {}", last_error());
    assert_eq!(
        (res.block_id, res.sub_count),
        (12345, 12345),
        "an undersized result is untouched"
    );
    assert_eq!(record_count(f.blocks), 0);
    assert_eq!(record_count(f.subs), 0);
    assert_eq!(f.find(start).found, 0);
}

#[test]
fn c11_add_block_rejects_a_bad_handle_without_writing() {
    let f = Fixture::new();
    let start = 0xd300;
    let block = Block::new("C11_BAD_BM", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let mut keys = [0i64; 1];
    let req = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);

    let (rc, res) = call_req(0, &req);
    assert_eq!(rc, GN_E_BAD_HANDLE, "bm=0: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    // A disposed handle is a tombstone (-100). `gn_bmgr_close` alone keeps the
    // shared `with_bm` contract's GN_E_CLOSED (-3); this export does not remap
    // it (see the evidence report's spec-conflict note).
    let mut temp = 0u64;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut temp),
        GN_OK,
        "temp manager: {}",
        last_error()
    );
    assert_eq!(gn_bmgr_dispose(temp), GN_OK);
    let (rc, res) = call_req(temp, &req);
    assert_eq!(rc, GN_E_BAD_HANDLE, "disposed handle: {}", last_error());
    assert_eq!((res.block_id, res.sub_count), (-1, 0));

    assert_eq!(record_count(f.blocks), 0, "no block row");
    assert_eq!(record_count(f.subs), 0, "no sub row");
    assert!(
        f.block_added_events().is_empty(),
        "a bad handle emits no event"
    );
    assert_eq!(f.find(start).found, 0, "no projection entry");
}

#[test]
fn c11_add_block_rejects_mismatched_table_handles_before_writing() {
    let f = Fixture::new();
    let start = 0xd400;
    let before_addr = record_count(f.addr_map_table);
    let block = Block::new("C11_TABLE", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let mut keys = [0i64; 1];
    let mut req = request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1);

    // The `Address Map` handle is the one the kernel reads before its first
    // write. Binding either row table in its place keeps the pre-change
    // `scan_table` golden: an empty table has no base row, so the call is -4
    // with zero writes.
    for wrong in [f.blocks, f.subs] {
        req.addr_map_table = wrong;
        let (rc, res) = call_req(f.bm, &req);
        assert_eq!(
            rc,
            GN_E_ILLEGAL_ARG,
            "addr_map_table={wrong:#x}: {}",
            last_error()
        );
        assert_eq!((res.block_id, res.sub_count), (-1, 0));
        assert!(
            last_error().contains("base"),
            "the refusal names the missing base"
        );
        assert_eq!(record_count(f.blocks), 0, "no block row");
        assert_eq!(record_count(f.subs), 0, "no sub row");
        assert_eq!(record_count(f.addr_map_table), before_addr);
        assert!(f.block_added_events().is_empty());
        assert_eq!(f.find(start).found, 0);
    }
}

#[repr(C)]
struct FutureReq {
    req: GnMemAddBlockReq,
    tail: u64,
}

#[repr(C)]
struct FutureRes {
    res: GnMemAddBlockRes,
    tail: u64,
}

#[test]
fn c11_add_block_ignores_fields_beyond_the_known_sizes() {
    let f = Fixture::new();
    let start = 0xd500;
    let block = Block::new("C11_FUTURE", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let mut keys = [0i64; 1];
    let mut future = FutureReq {
        req: request(&f, &block.row(), &subs, 0, &[], keys.as_mut_ptr(), 1),
        tail: 0xa5a5_5a5a_dead_beef,
    };
    future.req.size = 96; // a future version appended 8 bytes
    let mut res = FutureRes {
        res: GnMemAddBlockRes {
            size: 24, // a future version appended 8 bytes, not the root pair
            block_id: 12345,
            sub_count: 12345,
            reserved: 0,
            out_root: [777, 888],
        },
        tail: 0x5a5a_a5a5_beef_dead,
    };
    let rc = unsafe {
        gn_mem_struct_add_block(
            f.bm,
            &future.req as *const GnMemAddBlockReq,
            &mut res.res as *mut GnMemAddBlockRes,
        )
    };
    assert_eq!(rc, GN_OK, "future size: {}", last_error());
    assert_eq!(
        (res.res.block_id, res.res.sub_count),
        (4097, 1),
        "only the first 88/24 bytes are read or written"
    );
    assert_eq!(
        res.res.out_root,
        [777, 888],
        "a 24-byte result does not cover out_root, so the roots are not written"
    );
    assert_eq!(
        res.tail, 0x5a5a_a5a5_beef_dead,
        "the result tail is untouched"
    );
    assert_eq!(
        future.tail, 0xa5a5_5a5a_dead_beef,
        "the request tail is only read as far as size 88"
    );
    assert_eq!(record_count(f.blocks), 1);
    assert_eq!(record_count(f.subs), 1);
}

// ---- 10. the appended root pair (out_root) -------------------------------

/// One add whose result is the full 32-byte struct, so `out_root` comes back.
fn add_block_with_roots(
    f: &Fixture,
    row: *const GnMemBlockRowV3,
    subs: &[GnMemSubRowV3],
) -> (i32, GnMemAddBlockRes, Vec<i64>) {
    let mut keys = vec![0i64; subs.len()];
    let req = request(f, row, subs, 0, &[], keys.as_mut_ptr(), subs.len() as u32);
    let mut res = GnMemAddBlockRes {
        size: 32,
        block_id: -1,
        sub_count: 0,
        reserved: 0,
        out_root: [-1; 2],
    };
    let rc = unsafe { gn_mem_struct_add_block(f.bm, &req, &mut res) };
    (rc, res, keys)
}

/// Open one extra handle on an existing table root. The memory-map `Table` does
/// exactly this on reopen (`NativeTableStorage.tryOpen(table, bmgr, root,
/// schema)`), so it is also the cheapest way to ask "does this root name the
/// tree the write produced?".
fn open_at_root(f: &Fixture, root: i64, fields: &[u8]) -> u64 {
    let mut table = 0u64;
    assert_eq!(
        gn_table_open(
            f.bm,
            i32::try_from(root).expect("root fits a buffer id"),
            3,
            3,
            fields.as_ptr(),
            fields.len() as i32,
            &mut table,
        ),
        GN_OK,
        "open at root {root}: {}",
        last_error()
    );
    table
}

/// The root pair the add publishes must name the tree each row table is on, row
/// for row: the shell writes those two values into the master `TableRecord`, and
/// a reopen reads the tables back through them.
#[test]
fn c11_add_block_reports_the_root_the_row_tables_are_on() {
    let f = Fixture::new();
    let start = 0xd600;
    let block = Block::new("C11_ROOT", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];
    let (rc, res, keys) = add_block_with_roots(&f, &block.row(), &subs);
    assert_eq!(rc, GN_OK, "add: {}", last_error());
    assert_eq!(res.sub_count, 1);
    let blocks_root = res.out_root[GN_MEM_ROW_ROOT_BLOCKS];
    let subs_root = res.out_root[GN_MEM_ROW_ROOT_SUBS];
    assert!(
        blocks_root >= 0,
        "the block table must publish a real root, got {blocks_root}"
    );
    assert!(
        subs_root >= 0,
        "the sub table must publish a real root, got {subs_root}"
    );

    // What the row bodies are, read through the fixture's own handles.
    let block_body = read_body(f.blocks, i64::from(res.block_id)).expect("block row");
    let sub_body = read_body(f.subs, keys[0]).expect("sub row");

    // ... and what the same rows are when the tables are opened on the roots the
    // add reported. Equal count and equal bytes is the whole contract: the root
    // pair is the table's tree, not a snapshot of an earlier one.
    let blocks_at_root = open_at_root(&f, blocks_root, &BLOCK_FIELDS);
    let subs_at_root = open_at_root(&f, subs_root, &SUB_FIELDS);
    assert_eq!(
        record_count(blocks_at_root),
        record_count(f.blocks),
        "the published block root must see every block row"
    );
    assert_eq!(
        record_count(subs_at_root),
        record_count(f.subs),
        "the published sub root must see every sub row"
    );
    assert_eq!(
        read_body(blocks_at_root, i64::from(res.block_id)),
        Some(block_body),
        "the published block root must return the same row body"
    );
    assert_eq!(
        read_body(subs_at_root, keys[0]),
        Some(sub_body),
        "the published sub root must return the same row body"
    );
    unsafe {
        assert_eq!(gn_table_close(blocks_at_root), GN_OK);
        assert_eq!(gn_table_close(subs_at_root), GN_OK);
    }
}

/// The root pair moves with the write: `-1` (the root of an empty table, which
/// is what the master record holds before the add) becomes the written root, and
/// the same tables report `-1` again once their only row is deleted. That is the
/// `gn_table_put` root rule the add now publishes instead of discarding.
#[test]
fn c11_add_block_moves_the_root_from_the_entry_root_to_the_written_one() {
    let f = Fixture::new();
    let start = 0xd700;
    let block = Block::new("C11_ROOT_MOVE", f.start_key(start), 0x20);
    let subs = [sub_row(0, UNINITIALIZED, 0x20, 0, 0, 0)];

    // Before: both row tables are empty, so the root the caller holds is -1
    // (header: "an empty table is -1") and neither table has a row.
    assert_eq!(record_count(f.blocks), 0);
    assert_eq!(record_count(f.subs), 0);

    let (rc, res, keys) = add_block_with_roots(&f, &block.row(), &subs);
    assert_eq!(rc, GN_OK, "add: {}", last_error());

    // After: the pair is the written root, not the -1 the caller held.
    let blocks_root = res.out_root[GN_MEM_ROW_ROOT_BLOCKS];
    let subs_root = res.out_root[GN_MEM_ROW_ROOT_SUBS];
    assert_ne!(
        (blocks_root, subs_root),
        (-1, -1),
        "a successful add can not report the empty-table root"
    );

    // The tables really are on those roots: deleting their only row takes each
    // back to the empty root -1, which can only happen if the row was in the
    // tree the add published.
    let mut root_after_delete = -1i32;
    let mut deleted = 0u8;
    assert_eq!(
        unsafe {
            gn_table_delete(
                f.blocks,
                i64::from(res.block_id),
                &mut root_after_delete,
                &mut deleted,
            )
        },
        GN_OK,
        "delete block row: {}",
        last_error()
    );
    assert_eq!(deleted, 1);
    assert_eq!(
        root_after_delete, -1,
        "the published block root held exactly that row"
    );
    assert_eq!(
        unsafe { gn_table_delete(f.subs, keys[0], &mut root_after_delete, &mut deleted) },
        GN_OK,
        "delete sub row: {}",
        last_error()
    );
    assert_eq!(deleted, 1);
    assert_eq!(
        root_after_delete, -1,
        "the published sub root held exactly that row"
    );
}
