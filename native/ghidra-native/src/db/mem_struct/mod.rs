//! T1 LS-1 U4 (A12): block-structure operations over the V3 row tables.
//!
//! `MemoryMapDB.split` / `.join` / `.convertToInitialized` /
//! `.convertToUninitialized` / `.removeBlock` mutate the *structure* of a block
//! (`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/`):
//! they rewrite the `Memory Blocks` row, insert/delete/rewrite `Sub Memory
//! Blocks` rows, cut or append the backing chains, and then tell the shell to
//! rebuild its block objects (`initializeBlocks` / `fireBlockChanged`).
//!
//! This module is that sequence as a plan/commit pair over the append-only ABI:
//!
//! * [`gn_mem_struct_plan`] reads the current rows, checks the Java
//!   preconditions (refusal text and order from the oracle), and returns a
//!   read-only description of every mutation, event and mirror action the
//!   commit will perform. Planning never writes a row, never opens a chain and
//!   never touches the block mirror.
//! * [`gn_mem_struct_commit`] re-verifies that the rows the plan was built from
//!   are still current, runs the chain operations (split/append/create+fill),
//!   writes the rows, deletes the rows, rebuilds or drops the mirror images and
//!   releases the chains the structure dropped. A plan is committed at most
//!   once.
//! * [`gn_mem_struct_abort`] drops an uncommitted plan.
//! * [`gn_mem_rebuild_from_tables`] is the `initializeBlocks()` half: it reloads
//!   every block image from the two tables (and detaches images whose block row
//!   is gone).
//!
//! The sub-block rows are authoritative; the planner reads them from the table
//! instead of trusting the caller's `GnMemStructBlockReq` payload, which is why
//! that struct only contributes its `block_id` here (a deviation from design
//! §4.2 recorded in `docs/programdb/evidence/rust-core/u4/CONTRACT.md`).
//!
//! No existing struct, export or error code changes: the only new codes are the
//! re-used `-2`, `-9`, `-14` and `-1`, and `GN_ABI_VERSION` stays `0x0001_0002`.

// The table and chain entrances are safe `extern "C"` functions; the `unsafe`
// blocks that remain around them mark the FFI boundary without taking a
// pointer, which is why the lint is allowed module-wide instead of being
// scattered as exceptions.
#![allow(unused_unsafe)]

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{LazyLock, Mutex};

use super::events::{
    GnMemEventDetail, GN_EVENT_NO_KEY, GN_EV_MEM_BLOCKS_JOINED, GN_EV_MEM_BLOCK_CHANGED,
    GN_EV_MEM_BLOCK_REMOVED, GN_EV_MEM_BLOCK_SPLIT, GN_EV_MEM_BYTES_CHANGED,
};
use super::ffi_bmgr::with_bm;
use super::ffi_chained::{
    gn_chained_append, gn_chained_close, gn_chained_create, gn_chained_delete, gn_chained_open,
    gn_chained_put, gn_chained_split,
};
use super::ffi_mem::{self, GnMemSub};
use super::ffi_table::{
    gn_table_delete, gn_table_get, gn_table_iter_close, gn_table_iter_next_page,
    gn_table_iter_open, gn_table_put,
};
use super::row_codec_memory::{
    gn_mem_decode_block_row_v3, gn_mem_decode_sub_row_v3, gn_mem_encode_block_row_v3,
    gn_mem_encode_sub_row_v3, GnMemBlockRowV3, GnMemSubRowV3, GN_E_BUFFER_TOO_SMALL,
    GN_MEM_BAD_ROW, GN_MEM_ILLEGAL_ARG,
};
use crate::{set_err, GN_E_INTERNAL, GN_OK};

/// `Memory.GBYTE` (`Memory.java:39-45`): the largest sub-block Java creates and
/// the ceiling the Buffer merge is compared against.
pub(crate) const GBYTE: i64 = 1 << 30;
/// `Memory.MAX_BLOCK_SIZE`: the largest block `convertToInitialized` accepts.
pub(crate) const MAX_BLOCK_SIZE: i64 = 16 * GBYTE;
/// Upper bound on the number of rows one plan may create (`MAX_SUBS` of the
/// row codec), so a corrupt length cannot turn into an unbounded row loop.
pub(crate) const MAX_SUBS: usize = 1 << 20;

/* ------------------------------------------------------------------ *
 * Operation / mutation / event / result ABI (design §4.1)
 * ------------------------------------------------------------------ */

/// `GnMemStructOp.kind` values, one per Java entry point.
pub const GN_MEM_STRUCT_SPLIT: u32 = 1;
pub const GN_MEM_STRUCT_JOIN: u32 = 2;
pub const GN_MEM_STRUCT_TO_INITIALIZED: u32 = 3;
pub const GN_MEM_STRUCT_TO_UNINITIALIZED: u32 = 4;
pub const GN_MEM_STRUCT_REMOVE: u32 = 5;

/// `GnMemStructMutation.op` values.
pub const GN_MEM_STRUCT_MUT_PUT_BLOCK: u32 = 1;
pub const GN_MEM_STRUCT_MUT_PUT_SUB: u32 = 2;
pub const GN_MEM_STRUCT_MUT_DELETE_BLOCK: u32 = 3;
pub const GN_MEM_STRUCT_MUT_DELETE_SUB: u32 = 4;

/// `GnMemStructMutation.key_kind` values.
pub const GN_MEM_STRUCT_KEY_EXISTING: u32 = 0;
pub const GN_MEM_STRUCT_KEY_FRESH_BLOCK: u32 = 1;
pub const GN_MEM_STRUCT_KEY_FRESH_SUB: u32 = 2;

/// `GnMemStructMutation.table` values.
pub const GN_MEM_STRUCT_TABLE_BLOCKS: u32 = 1;
pub const GN_MEM_STRUCT_TABLE_SUBS: u32 = 2;

/// `GnMemStructResult.mirror_action` values.
pub const GN_MEM_STRUCT_MIRROR_NONE: u8 = 0;
pub const GN_MEM_STRUCT_MIRROR_RELOAD: u8 = 1;
pub const GN_MEM_STRUCT_MIRROR_DETACH: u8 = 2;
pub const GN_MEM_STRUCT_MIRROR_RELOAD_BOTH: u8 = 3;
pub const GN_MEM_STRUCT_MIRROR_RELOAD_AND_DETACH_SECOND: u8 = 4;

/// `GnMemStructEvent.kind` values (provisional; U7 owns the real event ABI).
pub const GN_MEM_STRUCT_EVENT_SPLIT: u32 = 1;
pub const GN_MEM_STRUCT_EVENT_JOINED: u32 = 2;
pub const GN_MEM_STRUCT_EVENT_CHANGED: u32 = 3;
pub const GN_MEM_STRUCT_EVENT_BYTES_CHANGED: u32 = 4;
pub const GN_MEM_STRUCT_EVENT_REMOVED: u32 = 5;

/// Persisted `V3_SUB_TYPE_COL` values (`MemoryMapDBAdapterV3.java:54-58`).
pub(crate) const KIND_BIT_MAPPED: u8 = 0;
pub(crate) const KIND_BYTE_MAPPED: u8 = 1;
pub(crate) const KIND_BUFFER: u8 = 2;
pub(crate) const KIND_UNINITIALIZED: u8 = 3;
pub(crate) const KIND_FILE_BYTES: u8 = 4;

/// The `block_id` a plan-time event carries for the block a split creates; the
/// commit resolves it to the fresh key and reports it in `out_new_block`.
pub const GN_MEM_STRUCT_NEW_BLOCK: i32 = -1;

/// The overlay-chain encoding carried by the tail half of a split mapped
/// sub-block: its byte-ratio scheme (`data1`) and encoded source address
/// (`data2`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayTail {
    pub scheme: i32,
    pub encoded_address: i64,
}

/// Decode a persisted `ByteMappingScheme` integer into its `(m, s)` ratio
/// (`ByteMappingScheme.java:36-51`). Zero is the compatibility encoding of
/// 1:1; nonzero values pack `m` in bits 7..14 and `s` in bits 0..7, and only
/// `1 <= m <= s <= 127` is valid.
pub(crate) fn decode_byte_scheme(scheme: i32) -> Option<(i32, i32)> {
    if scheme == 0 {
        return Some((1, 1));
    }
    if scheme < 0 || scheme > 0x3fff {
        return None;
    }
    let m = (scheme >> 7) & 0x7f;
    let s = scheme & 0x7f;
    if m < 1 || s < 1 || m > s {
        return None;
    }
    Some((m, s))
}

/// Whether a persisted byte-mapping scheme decodes to 1:1
/// (`ByteMappingScheme.isOneToOneMapping` judges `s <= 1`). This accepts the
/// canonical on-disk 1:1 value `0` (`ByteMappedSubMemoryBlock` writes
/// `data1 == 0`, never `1`) and the non-canonical equivalent `129`.
pub fn is_one_to_one_byte_scheme(scheme: i32) -> bool {
    decode_byte_scheme(scheme).map_or(false, |(_, s)| s <= 1)
}

/// C4 overlay-chain encoder, shared by consumers that advance a persisted
/// mapped sub-row across a split (C4's `gn_mem_struct_plan` split and C5's
/// sub-block plans; design §2.7/§3.4, M-DEC-6). For a 1:1 byte-mapped row it
/// returns the canonical scheme `0` and the encoded source address advanced by
/// `advance_bytes` source bytes. Any other mapping is not representable by
/// this encoder and yields `None`, so callers keep their refusal. This surface
/// is Rust-internal only; no FFI was added.
pub fn encode_overlay_split_tail(
    kind: u8,
    scheme: i32,
    encoded_address: i64,
    advance_bytes: i64,
) -> Option<OverlayTail> {
    if kind != KIND_BYTE_MAPPED || !is_one_to_one_byte_scheme(scheme) {
        return None;
    }
    Some(OverlayTail {
        scheme: 0,
        encoded_address: encoded_address.saturating_add(advance_bytes),
    })
}

/// One structure operation. `split_offset` is only read by `SPLIT`,
/// `other_block_id` only by `JOIN`, `initial_value` only by
/// `TO_INITIALIZED`, `space_flags` only by `SPLIT` (bit 0 = OTHER overlay).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnMemStructOp {
    pub kind: u32,
    pub block_id: i32,
    pub other_block_id: i32,
    pub _pad: u32,
    pub split_offset: i64,
    pub initial_value: u8,
    pub space_flags: u8,
    pub _pad2: [u8; 6],
}

/// One row the commit writes or deletes, as data (not as a row body).
///
/// `key_kind` says whether `key` is a table key (`EXISTING`) or an index into
/// the caller's key pool (`FRESH_BLOCK` / `FRESH_SUB`); `block_id` is the parent
/// for a sub row (`NEW_BLOCK` while the parent key is still fresh);
/// `chain_id` is the backing chain a `Buffer` row will name, or `-1`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnMemStructMutation {
    pub op: u32,
    pub key_kind: u32,
    pub table: u32,
    pub block_id: i32,
    pub chain_id: i32,
    pub reserved: i32,
    pub key: i64,
    pub byte_len: i64,
    pub fill: u8,
    pub reserved2: [u8; 7],
}

/// One shell event the commit implies (`fireBlockSplit` &c.).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnMemStructEvent {
    pub kind: u32,
    pub block_id: i32,
    pub other_block_id: i32,
    pub reserved: i32,
    pub start: i64,
    pub length: i64,
}

/// One memory-domain event the commit publishes (U7 design §4.4), recorded at
/// plan time and resolved against the live block address facts only once every
/// kernel write has succeeded — the addresses are the *committed* ones, never
/// the caller's guess.
///
/// `table`, the key and both detail addresses are block references plus a
/// block-relative offset; [`EventBlock::Fresh`] means the block this plan
/// creates (a split's right half), whose id/address is only known at commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PlanMemEvent {
    kind: i32,
    table: EventBlock,
    key: EventBlock,
    key_off: i64,
    len: i32,
    addr1: EventBlock,
    addr1_off: i64,
    addr2: EventBlock,
    addr2_off: i64,
    block_id_old: EventBlock,
    block_id_new: EventBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EventBlock {
    /// The column does not apply (`0` for ids, `GN_EVENT_NO_KEY` for addresses).
    None,
    /// A persisted block id.
    Block(i32),
    /// The block the plan creates.
    Fresh,
}

pub(crate) const EMPTY_MEM_EVENT: PlanMemEvent = PlanMemEvent {
    kind: 0,
    table: EventBlock::None,
    key: EventBlock::None,
    key_off: 0,
    len: 0,
    addr1: EventBlock::None,
    addr1_off: 0,
    addr2: EventBlock::None,
    addr2_off: 0,
    block_id_old: EventBlock::None,
    block_id_new: EventBlock::None,
};

/// `gn_event.len` is an `i32` (`struct gn_event`); a block len beyond i32
/// cannot be expressed and saturates, exactly as `gn_event_poll` reports it.
fn event_len(len: i64) -> i32 {
    i32::try_from(len).unwrap_or(i32::MAX)
}

/// Plan result: an opaque plan handle plus the arrays the shell reads.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnMemStructResult {
    pub plan: u64,
    pub mutations: *const GnMemStructMutation,
    pub events: *const GnMemStructEvent,
    pub mutation_count: u32,
    pub event_count: u32,
    pub mirror_action: u8,
    pub rebuild: u8,
    pub state: u8,
    pub _pad: [u8; 5],
    pub new_block_id: i32,
    pub needed_keys: u32,
}

/// Caller's view of one involved block. Only `block_id` is authoritative; the
/// planner re-reads the row and the sub rows from the tables (see the module
/// docs). The payload is kept so the shell can pass the row it already holds
/// without a second call.
#[repr(C)]
pub struct GnMemStructBlockReq {
    pub block_id: i32,
    pub sub_count: i32,
    pub row: GnMemBlockRowV3,
    pub subs: *const GnMemSubRowV3,
    pub sub_keys: *const i64,
}

/// The planning request: the operation, the two table handles, the two blocks
/// and the caller's fresh-key pools. `gbyte` is `0` for the real 1 GiB (tests
/// pass a small value to keep the trace readable).
#[repr(C)]
pub struct GnMemStructPlanRequest {
    pub op: GnMemStructOp,
    pub blocks_table: u64,
    pub subs_table: u64,
    pub main: *const GnMemStructBlockReq,
    pub other: *const GnMemStructBlockReq,
    pub block_keys: *const i64,
    pub block_key_count: i32,
    pub sub_key_count: i32,
    pub sub_keys: *const i64,
    pub gbyte: i64,
}

/* ------------------------------------------------------------------ *
 * Plan model
 * ------------------------------------------------------------------ */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ParentRef {
    Existing(i64),
    Fresh(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyRef {
    Existing(i64),
    Fresh(u32),
}

pub(crate) struct PlannedBlock {
    key: KeyRef,
    name: Option<Vec<u8>>,
    comments: Option<Vec<u8>>,
    source: Option<Vec<u8>>,
    flags: u8,
    start: i64,
    length: i64,
    segment: i32,
}

pub(crate) struct PlannedSub {
    key: KeyRef,
    parent: ParentRef,
    row: GnMemSubRowV3,
    /// Index of the chain operation whose result becomes `row.data1`.
    chain_slot: Option<usize>,
    /// Chain a `FileBytes` row's window lives in, when the block already had an
    /// attached image (the V3 row only persists the fileBytes id + offset).
    fb_chain: Option<i32>,
}

pub(crate) enum ChainOp {
    Create { size: i64, fill: u8 },
    Split { chain: i32, offset: i32 },
    Append { dst: i32, src: i32 },
}

pub(crate) struct LoadedBlock {
    key: i64,
    name: Option<Vec<u8>>,
    comments: Option<Vec<u8>>,
    source: Option<Vec<u8>>,
    flags: u8,
    start: i64,
    length: i64,
    segment: i32,
    subs: Vec<(i64, GnMemSubRowV3)>,
    fb_chain: Option<i32>,
}

pub(crate) struct Plan {
    bm: u64,
    blocks_table: u64,
    subs_table: u64,
    block_keys: Vec<i64>,
    sub_keys: Vec<i64>,
    gbyte: i64,
    blocks: Vec<PlannedBlock>,
    subs: Vec<PlannedSub>,
    block_writes: Vec<usize>,
    sub_writes: Vec<usize>,
    block_deletes: Vec<(i64, i64)>,
    sub_deletes: Vec<(i64, i64)>,
    chain_ops: Vec<ChainOp>,
    chain_results: Vec<i32>,
    free_chains: Vec<i32>,
    snapshots: Vec<(u64, i64, Vec<u8>)>,
    mutations: Vec<GnMemStructMutation>,
    events: Vec<GnMemStructEvent>,
    /// U7: memory-domain events, in production order, published by the commit.
    mem_events: Vec<PlanMemEvent>,
    image_targets: Vec<(ParentRef, u8)>,
    mirror_action: u8,
    rebuild: u8,
    block_fresh_used: u32,
    sub_fresh_used: u32,
    new_block_fresh: Option<u32>,
    committed: bool,
}

pub(crate) static PLANS: LazyLock<Mutex<std::collections::HashMap<u64, Plan>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
pub(crate) static NEXT_PLAN: AtomicU64 = AtomicU64::new(1);

mod commit;
mod errors;
mod events;
mod ops;
mod plan;
mod plan_api;
mod rebuild;
mod tables;

pub use commit::*;
pub(crate) use errors::*;
pub(crate) use events::*;
pub use plan_api::*;
pub use rebuild::*;
pub(crate) use tables::*;

#[cfg(test)]
mod tests;
