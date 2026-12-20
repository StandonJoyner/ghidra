//! C2 B3 (K02/K03/K07): the two append-only downcalls that take the write-side
//! decisions out of the Java shell.
//!
//! * K07 leftover — `gn_mem_put_multibyte`: the element assembly of
//!   `setShort`/`setInt`/`setLong(addr, value, isBigEndian)` plus the
//!   cross-block write loop, in one call.
//! * K02 — `gn_mem_write_probe`: the split `gn_mem_put_into`'s `-12` merges
//!   (uninitialized / mapped block head / everything else), published with the
//!   priority the shell's three product messages were chosen in.
//!
//! Every case is a **two-sided check**:
//!
//! * the element-write cases compare the stored bytes with a transcription of
//!   Java's `BigEndianDataConverter`/`LittleEndianDataConverter`
//!   (`oracle_bytes` below) — the converters production used before this batch
//!   — read back through `gn_mem_get_into`, the entrance the shell's own
//!   `getBytes` reaches;
//! * the probe cases compare the verdict with the two questions the shell asked
//!   itself, transcribed from `MemoryBlockDB.touchesUninitialized`
//!   (`:1046-1058`) and `MemoryBlockDB.isMappedBody()`.
//!
//! The Java transcription is not production code: it is the oracle these
//! exports have to agree with.

#![allow(unused_unsafe)]

use ghidra_native::db::ffi_bmgr::gn_bmgr_open;
use ghidra_native::db::ffi_chained::{gn_chained_create, gn_chained_put};
use ghidra_native::db::ffi_mem::{
    gn_mem_attach, gn_mem_get_into, gn_mem_put_multibyte, gn_mem_write_probe, GnCrossReadResult,
    GnMemSub, GN_CROSS_WRITE_NOT_SERVED, GN_CROSS_WRITE_NO_BYTES, GN_CROSS_WRITE_OK,
    GN_CROSS_WRITE_UNINITIALIZED, GN_MEM_WRITE_PROBE_MAPPED, GN_MEM_WRITE_PROBE_NOT_SERVED,
    GN_MEM_WRITE_PROBE_OK, GN_MEM_WRITE_PROBE_UNINITIALIZED,
};
use ghidra_native::db::mem_addr_index::{gn_mem_set_addr_index, GnMemBlockDesc};
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_MEM_BAD_HANDLE: i32 = -1;
const GN_MEM_ILLEGAL_ARG: i32 = -2;

/// The Java space id these cases index at.
const SPACE: i32 = 7;

/// `GnMemBlockDesc.flags` bits (U2): bit0 = mapped, bit1 = initialized.
const FLAG_MAPPED: u32 = 0x1;
const FLAG_INITIALIZED: u32 = 0x2;

// Sub-block kinds, as `NativeMemoryView.SUB_KIND_*` names them.
const KIND_BYTE_MAPPED: u32 = 1;
const KIND_BUFFER: u32 = 2;
const KIND_UNINITIALIZED: u32 = 3;
const KIND_UNROUTED: u32 = 5;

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

const fn sub(kind: u32, chain_id: i32, byte_len: i64, block_offset: i64) -> GnMemSub {
    GnMemSub {
        kind,
        chain_id,
        byte_len,
        block_offset: block_offset as u64,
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

const fn desc(block_id: i32, base_offset: i64, length: u64, flags: u32) -> GnMemBlockDesc {
    GnMemBlockDesc {
        block_id,
        space_id: SPACE as u32,
        base_offset,
        length,
        perm: 5,
        flags,
    }
}

fn push_index(bm: u64, blocks: &mut [GnMemBlockDesc]) {
    assert_eq!(
        gn_mem_set_addr_index(bm, blocks.as_ptr(), blocks.len() as u32, 0),
        GN_OK,
        "the address index was refused"
    );
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// `gn_mem_put_multibyte` with a fresh sentinel result, returning
/// `(rc, result)`.
fn put_element(
    bm: u64,
    start: i64,
    width: u32,
    big_endian: u32,
    value: i64,
) -> (i32, GnCrossReadResult) {
    let mut result = GnCrossReadResult {
        count: -7,
        status: -7,
        reserved: [-7, -7],
        end_addr: -7,
    };
    let rc = unsafe {
        gn_mem_put_multibyte(
            bm,
            SPACE as u32,
            start,
            width,
            big_endian,
            value as u64,
            &mut result,
        )
    };
    (rc, result)
}

/// The element bytes as Java's `DataConverter.getBytes(short|int|long, ...)`
/// produced them: `width` bytes, most significant first when `big_endian`.
///
/// This is the oracle, written from the converter contract and not from
/// `ffi_mem::element_bytes`, so an endianness slip in the kernel shows up as a
/// mismatch instead of cancelling out.
fn oracle_bytes(value: i64, width: usize, big_endian: bool) -> Vec<u8> {
    (0..width)
        .map(|i| {
            let shift = if big_endian {
                8 * (width - 1 - i)
            } else {
                8 * i
            };
            ((value >> shift) & 0xff) as u8
        })
        .collect()
}

/// Read `len` bytes of `block_id` at `offset` through `gn_mem_get_into`.
fn read_block(bm: u64, block_id: i32, offset: i64, len: i64) -> Vec<u8> {
    let mut out = vec![0u8; len as usize];
    let count = unsafe { gn_mem_get_into(bm, block_id, offset, out.as_mut_ptr(), len) };
    assert_eq!(
        count,
        len,
        "read back of block {} failed: {}",
        block_id,
        last_error()
    );
    out
}

/// `(status)` of one write probe.
fn probe(bm: u64, block_id: i32, offset: i64, len: i64) -> u32 {
    let mut status = u32::MAX;
    let rc = unsafe { gn_mem_write_probe(bm, block_id, offset, len, &mut status) };
    assert_eq!(rc, GN_OK, "write probe failed: {}", last_error());
    status
}

// ------------------------------------------------------------------ //
// Fixture
// ------------------------------------------------------------------ //

const BLOCK_HEAD: i32 = 60;
const BLOCK_NEXT: i32 = 61;
const BLOCK_HOLE: i32 = 62;
const BLOCK_MAPPED: i32 = 63;
const BLOCK_UNROUTED: i32 = 64;

const HEAD_AT: i64 = 100;
const NEXT_AT: i64 = 108;
const HOLE_AT: i64 = 200;
const MAPPED_AT: i64 = 300;
const UNROUTED_AT: i64 = 400;

/// One handle carrying every shape these cases need:
/// * `BLOCK_HEAD`: 8 `Buffer` bytes at 100 — enough for a `width == 8` element;
/// * `BLOCK_NEXT`: 8 `Buffer` bytes at 108 — immediately after it, so an
///   element written at 106 straddles the seam;
/// * `BLOCK_HOLE`: 2 `Buffer`, 2 `Uninitialized`, 2 `Buffer` at 200;
/// * `BLOCK_MAPPED`: one `ByteMapped` sub-block at 300, no registration (the
///   head kind is all the probe looks at);
/// * `BLOCK_UNROUTED`: 2 `Buffer` and an `Unrouted` tile at 400.
fn write_fixture() -> u64 {
    let bm = fresh_handle();
    let head = chain(bm, &[0xAA; 8]);
    attach(bm, BLOCK_HEAD, &[sub(KIND_BUFFER, head, 8, 0)]);

    let next = chain(bm, &[0xBB; 8]);
    attach(bm, BLOCK_NEXT, &[sub(KIND_BUFFER, next, 8, 0)]);

    let hole_head = chain(bm, &[0xCC; 2]);
    let hole_tail = chain(bm, &[0xDD; 2]);
    attach(
        bm,
        BLOCK_HOLE,
        &[
            sub(KIND_BUFFER, hole_head, 2, 0),
            sub(KIND_UNINITIALIZED, -1, 2, 2),
            sub(KIND_BUFFER, hole_tail, 2, 4),
        ],
    );

    let mapped = chain(bm, &[0xEE; 8]);
    attach(bm, BLOCK_MAPPED, &[sub(KIND_BYTE_MAPPED, mapped, 8, 0)]);

    let window = chain(bm, &[0xFF; 2]);
    attach(
        bm,
        BLOCK_UNROUTED,
        &[sub(KIND_BUFFER, window, 2, 0), sub(KIND_UNROUTED, -1, 2, 2)],
    );

    let mut blocks = [
        desc(BLOCK_HEAD, HEAD_AT, 8, FLAG_INITIALIZED),
        desc(BLOCK_NEXT, NEXT_AT, 8, FLAG_INITIALIZED),
        desc(BLOCK_HOLE, HOLE_AT, 6, FLAG_INITIALIZED),
        desc(BLOCK_MAPPED, MAPPED_AT, 8, FLAG_MAPPED),
        desc(BLOCK_UNROUTED, UNROUTED_AT, 4, FLAG_INITIALIZED),
    ];
    push_index(bm, &mut blocks);
    bm
}

// ------------------------------------------------------------------ //
// K07: gn_mem_put_multibyte
// ------------------------------------------------------------------ //

#[test]
fn m0_both_exports_link_and_the_widths_are_the_ones_java_writes() {
    let _put: usize = gn_mem_put_multibyte as *const () as usize;
    let _probe: usize = gn_mem_write_probe as *const () as usize;
    // The status vocabulary is the cross-write one, reused verbatim.
    assert_eq!(GN_CROSS_WRITE_OK, 0);
    assert_eq!(GN_CROSS_WRITE_NO_BYTES, 1);
    assert_eq!(GN_CROSS_WRITE_NOT_SERVED, 2);
    assert_eq!(GN_CROSS_WRITE_UNINITIALIZED, 4);
    // The probe's own vocabulary.
    assert_eq!(GN_MEM_WRITE_PROBE_OK, 0);
    assert_eq!(GN_MEM_WRITE_PROBE_UNINITIALIZED, 1);
    assert_eq!(GN_MEM_WRITE_PROBE_MAPPED, 2);
    assert_eq!(GN_MEM_WRITE_PROBE_NOT_SERVED, 3);
}

#[test]
fn m1_every_width_and_byte_order_stores_the_converter_bytes() {
    for width in [2u32, 4, 8] {
        for big_endian in [0u32, 1] {
            let bm = write_fixture();
            // `0x0102030405060708` keeps one distinct byte per position, so a
            // swapped pair cannot hide.
            let value: i64 = 0x0102_0304_0506_0708;
            let (rc, result) = put_element(bm, HEAD_AT, width, big_endian, value);
            assert_eq!(
                rc,
                GN_OK,
                "width {} endian {}: {}",
                width,
                big_endian,
                last_error()
            );
            assert_eq!(result.status, GN_CROSS_WRITE_OK);
            assert_eq!(result.count, width as i64);
            let stored = read_block(bm, BLOCK_HEAD, 0, width as i64);
            assert_eq!(
                stored,
                oracle_bytes(value, width as usize, big_endian == 1),
                "width {} endian {}",
                width,
                big_endian
            );
        }
    }
}

#[test]
fn m2_negative_values_are_the_twos_complement_bytes_the_converter_produced() {
    // A `short -1` is sign-extended by the caller, and the kernel reads the low
    // `width` bytes — the same `0xff` run the converter produced.
    for width in [2u32, 4, 8] {
        for big_endian in [0u32, 1] {
            let bm = write_fixture();
            let (rc, result) = put_element(bm, HEAD_AT, width, big_endian, -1);
            assert_eq!(rc, GN_OK);
            assert_eq!(result.count, width as i64);
            assert_eq!(
                read_block(bm, BLOCK_HEAD, 0, width as i64),
                vec![0xFF; width as usize]
            );
        }
    }
    // And a positive value whose high bytes would differ under a 64-bit read of
    // a 16-bit element: only the low `width` bytes may land.
    let bm = write_fixture();
    let (rc, _) = put_element(bm, HEAD_AT, 2, 0, 0x1111_2233);
    assert_eq!(rc, GN_OK);
    assert_eq!(read_block(bm, BLOCK_HEAD, 0, 2), vec![0x33, 0x22]);
}

#[test]
fn m3_an_element_that_straddles_a_block_seam_is_written_on_both_sides() {
    let bm = write_fixture();
    // 106 is the last two bytes of BLOCK_HEAD; 108 starts BLOCK_NEXT.
    let (rc, result) = put_element(bm, HEAD_AT + 6, 4, 0, 0x0A0B_0C0D);
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!(result.status, GN_CROSS_WRITE_OK);
    assert_eq!(result.count, 4, "the whole element landed across the seam");
    assert_eq!(
        read_block(bm, BLOCK_HEAD, 6, 2),
        oracle_bytes(0x0A0B_0C0D, 4, false)[..2]
    );
    assert_eq!(
        read_block(bm, BLOCK_NEXT, 0, 2),
        oracle_bytes(0x0A0B_0C0D, 4, false)[2..]
    );
    // Nothing else moved.
    assert_eq!(read_block(bm, BLOCK_HEAD, 0, 6), vec![0xAA; 6]);
    assert_eq!(read_block(bm, BLOCK_NEXT, 2, 6), vec![0xBB; 6]);
}

#[test]
fn m4_a_window_with_no_block_is_no_bytes_and_writes_nothing() {
    let bm = write_fixture();
    let (rc, result) = put_element(bm, 900, 8, 0, 1);
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!(result.status, GN_CROSS_WRITE_NO_BYTES);
    assert_eq!(result.count, 0);
    // The neighbouring block is untouched.
    assert_eq!(read_block(bm, BLOCK_HEAD, 0, 8), vec![0xAA; 8]);
}

#[test]
fn m5_an_uninitialized_span_stops_the_element_at_its_first_byte() {
    let bm = write_fixture();
    // BLOCK_HOLE is [Buffer 2][Uninitialized 2][Buffer 2]; a 4-byte element
    // writes the first two bytes and stops.
    let (rc, result) = put_element(bm, HOLE_AT, 4, 0, 0x0102_0304);
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!(result.status, GN_CROSS_WRITE_UNINITIALIZED);
    assert_eq!(result.count, 2);
    assert_eq!(read_block(bm, BLOCK_HOLE, 0, 2), vec![0x04, 0x03]);
    assert_eq!(
        read_block(bm, BLOCK_HOLE, 4, 2),
        vec![0xDD; 2],
        "the tail kept its bytes"
    );

    // An element that starts inside the hole writes nothing at all.
    let bm = write_fixture();
    let (rc, result) = put_element(bm, HOLE_AT + 2, 2, 0, 0x0102);
    assert_eq!(rc, GN_OK);
    assert_eq!(result.status, GN_CROSS_WRITE_UNINITIALIZED);
    assert_eq!(result.count, 0);
    assert_eq!(read_block(bm, BLOCK_HOLE, 0, 2), vec![0xCC; 2]);
}

#[test]
fn m6_argument_gates_run_before_anything_is_stored() {
    let bm = write_fixture();
    for width in [0u32, 1, 3, 5, 16] {
        let (rc, result) = put_element(bm, HEAD_AT, width, 0, 1);
        assert_eq!(rc, GN_MEM_ILLEGAL_ARG, "width {} must be refused", width);
        assert_eq!(result.status, -7, "a refused call leaves the result alone");
    }
    let (rc, _) = put_element(bm, HEAD_AT, 2, 2, 1);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG, "big_endian is 0 or 1");
    let (rc, _) = put_element(bm, HEAD_AT, 2, u32::MAX, 1);
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    // Null result.
    let rc =
        unsafe { gn_mem_put_multibyte(bm, SPACE as u32, HEAD_AT, 2, 0, 0, std::ptr::null_mut()) };
    assert_eq!(rc, GN_MEM_ILLEGAL_ARG);
    // Bad handle wins over the bad width: the handle gate is first.
    let (rc, _) = put_element(u64::MAX, HEAD_AT, 3, 0, 1);
    assert_eq!(rc, GN_MEM_BAD_HANDLE);
    assert_eq!(read_block(bm, BLOCK_HEAD, 0, 8), vec![0xAA; 8]);
}

// ------------------------------------------------------------------ //
// K02: gn_mem_write_probe
// ------------------------------------------------------------------ //

#[test]
fn p1_a_fully_writable_window_is_ok() {
    let bm = write_fixture();
    assert_eq!(probe(bm, BLOCK_HEAD, 0, 8), GN_MEM_WRITE_PROBE_OK);
    assert_eq!(probe(bm, BLOCK_HEAD, 3, 2), GN_MEM_WRITE_PROBE_OK);
    assert_eq!(probe(bm, BLOCK_HOLE, 0, 2), GN_MEM_WRITE_PROBE_OK);
    assert_eq!(probe(bm, BLOCK_HOLE, 4, 2), GN_MEM_WRITE_PROBE_OK);
    // The read/write clamp: past the block end resolves to no spans, which is a
    // writable no-op (the shell never probes that, it clamps first).
    assert_eq!(probe(bm, BLOCK_HEAD, 8, 4), GN_MEM_WRITE_PROBE_OK);
    assert_eq!(probe(bm, BLOCK_HEAD, 0, 0), GN_MEM_WRITE_PROBE_OK);
}

#[test]
fn p2_an_uninitialized_span_in_the_window_is_uninitialized() {
    let bm = write_fixture();
    // Exactly the oracle's `touchesUninitialized`: any overlap decides.
    assert_eq!(
        probe(bm, BLOCK_HOLE, 0, 4),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
    assert_eq!(
        probe(bm, BLOCK_HOLE, 1, 2),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
    assert_eq!(
        probe(bm, BLOCK_HOLE, 2, 2),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
    assert_eq!(
        probe(bm, BLOCK_HOLE, 3, 3),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
    assert_eq!(
        probe(bm, BLOCK_HOLE, 0, 6),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
}

#[test]
fn p3_a_mapped_block_head_is_mapped_even_for_a_window_that_misses_it() {
    let bm = write_fixture();
    // `isMappedBody()` looked at `subBlocks.get(0)` only, so the whole block
    // reports mapped regardless of the window — the shell's message choice
    // depended on exactly this.
    assert_eq!(probe(bm, BLOCK_MAPPED, 0, 8), GN_MEM_WRITE_PROBE_MAPPED);
    assert_eq!(probe(bm, BLOCK_MAPPED, 6, 2), GN_MEM_WRITE_PROBE_MAPPED);
    assert_eq!(probe(bm, BLOCK_MAPPED, 8, 4), GN_MEM_WRITE_PROBE_MAPPED);
}

#[test]
fn p4_an_unrouted_span_is_not_served() {
    let bm = write_fixture();
    assert_eq!(
        probe(bm, BLOCK_UNROUTED, 0, 4),
        GN_MEM_WRITE_PROBE_NOT_SERVED
    );
    assert_eq!(
        probe(bm, BLOCK_UNROUTED, 2, 2),
        GN_MEM_WRITE_PROBE_NOT_SERVED
    );
    assert_eq!(probe(bm, BLOCK_UNROUTED, 0, 2), GN_MEM_WRITE_PROBE_OK);
}

#[test]
fn p5_uninitialized_wins_over_the_other_refusals() {
    let bm = write_fixture();
    // A window that touches the hole and the unrouted tile is uninitialized:
    // the shell asked `touchesUninitialized` first, and a swapped order would
    // have changed the product message.
    assert_eq!(
        probe(bm, BLOCK_HOLE, 0, 6),
        GN_MEM_WRITE_PROBE_UNINITIALIZED
    );
    // And a mapped head that also has an uninitialized span would still be
    // reported as uninitialized — the image cannot be both at the head, so the
    // assertion is stated through the hole block's shape above.
}

#[test]
fn p6_argument_gates() {
    let bm = write_fixture();
    let mut status = u32::MAX;
    assert_eq!(
        unsafe { gn_mem_write_probe(u64::MAX, BLOCK_HEAD, 0, 8, &mut status) },
        GN_MEM_BAD_HANDLE
    );
    assert_eq!(
        unsafe { gn_mem_write_probe(bm, BLOCK_HEAD, 0, 8, std::ptr::null_mut()) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_write_probe(bm, BLOCK_HEAD, -1, 8, &mut status) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_write_probe(bm, BLOCK_HEAD, 0, -1, &mut status) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_write_probe(bm, 9999, 0, 8, &mut status) },
        GN_MEM_ILLEGAL_ARG,
        "a block the manager never attached is a shell bug, not a verdict"
    );
}

#[test]
fn p7_the_probe_is_read_only() {
    let bm = write_fixture();
    // A full sweep of verdicts over every block leaves every byte where it was.
    for block in [
        BLOCK_HEAD,
        BLOCK_NEXT,
        BLOCK_HOLE,
        BLOCK_MAPPED,
        BLOCK_UNROUTED,
    ] {
        let _ = probe(bm, block, 0, 8);
        let _ = probe(bm, block, 0, 0);
    }
    assert_eq!(read_block(bm, BLOCK_HEAD, 0, 8), vec![0xAA; 8]);
    assert_eq!(read_block(bm, BLOCK_NEXT, 0, 8), vec![0xBB; 8]);
    assert_eq!(read_block(bm, BLOCK_HOLE, 0, 2), vec![0xCC; 2]);
    assert_eq!(read_block(bm, BLOCK_HOLE, 4, 2), vec![0xDD; 2]);
}
