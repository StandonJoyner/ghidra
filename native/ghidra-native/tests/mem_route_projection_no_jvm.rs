//! C2 B2 (K01/K05): the two append-only downcalls that take the read-routing
//! decision and the span-key derivation out of the Java shell.
//!
//! * K01 — `gn_mem_route_probe`: the four meanings `gn_mem_get_into`'s `-12`
//!   merges (uninitialized / mapped with no side state / FileBytes with no chain
//!   window / the two late `plan_spans` refusals), published as one verdict.
//! * K05 — `gn_mem_set_span_projection`: the per-span key ranges, derived from
//!   the address map snapshot the shell bound and the span lengths of the image
//!   the shell just attached.
//!
//! Every case is a **two-sided check**:
//!
//! * the routing cases compare the kernel verdict with the Java decision
//!   transcribed line by line from `MemoryBlockDBBase.isNativeReadAvailable`
//!   (`:710-722`) and `canRouteToNative` (`:740-762`) — including the one
//!   documented difference (the Java gate is per block head, the kernel's is per
//!   range);
//! * the projection cases compare the stored key ranges with
//!   `gn_addr_map_encode` on the same snapshot — the very downcall Java's
//!   `AddressMapDB.getKey` reaches through — so a rank lookup, an offset sum or
//!   the `+1` on the high key cannot drift unnoticed.
//!
//! The Java transcription is not production code: it is the oracle these
//! exports have to agree with.

#![allow(unused_unsafe)]

use ghidra_native::db::ffi_address_map::{gn_addr_map_close, gn_addr_map_encode, gn_addr_map_open};
use ghidra_native::db::ffi_bmgr::gn_bmgr_open;
use ghidra_native::db::ffi_chained::{gn_chained_create, gn_chained_put};
use ghidra_native::db::ffi_mem::{
    gn_mem_attach, gn_mem_bind_sources, gn_mem_initialized_iter, gn_mem_route_probe,
    gn_mem_set_file_bytes_chains, gn_mem_set_span_projection, GnMemFileBytesChain, GnMemInitSeg,
    GnMemSources, GnMemSpanRes, GnMemSub, GN_MEM_ROUTE_MAPPED_UNSUPPORTED, GN_MEM_ROUTE_NOT_SERVED,
    GN_MEM_ROUTE_NO_WINDOW, GN_MEM_ROUTE_SERVED, GN_MEM_ROUTE_UNINITIALIZED, GN_MEM_SOURCES_SIZE,
    GN_MEM_SPAN_NEEDS_BASE, GN_MEM_SPAN_NO_KEY, GN_MEM_SPAN_SIZE, GN_MEM_SPAN_STORED,
};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_MEM_BAD_HANDLE: i32 = -1;
const GN_MEM_ILLEGAL_ARG: i32 = -2;

/// `AddressSpace.TYPE_RAM` (`address_map::TYPE_RAM`).
const TYPE_RAM: i32 = 1;

/// The Java space id these cases bind at rank 0.
const SPACE: u32 = 7;

// Sub-block kinds, as `NativeMemoryView.SUB_KIND_*` names them.
const KIND_BYTE_MAPPED: u32 = 1;
const KIND_BUFFER: u32 = 2;
const KIND_UNINITIALIZED: u32 = 3;
const KIND_UNROUTED: u32 = 5;
const KIND_FILE_BYTES_LIVE: u32 = 6;

// ------------------------------------------------------------------ //
// Harness
// ------------------------------------------------------------------ //

fn fresh_handle() -> u64 {
    let mut bm: u64 = 0;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
        GN_OK
    );
    bm
}

fn chain(bm: u64, bytes: &[u8]) -> i32 {
    let mut id: i32 = -1;
    assert_eq!(
        gn_chained_create(bm, bytes.len() as i32, &mut id),
        GN_OK,
        "chained create failed"
    );
    assert_eq!(
        gn_chained_put(bm, id, 0, bytes.as_ptr(), bytes.len() as i32),
        GN_OK,
        "chained put failed"
    );
    id
}

fn sub(kind: u32, chain_id: i32, byte_len: i64, block_offset: u64) -> GnMemSub {
    GnMemSub {
        kind,
        chain_id,
        byte_len,
        block_offset,
        chain_base: 0,
    }
}

fn attach(bm: u64, block_id: i32, subs: &[GnMemSub]) {
    assert_eq!(
        unsafe { gn_mem_attach(bm, block_id, subs.as_ptr(), subs.len() as i32) },
        GN_OK,
        "attach of block {} failed",
        block_id
    );
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// `gn_mem_route_probe`, returning `(status, span_end)`.
fn probe(bm: u64, block_id: i32, offset: i64, len: i64) -> (u32, i64) {
    let mut status = u32::MAX;
    let mut span_end = -1i64;
    let rc = unsafe { gn_mem_route_probe(bm, block_id, offset, len, &mut status, &mut span_end) };
    assert_eq!(rc, GN_OK, "route probe failed: {}", last_error());
    (status, span_end)
}

/// One `AMAP` v1 snapshot: one 64-bit unsigned RAM space per entry, plus the
/// bases the shell would have persisted. Mirrors
/// `AddressMapDB.buildNativeSnapshot` (`:241-300`).
fn address_blob(bases: &[i64]) -> Vec<u8> {
    let mut blob = Vec::new();
    blob.extend_from_slice(b"AMAP");
    blob.extend_from_slice(&1u32.to_le_bytes()); // version
    blob.extend_from_slice(&0i64.to_le_bytes()); // base image offset
    blob.extend_from_slice(&0i32.to_le_bytes()); // default rank
    blob.extend_from_slice(&(-1i32).to_le_bytes()); // stack rank (none)
    blob.extend_from_slice(&0i64.to_le_bytes()); // stack min
    blob.extend_from_slice(&(-1i64).to_le_bytes()); // stack max
    blob.extend_from_slice(&1u32.to_le_bytes()); // space count
    blob.extend_from_slice(&(bases.len() as u32).to_le_bytes());
    blob.extend_from_slice(&0i32.to_le_bytes()); // rank
    blob.extend_from_slice(&TYPE_RAM.to_le_bytes());
    blob.extend_from_slice(&0u32.to_le_bytes()); // unsigned
    blob.extend_from_slice(&64i32.to_le_bytes()); // 64-bit space
    blob.extend_from_slice(&(-1i64).to_le_bytes()); // max offset
    blob.extend_from_slice(&0i64.to_le_bytes()); // min offset
    for base in bases {
        blob.extend_from_slice(&0i32.to_le_bytes()); // base rank
        blob.extend_from_slice(&0u32.to_le_bytes()); // base flags
        blob.extend_from_slice(&base.to_le_bytes());
    }
    blob
}

fn bind(bm: u64, blob: Option<&[u8]>, space_ids: &[i32]) {
    let (blob_ptr, blob_len) = blob.map_or((std::ptr::null(), 0), |bytes| {
        (bytes.as_ptr(), i32::try_from(bytes.len()).unwrap())
    });
    let specials = [0i32; 7];
    let sources = GnMemSources {
        size: GN_MEM_SOURCES_SIZE as u32,
        subs_root: -1,
        file_bytes_root: -1,
        addr_blob_len: blob_len,
        addr_blob: blob_ptr,
        space_ids_len: space_ids.len() as i32,
        special_ids_len: 7,
        space_ids: space_ids.as_ptr(),
        special_ids: specials.as_ptr(),
    };
    assert_eq!(
        unsafe { gn_mem_bind_sources(bm, &sources) },
        GN_OK,
        "bind: {}",
        last_error()
    );
}

/// `AddressMapDB.getKey(addr, false)` over the same snapshot, through the
/// address map's own downcall.
fn java_key(blob: &[u8], rank: i32, offset: i64) -> i64 {
    let mut handle = 0u64;
    assert_eq!(
        gn_addr_map_open(blob.as_ptr(), blob.len() as u32, &mut handle),
        GN_OK,
        "address map open: {}",
        last_error()
    );
    let mut key = 0i64;
    let mut status = -1i32;
    // index_op 1 = OP_MATCH (create = false), the same operation the projection
    // derives with.
    assert_eq!(
        gn_addr_map_encode(
            handle,
            rank,
            TYPE_RAM,
            offset,
            0,
            0,
            1,
            &mut key,
            &mut status
        ),
        GN_OK,
        "address map encode: {}",
        last_error()
    );
    assert_eq!(status, 0, "encode status {}", status);
    assert_eq!(gn_addr_map_close(handle), GN_OK);
    key
}

fn projection(
    bm: u64,
    block_id: i32,
    space_id: u32,
    base_offset: i64,
    perm: (u32, u32, u32),
) -> GnMemSpanRes {
    let mut out = GnMemSpanRes {
        size: GN_MEM_SPAN_SIZE as u32,
        status: u32::MAX,
        need_offset: -1,
        reserved: 0,
    };
    let rc = unsafe {
        gn_mem_set_span_projection(
            bm,
            block_id,
            space_id,
            base_offset,
            perm.0,
            perm.1,
            perm.2,
            &mut out,
        )
    };
    assert_eq!(rc, GN_OK, "span projection failed: {}", last_error());
    out
}

/// The initialized projection as the shell reads it back.
fn segments(bm: u64) -> Vec<GnMemInitSeg> {
    let mut total = 0u32;
    let mut written = 0u32;
    assert_eq!(
        unsafe { gn_mem_initialized_iter(bm, std::ptr::null_mut(), 0, &mut total, &mut written) },
        GN_OK,
        "initialized count: {}",
        last_error()
    );
    if total == 0 {
        return Vec::new();
    }
    let mut out = vec![
        GnMemInitSeg {
            key_lo: 0,
            key_hi: 0,
            off_lo: 0,
            off_hi: 0,
            space_id: 0,
            perm: 0,
            _pad: [0; 3],
            block_id: 0,
        };
        total as usize
    ];
    assert_eq!(
        unsafe { gn_mem_initialized_iter(bm, out.as_mut_ptr(), total, &mut total, &mut written) },
        GN_OK,
        "initialized fetch: {}",
        last_error()
    );
    out.truncate(written as usize);
    out
}

// ------------------------------------------------------------------ //
// K01: route probe
// ------------------------------------------------------------------ //

const BLOCK_BUFFER: i32 = 40;
const BLOCK_HOLE: i32 = 41;
const BLOCK_NO_WINDOW: i32 = 42;
const BLOCK_MAPPED: i32 = 43;
const BLOCK_FILE_BYTES: i32 = 44;

/// One handle carrying every routing shape these cases need:
/// * `BLOCK_BUFFER`: 16 `Buffer` bytes, fully served;
/// * `BLOCK_HOLE`: 8 `Buffer` bytes, 4 uninitialized, 8 `Buffer` — the shape
///   `MemBlockDBTest#testInitializedBlockAcrossSubBlocks` meets from the other end;
/// * `BLOCK_NO_WINDOW`: 4 `Buffer` bytes and an `Unrouted` tile (a `FileBytes`
///   span with no chain window);
/// * `BLOCK_MAPPED`: one `ByteMapped` sub-block with no registration;
/// * `BLOCK_FILE_BYTES`: 4 `Buffer` bytes and a written `FileBytes` layer.
fn routing_fixture() -> u64 {
    let bm = fresh_handle();
    let whole = chain(bm, &[0xA5; 16]);
    attach(bm, BLOCK_BUFFER, &[sub(KIND_BUFFER, whole, 16, 0)]);

    let head = chain(bm, &[0x11; 8]);
    let tail = chain(bm, &[0x22; 8]);
    attach(
        bm,
        BLOCK_HOLE,
        &[
            sub(KIND_BUFFER, head, 8, 0),
            sub(KIND_UNINITIALIZED, -1, 4, 8),
            sub(KIND_BUFFER, tail, 8, 12),
        ],
    );

    let window = chain(bm, &[0x33; 4]);
    attach(
        bm,
        BLOCK_NO_WINDOW,
        &[sub(KIND_BUFFER, window, 4, 0), sub(KIND_UNROUTED, -1, 4, 4)],
    );

    let mapped = chain(bm, &[0x44; 8]);
    attach(bm, BLOCK_MAPPED, &[sub(KIND_BYTE_MAPPED, mapped, 8, 0)]);

    let plain = chain(bm, &[0x55; 4]);
    let layer = chain(bm, &[0x66; 4]);
    attach(
        bm,
        BLOCK_FILE_BYTES,
        &[
            sub(KIND_BUFFER, plain, 4, 0),
            sub(KIND_FILE_BYTES_LIVE, layer, 4, 4),
        ],
    );
    bm
}

#[test]
fn a_buffer_block_is_served_with_the_whole_range() {
    let bm = routing_fixture();
    assert_eq!(probe(bm, BLOCK_BUFFER, 0, 16), (GN_MEM_ROUTE_SERVED, 16));
    assert_eq!(probe(bm, BLOCK_BUFFER, 3, 5), (GN_MEM_ROUTE_SERVED, 8));
    assert_eq!(
        probe(bm, BLOCK_BUFFER, 16, 4),
        (GN_MEM_ROUTE_SERVED, 20),
        "a probe past the block end resolves to no spans, like every read's clamp"
    );
}

#[test]
fn an_uninitialized_span_is_reported_at_its_own_offset() {
    let bm = routing_fixture();
    assert_eq!(
        probe(bm, BLOCK_HOLE, 0, 20),
        (GN_MEM_ROUTE_UNINITIALIZED, 8)
    );
    assert_eq!(
        probe(bm, BLOCK_HOLE, 6, 4),
        (GN_MEM_ROUTE_UNINITIALIZED, 8),
        "a window that straddles the hole is uninitialized whole"
    );
    assert_eq!(probe(bm, BLOCK_HOLE, 8, 1), (GN_MEM_ROUTE_UNINITIALIZED, 8));
    assert_eq!(probe(bm, BLOCK_HOLE, 0, 8), (GN_MEM_ROUTE_SERVED, 8));
    assert_eq!(
        probe(bm, BLOCK_HOLE, 12, 8),
        (GN_MEM_ROUTE_SERVED, 20),
        "the tail after the hole is served again"
    );
}

#[test]
fn an_unrouted_span_is_a_file_bytes_span_without_a_window() {
    let bm = routing_fixture();
    assert_eq!(
        probe(bm, BLOCK_NO_WINDOW, 0, 8),
        (GN_MEM_ROUTE_NO_WINDOW, 4)
    );
    assert_eq!(probe(bm, BLOCK_NO_WINDOW, 0, 4), (GN_MEM_ROUTE_SERVED, 4));
}

#[test]
fn a_mapped_span_without_a_registration_is_mapped_unsupported() {
    let bm = routing_fixture();
    assert_eq!(
        probe(bm, BLOCK_MAPPED, 0, 8),
        (GN_MEM_ROUTE_MAPPED_UNSUPPORTED, 0)
    );
}

#[test]
fn a_written_file_bytes_layer_needs_its_chain_record() {
    let bm = routing_fixture();
    assert_eq!(
        probe(bm, BLOCK_FILE_BYTES, 0, 8),
        (GN_MEM_ROUTE_NOT_SERVED, 4),
        "kind 6 without a layered-chain record was a -12 the shell walked across"
    );
    let record = GnMemFileBytesChain {
        layer: 0,
        original_chain_id: 0,
        layered_chain_id: 0,
        layer_size: 4,
    };
    // The record must name the chain the image holds; `chain()` handed out ids in
    // creation order, so ask the image back through the projection below instead
    // of guessing: attach a fresh block whose layer chain id is known.
    let bm = fresh_handle();
    let plain = chain(bm, &[0x77; 4]);
    let layer = chain(bm, &[0x88; 4]);
    attach(
        bm,
        BLOCK_FILE_BYTES,
        &[
            sub(KIND_BUFFER, plain, 4, 0),
            sub(KIND_FILE_BYTES_LIVE, layer, 4, 4),
        ],
    );
    let record = GnMemFileBytesChain {
        original_chain_id: layer,
        ..record
    };
    assert_eq!(
        unsafe { gn_mem_set_file_bytes_chains(bm, BLOCK_FILE_BYTES, &record, 1) },
        GN_OK,
        "set file bytes chains: {}",
        last_error()
    );
    assert_eq!(probe(bm, BLOCK_FILE_BYTES, 0, 8), (GN_MEM_ROUTE_SERVED, 8));
}

#[test]
fn the_first_decisive_span_wins_in_offset_order() {
    let bm = fresh_handle();
    let head = chain(bm, &[0x01; 4]);
    attach(
        bm,
        60,
        &[
            sub(KIND_UNINITIALIZED, -1, 4, 0),
            sub(KIND_UNROUTED, -1, 4, 4),
            sub(KIND_BUFFER, head, 4, 8),
        ],
    );
    // Java's walk stops at the first offending sub-block, so the verdict is the
    // hole, not the unrouted tile that follows it.
    assert_eq!(probe(bm, 60, 0, 12), (GN_MEM_ROUTE_UNINITIALIZED, 0));
    assert_eq!(probe(bm, 60, 4, 8), (GN_MEM_ROUTE_NO_WINDOW, 4));
    assert_eq!(probe(bm, 60, 8, 4), (GN_MEM_ROUTE_SERVED, 12));
}

#[test]
fn bad_arguments_and_detached_blocks_are_refused() {
    let bm = routing_fixture();
    let mut status = 0u32;
    let mut span_end = 0i64;
    let mut base = |bm: u64, offset: i64, len: i64| unsafe {
        gn_mem_route_probe(bm, BLOCK_BUFFER, offset, len, &mut status, &mut span_end)
    };
    assert_eq!(base(u64::MAX, 0, 1), GN_MEM_BAD_HANDLE);
    assert_eq!(base(bm, -1, 1), GN_MEM_ILLEGAL_ARG);
    assert_eq!(base(bm, 0, -1), GN_MEM_ILLEGAL_ARG);
    assert_eq!(
        unsafe { gn_mem_route_probe(bm, 999, 0, 1, &mut status, &mut span_end) },
        GN_MEM_ILLEGAL_ARG,
        "a block the manager never pushed is not attached"
    );
    assert_eq!(
        unsafe { gn_mem_route_probe(bm, BLOCK_BUFFER, 0, 1, std::ptr::null_mut(), &mut span_end) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_route_probe(bm, BLOCK_BUFFER, 0, 1, &mut status, std::ptr::null_mut()) },
        GN_MEM_ILLEGAL_ARG
    );
}

/// The Java decision, transcribed from `isNativeReadAvailable` (`:710-722`) and
/// `canRouteToNative` (`:740-762`) over the same image.
enum JavaRoute {
    /// `isNativeReadAvailable() && canRouteToNative(...)` — the kernel serves.
    Native,
    /// The block's first sub-block is neither initialized nor mapped, so Java
    /// never attempts the kernel for any read of this block.
    BlockHeadGate,
    /// The range touches an uninitialized sub-block: the Java walk owns it.
    WalkUninitialized,
    /// A `FileBytes` sub-block with no chain window: Java throws.
    ThrowNoWindow,
}

fn java_route(subs: &[(u32, i64, i64)], offset: i64, len: i64) -> JavaRoute {
    let head = subs[0].0;
    let initialized = head != KIND_UNINITIALIZED;
    let mapped = matches!(head, 0 | KIND_BYTE_MAPPED);
    if !initialized && !mapped {
        return JavaRoute::BlockHeadGate;
    }
    let mut index = subs.iter().position(|(_, block_offset, byte_len)| {
        *block_offset <= offset && offset < block_offset + byte_len
    });
    let end = offset + len;
    while let Some(i) = index {
        let (kind, block_offset, _) = subs[i];
        if block_offset >= end {
            break;
        }
        if kind == KIND_UNINITIALIZED || kind == 0 || kind == KIND_BYTE_MAPPED {
            // An uninitialized span is the walk; a mapped span is served since C5d
            // (this fixture never registers one, so the kernel answers the other
            // way and that case is asserted separately).
            if kind == KIND_UNINITIALIZED {
                return JavaRoute::WalkUninitialized;
            }
        }
        if kind == KIND_UNROUTED {
            return JavaRoute::ThrowNoWindow;
        }
        index = if i + 1 < subs.len() {
            Some(i + 1)
        } else {
            None
        };
    }
    JavaRoute::Native
}

#[test]
fn the_verdict_matches_the_java_decision_over_a_sweep() {
    let bm = routing_fixture();
    let image = [
        (KIND_BUFFER, 0i64, 8i64),
        (KIND_UNINITIALIZED, 8, 4),
        (KIND_BUFFER, 12, 8),
    ];
    for offset in 0..20i64 {
        for len in 1..8i64 {
            let (status, _) = probe(bm, BLOCK_HOLE, offset, len);
            match java_route(&image, offset, len) {
                JavaRoute::Native => assert_eq!(
                    status, GN_MEM_ROUTE_SERVED,
                    "Java routes offset {} len {}, kernel said {}",
                    offset, len, status
                ),
                JavaRoute::WalkUninitialized => assert_eq!(
                    status, GN_MEM_ROUTE_UNINITIALIZED,
                    "Java walks offset {} len {}, kernel said {}",
                    offset, len, status
                ),
                JavaRoute::BlockHeadGate | JavaRoute::ThrowNoWindow => {
                    unreachable!("this image has an initialized head and no unrouted span")
                }
            }
        }
    }
}

#[test]
fn a_block_whose_head_is_a_hole_is_routed_per_range() {
    let bm = fresh_handle();
    let tail = chain(bm, &[0x99; 8]);
    attach(
        bm,
        61,
        &[
            sub(KIND_UNINITIALIZED, -1, 4, 0),
            sub(KIND_BUFFER, tail, 8, 4),
        ],
    );
    let image = [(KIND_UNINITIALIZED, 0i64, 4i64), (KIND_BUFFER, 4, 8)];
    // Documented difference (DESIGN §2.2/§7.1): Java's block-head gate sends
    // every read of this block to the walk; the kernel decides per range.
    assert!(matches!(java_route(&image, 4, 8), JavaRoute::BlockHeadGate));
    assert_eq!(probe(bm, 61, 4, 8), (GN_MEM_ROUTE_SERVED, 12));
    assert_eq!(probe(bm, 61, 0, 12), (GN_MEM_ROUTE_UNINITIALIZED, 0));
}

// ------------------------------------------------------------------ //
// K05: span projection
// ------------------------------------------------------------------ //

const BLOCK_PLAIN: i32 = 70;
const BLOCK_SPLIT: i32 = 71;
const BLOCK_HIGH: i32 = 72;

#[test]
fn span_keys_match_the_address_map_downcall() {
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let bytes = chain(bm, &[0xAB; 16]);
    attach(bm, BLOCK_PLAIN, &[sub(KIND_BUFFER, bytes, 16, 0)]);

    let result = projection(bm, BLOCK_PLAIN, SPACE, 0x1000, (1, 0, 1));
    assert_eq!(result.status, GN_MEM_SPAN_STORED);
    assert_eq!(result.need_offset, 0);

    let key_lo = java_key(&blob, 0, 0x1000);
    let key_hi = java_key(&blob, 0, 0x100F) + 1;
    let segs = segments(bm);
    assert_eq!(segs.len(), 1, "one Buffer span, one segment");
    assert_eq!(segs[0].key_lo, key_lo);
    assert_eq!(segs[0].key_hi, key_hi);
    assert_eq!(segs[0].off_lo, 0x1000);
    assert_eq!(segs[0].off_hi, 0x1010);
    assert_eq!(segs[0].space_id, SPACE);
    assert_eq!(segs[0].block_id, BLOCK_PLAIN);
    assert_eq!(
        segs[0].perm, 5,
        "read|execute as the kernel composes it (1 | 4)"
    );
}

#[test]
fn every_span_of_a_split_block_gets_its_own_key_range() {
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let first = chain(bm, &[0x01; 8]);
    let second = chain(bm, &[0x02; 8]);
    attach(
        bm,
        BLOCK_SPLIT,
        &[
            sub(KIND_BUFFER, first, 8, 0),
            sub(KIND_BUFFER, second, 8, 8),
        ],
    );
    let result = projection(bm, BLOCK_SPLIT, SPACE, 0x2000, (1, 1, 1));
    assert_eq!(result.status, GN_MEM_SPAN_STORED);
    let segs = segments(bm);
    assert_eq!(segs.len(), 2);
    assert_eq!(segs[0].key_lo, java_key(&blob, 0, 0x2000));
    assert_eq!(segs[0].key_hi, java_key(&blob, 0, 0x2007) + 1);
    assert_eq!(segs[1].key_lo, java_key(&blob, 0, 0x2008));
    assert_eq!(segs[1].key_hi, java_key(&blob, 0, 0x200F) + 1);
    assert_eq!(segs[0].perm, 7);
}

#[test]
fn an_unrouted_span_stays_out_of_the_projection() {
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let bytes = chain(bm, &[0x0C; 4]);
    attach(
        bm,
        BLOCK_PLAIN,
        &[sub(KIND_BUFFER, bytes, 4, 0), sub(KIND_UNROUTED, -1, 4, 4)],
    );
    let result = projection(bm, BLOCK_PLAIN, SPACE, 0x3000, (1, 0, 0));
    assert_eq!(result.status, GN_MEM_SPAN_STORED);
    let segs = segments(bm);
    assert_eq!(segs.len(), 1, "the unrouted tile never projects");
    assert_eq!(segs[0].off_lo, 0x3000);
    assert_eq!(segs[0].off_hi, 0x3004);
}

#[test]
fn a_boundary_in_an_unbased_key_window_asks_for_a_base() {
    // One base at offset 0 covers the first 4 GiB key window only.
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let bytes = chain(bm, &[0x0D; 16]);
    attach(bm, BLOCK_HIGH, &[sub(KIND_BUFFER, bytes, 16, 0)]);

    let high = 0x1_0000_0000i64;
    let result = projection(bm, BLOCK_HIGH, SPACE, high, (1, 0, 0));
    assert_eq!(
        result.status, GN_MEM_SPAN_NEEDS_BASE,
        "the second 4 GiB window has no base in this snapshot"
    );
    assert_eq!(result.need_offset, 0);
    assert!(segments(bm).is_empty(), "nothing is stored on a refusal");

    // The shell persists the base and re-binds the snapshot; the same push then
    // stores, and its keys are the address map's own answer.
    let blob = address_blob(&[0, high & !0xFFFF_FFFFi64]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let result = projection(bm, BLOCK_HIGH, SPACE, high, (1, 0, 0));
    assert_eq!(result.status, GN_MEM_SPAN_STORED);
    let segs = segments(bm);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].key_lo, java_key(&blob, 0, high));
    assert_eq!(segs[0].key_hi, java_key(&blob, 0, high + 15) + 1);
}

#[test]
fn no_snapshot_and_unknown_space_ids_have_no_key() {
    let bm = fresh_handle();
    let bytes = chain(bm, &[0x0E; 8]);
    attach(bm, BLOCK_PLAIN, &[sub(KIND_BUFFER, bytes, 8, 0)]);

    bind(bm, None, &[SPACE as i32]);
    assert_eq!(
        projection(bm, BLOCK_PLAIN, SPACE, 0x4000, (1, 0, 0)).status,
        GN_MEM_SPAN_NO_KEY,
        "no address map bound means no key, never a guess"
    );
    assert!(segments(bm).is_empty());

    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    assert_eq!(
        projection(bm, BLOCK_PLAIN, 99, 0x4000, (1, 0, 0)).status,
        GN_MEM_SPAN_NO_KEY,
        "a space id the shell never bound has no rank"
    );
    assert!(segments(bm).is_empty());
}

#[test]
fn bad_arguments_are_refused_before_anything_is_stored() {
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let bytes = chain(bm, &[0x0F; 8]);
    attach(bm, BLOCK_PLAIN, &[sub(KIND_BUFFER, bytes, 8, 0)]);

    let mut out = GnMemSpanRes {
        size: GN_MEM_SPAN_SIZE as u32,
        status: GN_MEM_SPAN_STORED,
        need_offset: 0,
        reserved: 0,
    };
    let call = |bm: u64, block_id: i32, space: u32, base: i64, out: *mut GnMemSpanRes| unsafe {
        gn_mem_set_span_projection(bm, block_id, space, base, 1, 0, 0, out)
    };
    assert_eq!(
        call(u64::MAX, BLOCK_PLAIN, SPACE, 0, &mut out),
        GN_MEM_BAD_HANDLE
    );
    assert_eq!(
        call(bm, BLOCK_PLAIN, SPACE, -1, &mut out),
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        call(bm, 999, SPACE, 0, &mut out),
        GN_MEM_ILLEGAL_ARG,
        "a block with no image has no spans to project"
    );
    assert_eq!(
        call(bm, BLOCK_PLAIN, SPACE, 0, std::ptr::null_mut()),
        GN_MEM_ILLEGAL_ARG
    );

    out.size = GN_MEM_SPAN_SIZE as u32 - 8;
    assert_eq!(
        call(bm, BLOCK_PLAIN, SPACE, 0, &mut out),
        GN_MEM_ILLEGAL_ARG,
        "a caller claiming a shorter result struct is refused"
    );
    assert!(segments(bm).is_empty());
}

#[test]
fn a_second_push_replaces_the_first() {
    let bm = fresh_handle();
    let blob = address_blob(&[0]);
    bind(bm, Some(&blob), &[SPACE as i32]);
    let bytes = chain(bm, &[0x10; 8]);
    attach(bm, BLOCK_PLAIN, &[sub(KIND_BUFFER, bytes, 8, 0)]);

    assert_eq!(
        projection(bm, BLOCK_PLAIN, SPACE, 0x5000, (1, 0, 0)).status,
        GN_MEM_SPAN_STORED
    );
    let first = segments(bm);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].off_lo, 0x5000);

    assert_eq!(
        projection(bm, BLOCK_PLAIN, SPACE, 0x6000, (0, 1, 0)).status,
        GN_MEM_SPAN_STORED
    );
    let second = segments(bm);
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].off_lo, 0x6000, "the last push wins");
    assert_eq!(second[0].perm, 2);
}
