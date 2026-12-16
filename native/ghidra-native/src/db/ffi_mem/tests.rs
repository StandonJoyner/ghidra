// The brief's test bodies wrap each downcall in `unsafe {}` (FFI call
// shape). These entry points are safe `extern "C"` fns, so the wrapper is
// redundant; it is allowed rather than edited so the tests stay verbatim.
#![allow(unused_unsafe)]

use super::*;
use crate::db::ffi_bmgr::gn_bmgr_open;
use crate::db::ffi_chained::{
    gn_chained_close, gn_chained_create, gn_chained_get, gn_chained_put,
};
use std::ffi::CStr;

/// One ABI sub-block, spelled out, with `chain_base == 0` — the value a
/// `Buffer`, an `Uninitialized` or a mapped sub-block carries, and the one an
/// image that reads a whole chain from its first byte uses.
const fn sub(kind: u8, chain_id: i32, byte_len: i64, block_offset: i64) -> GnMemSub {
    sub_at(kind, chain_id, byte_len, block_offset, 0)
}

/// One ABI sub-block with an explicit `chain_base`: the window a `FileBytes`
/// segment occupies inside its layer's `originalBuffers[layer]` chain, i.e.
/// the segment's `fileBytesOffset`. `kind` stays a plain byte here (the
/// persisted `V3_SUB_TYPE_COL` value) and is widened once, in the literal.
const fn sub_at(
    kind: u8,
    chain_id: i32,
    byte_len: i64,
    block_offset: i64,
    chain_base: i64,
) -> GnMemSub {
    GnMemSub {
        kind: kind as u32,
        chain_id,
        byte_len,
        block_offset: block_offset as u64,
        chain_base: chain_base as u64,
    }
}

/// `byte_len` and `(chain_id, kind)` of the image stored for `block_id`, or
/// `None` when the manager has no such image.
///
/// Takes and releases the registry lock in one go, so a caller can never hold
/// it across a downcall (which locks the same mutex).
fn stored_image(bm: u64, block_id: i32) -> Option<(i64, Vec<(i32, u8)>)> {
    let registry = stores();
    let image = registry.get(&bm)?.images.get(&block_id)?;
    Some((
        image.byte_len(),
        image
            .sub_blocks()
            .iter()
            .map(|sub| (sub.chain_id, sub.kind as u8))
            .collect(),
    ))
}

/// Open a buffer manager the way the `ffi_chained` tests do and hand back its
/// handle unchanged: the mem ABI takes the full `u64` handle, `bm`.
///
/// The manager is left open for the lifetime of the test process (the same
/// way the other FFI test suites leave their managers to the test binary):
/// the mem ABI validates against it, so disposing it would invalidate the
/// handle under test.
fn fresh_handle() -> u64 {
    let mut bm: u64 = 0;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
        GN_OK
    );
    bm
}

/// `ID1`/`ID2` are block ids; `ID3` stays unattached.
const ID1: i32 = 1;
const ID2: i32 = 2;

/// The struct is the wire format: 32 bytes, 8-byte aligned, with the offsets
/// the Java client (`NativeMemoryView`) and the C header
/// (`include/ghidra_native_db.h`) both spell out. ABI `0x00010001` widened it
/// from the 24-byte v1.0 entry, and nothing but this test would notice a
/// field reordered behind `#[repr(C)]`.
#[test]
fn gn_mem_sub_layout_is_the_32_byte_wire_format() {
    use core::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnMemSub>(), 32, "GnMemSub is 32 bytes");
    assert_eq!(align_of::<GnMemSub>(), 8, "GnMemSub is 8-byte aligned");
    assert_eq!(offset_of!(GnMemSub, kind), 0);
    assert_eq!(offset_of!(GnMemSub, chain_id), 4);
    assert_eq!(offset_of!(GnMemSub, byte_len), 8);
    assert_eq!(offset_of!(GnMemSub, block_offset), 16);
    assert_eq!(offset_of!(GnMemSub, chain_base), 24);
}

/// The projection wire formats: `GnMemSpanKey` is two `i64`s;
/// `GnMemInitSeg` is 48 bytes with `space_id`/`perm`/`block_id` at
/// 32/36/40 — the offsets `NativeMemoryView` spells out.
#[test]
fn initialized_projection_layout_is_the_wire_format() {
    use core::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnMemSpanKey>(), 16);
    assert_eq!(align_of::<GnMemSpanKey>(), 8);
    assert_eq!(size_of::<GnMemInitSeg>(), 48);
    assert_eq!(align_of::<GnMemInitSeg>(), 8);
    assert_eq!(offset_of!(GnMemInitSeg, key_lo), 0);
    assert_eq!(offset_of!(GnMemInitSeg, key_hi), 8);
    assert_eq!(offset_of!(GnMemInitSeg, off_lo), 16);
    assert_eq!(offset_of!(GnMemInitSeg, off_hi), 24);
    assert_eq!(offset_of!(GnMemInitSeg, space_id), 32);
    assert_eq!(offset_of!(GnMemInitSeg, perm), 36);
    assert_eq!(offset_of!(GnMemInitSeg, block_id), 40);
}

fn zero_segs<const N: usize>() -> [GnMemInitSeg; N] {
    [GnMemInitSeg {
        key_lo: 0,
        key_hi: 0,
        off_lo: 0,
        off_hi: 0,
        space_id: 0,
        perm: 0,
        _pad: [0; 3],
        block_id: 0,
    }; N]
}

/// The projection serves Buffer and FileBytes spans of blocks carrying
/// both pushes, sorted by the opaque key Java computed; Uninitialized
/// spans and blocks without pushes are absent. Off ranges are plain
/// base-plus-offset arithmetic, keys pass through untouched.
#[test]
fn initialized_projection_serves_sorted_initialized_spans() {
    let h = fresh_handle();
    // ID1: Buffer(64) + Uninitialized(16) + FileBytes(32).
    attach_image(
        h,
        ID1,
        &[sub(2, 7, 64, 0), sub(3, -1, 16, 64), sub(4, 11, 32, 80)],
    );
    // ID2: Buffer(32) whose keys sort before ID1's.
    attach_image(h, ID2, &[sub(2, 8, 32, 0)]);
    assert_eq!(
        unsafe { gn_mem_set_block_addr(h, ID1, 3, 0x1000, 0b101) },
        0
    );
    assert_eq!(unsafe { gn_mem_set_block_addr(h, ID2, 3, 0x800, 0b001) }, 0);
    let keys1 = [
        GnMemSpanKey {
            key_lo: 1000,
            key_hi: 1064,
        },
        GnMemSpanKey {
            key_lo: 1064,
            key_hi: 1080,
        },
        GnMemSpanKey {
            key_lo: 1080,
            key_hi: 1112,
        },
    ];
    let keys2 = [GnMemSpanKey {
        key_lo: 500,
        key_hi: 532,
    }];
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, keys1.as_ptr(), 3) },
        0
    );
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID2, keys2.as_ptr(), 1) },
        0
    );

    // Count-only form.
    let (mut total, mut written) = (0u32, 0u32);
    assert_eq!(
        unsafe {
            gn_mem_initialized_iter(h, std::ptr::null_mut(), 0, &mut total, &mut written)
        },
        0
    );
    assert_eq!((total, written), (3, 0), "Buffer + FileBytes spans only");

    // Short buffer: written < total, still in sorted order.
    let mut out = zero_segs::<2>();
    assert_eq!(
        unsafe { gn_mem_initialized_iter(h, out.as_mut_ptr(), 2, &mut total, &mut written) },
        0
    );
    assert_eq!((total, written), (3, 2));
    assert_eq!(out[0].block_id, ID2);
    assert_eq!((out[0].key_lo, out[0].key_hi), (500, 532));
    assert_eq!((out[0].off_lo, out[0].off_hi), (0x800, 0x820));
    assert_eq!((out[0].space_id, out[0].perm), (3, 0b001));
    assert_eq!(out[1].block_id, ID1);
    assert_eq!(
        (out[1].key_lo, out[1].off_lo, out[1].off_hi),
        (1000, 0x1000, 0x1040)
    );
    assert_eq!(out[1].perm, 0b101);

    // Full fetch: the third segment is the FileBytes span at block
    // offset 80 (0x1050), off_hi past the Uninitialized hole.
    let mut out = zero_segs::<3>();
    assert_eq!(
        unsafe { gn_mem_initialized_iter(h, out.as_mut_ptr(), 3, &mut total, &mut written) },
        0
    );
    assert_eq!((total, written), (3, 3));
    assert_eq!((out[2].key_lo, out[2].key_hi), (1080, 1112));
    assert_eq!((out[2].off_lo, out[2].off_hi), (0x1050, 0x1070));
}

/// Every mirror mutation moves the generation, and a reload dropping
/// the pushed keys removes the block from the projection until Java
/// pushes again — stale ranges are never served.
#[test]
fn initialized_projection_generation_and_reload_clears_keys() {
    let h = fresh_handle();
    let total_of = |h: u64| {
        let (mut total, mut written) = (0u32, 0u32);
        assert_eq!(
            unsafe {
                gn_mem_initialized_iter(h, std::ptr::null_mut(), 0, &mut total, &mut written)
            },
            0
        );
        total
    };
    let gen_of = |h: u64| {
        let mut gen = 0u64;
        assert_eq!(unsafe { gn_mem_initialized_generation(h, &mut gen) }, 0);
        gen
    };
    assert_eq!(gen_of(h), 0, "a fresh handle sits at generation 0");
    let subs = [sub(2, 7, 64, 0)];
    attach_image(h, ID1, &subs);
    let after_attach = gen_of(h);
    assert!(after_attach > 0);
    assert_eq!(unsafe { gn_mem_set_block_addr(h, ID1, 0, 0, 0b010) }, 0);
    let keys = [GnMemSpanKey {
        key_lo: 42,
        key_hi: 106,
    }];
    assert_eq!(unsafe { gn_mem_set_span_keys(h, ID1, keys.as_ptr(), 1) }, 0);
    assert!(gen_of(h) > after_attach);
    assert_eq!(total_of(h), 1);

    assert_eq!(unsafe { gn_mem_reload(h, ID1, subs.as_ptr(), 1) }, 0);
    assert_eq!(total_of(h), 0, "reload clears the pushed keys");

    assert_eq!(unsafe { gn_mem_set_span_keys(h, ID1, keys.as_ptr(), 1) }, 0);
    assert_eq!(unsafe { gn_mem_set_block_addr(h, ID1, 0, 0, 0b010) }, 0);
    assert_eq!(total_of(h), 1);
    let before_detach = gen_of(h);
    assert_eq!(unsafe { gn_mem_detach(h, ID1) }, 0);
    assert_eq!(total_of(h), 0);
    assert!(gen_of(h) > before_detach);
}

/// Refusals store nothing: pushes need an attached block, perm is
/// three bits, base offsets are non-negative, key ranges are non-empty
/// and count-matched, and NULL outs are illegal (not crashes).
#[test]
fn initialized_projection_refuses_bad_arguments() {
    let h = fresh_handle();
    assert_eq!(
        unsafe { gn_mem_set_block_addr(h, ID1, 0, 0, 1) },
        GN_MEM_ILLEGAL_ARG,
        "facts for an unattached block are refused"
    );
    attach_image(h, ID1, &[sub(2, 7, 64, 0)]);
    assert_eq!(
        unsafe { gn_mem_set_block_addr(h, ID1, 0, 0, 8) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_set_block_addr(h, ID1, 0, -1, 1) },
        GN_MEM_ILLEGAL_ARG
    );
    let empty = [GnMemSpanKey {
        key_lo: 10,
        key_hi: 10,
    }];
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, empty.as_ptr(), 1) },
        GN_MEM_ILLEGAL_ARG
    );
    let two = [
        GnMemSpanKey {
            key_lo: 0,
            key_hi: 32,
        },
        GnMemSpanKey {
            key_lo: 32,
            key_hi: 64,
        },
    ];
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, two.as_ptr(), 2) },
        GN_MEM_ILLEGAL_ARG,
        "count must match the image entry count"
    );
    // R-M1 regression: an inflated `count` past the caller's real array
    // must be refused by the image check BEFORE any byte is copied — the
    // two-element array would be over-read if the copy came first. The
    // image above has one entry, so count=2 against a 2-element backing
    // store is legal as a slice but illegal as a claim; count=64 against
    // this [empty;1] backing store is the out-of-bounds case proper.
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, empty.as_ptr(), 64) },
        GN_MEM_ILLEGAL_ARG,
        "an inflated count is refused without touching the caller's array"
    );
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, empty.as_ptr(), u32::MAX) },
        GN_MEM_ILLEGAL_ARG,
        "a maximal count is refused the same way"
    );
    assert_eq!(
        unsafe { gn_mem_set_span_keys(h, ID1, std::ptr::null(), 1) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe { gn_mem_set_span_keys(u64::MAX, ID1, empty.as_ptr(), 1) },
        GN_MEM_BAD_HANDLE
    );
    assert_eq!(
        unsafe { gn_mem_initialized_generation(h, std::ptr::null_mut()) },
        GN_MEM_ILLEGAL_ARG
    );
    let (mut total, mut written) = (0u32, 0u32);
    assert_eq!(
        unsafe {
            gn_mem_initialized_iter(h, std::ptr::null_mut(), 4, &mut total, &mut written)
        },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe {
            gn_mem_initialized_iter(u64::MAX, std::ptr::null_mut(), 0, &mut total, &mut written)
        },
        GN_MEM_BAD_HANDLE
    );
}

#[test]
fn attach_reload_detach_roundtrip() {
    let h = fresh_handle();
    // 2 = Buffer, 3 = Uninitialized; both name no window inside a chain, so
    // `chain_base` is 0.
    let subs = [sub(2, 7, 64, 0), sub(3, -1, 16, 64)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, subs.as_ptr(), 2) }, 0);
    // The image is really there, decoded from the pushed array: 64 + 16 bytes,
    // two spans, and each span keeps its own kind and chain id.
    assert_eq!(
        stored_image(h, ID1),
        Some((80, vec![(7, 2), (-1, 3)])),
        "attach must store the decoded image for its block id"
    );
    assert_eq!(unsafe { gn_mem_reload(h, ID1, subs.as_ptr(), 2) }, 0);
    assert_eq!(
        stored_image(h, ID1),
        Some((80, vec![(7, 2), (-1, 3)])),
        "reload of the same layout must leave the same image"
    );
    assert_eq!(unsafe { gn_mem_detach(h, ID1) }, 0);
    assert_eq!(stored_image(h, ID1), None, "detach must drop the image");
    assert_eq!(unsafe { gn_mem_detach(h, ID1) }, 0); // idempotent
}

/// Images are keyed by the Java block id and live per manager handle: a
/// second block id does not overwrite the first, and a second manager does
/// not see either.
#[test]
fn attach_keys_images_by_block_id_and_manager() {
    let h = fresh_handle();
    let one = [sub(2, 7, 64, 0)];
    let two = [sub(0, 9, 32, 0), sub(4, 11, 32, 32)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, one.as_ptr(), 1) }, 0);
    assert_eq!(unsafe { gn_mem_attach(h, ID2, two.as_ptr(), 2) }, 0);
    assert_eq!(stored_image(h, ID1), Some((64, vec![(7, 2)])));
    assert_eq!(stored_image(h, ID2), Some((64, vec![(9, 0), (11, 4)])));

    let other = fresh_handle();
    assert_eq!(
        stored_image(other, ID1),
        None,
        "a different manager handle must not see this store"
    );
    assert_eq!(stored_image(h, 3), None, "no image for an unattached id");
}

/// A successful reload replaces the whole image, and a refused reload keeps
/// the previous one (Java calls reload after every structural change, so a
/// partial failure must not lose a block's layout).
#[test]
fn reload_replaces_the_image_and_keeps_it_on_refusal() {
    let h = fresh_handle();
    let before = [sub(2, 7, 64, 0), sub(3, -1, 16, 64)];
    let after = [sub(1, 11, 32, 0)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, before.as_ptr(), 2) }, 0);
    assert_eq!(stored_image(h, ID1), Some((80, vec![(7, 2), (-1, 3)])));

    assert_eq!(unsafe { gn_mem_reload(h, ID1, after.as_ptr(), 1) }, 0);
    assert_eq!(
        stored_image(h, ID1),
        Some((32, vec![(11, 1)])),
        "reload must replace the image, not merge or keep the old one"
    );

    // Refused reload (`count > 0` with a NULL array) changes nothing.
    assert_eq!(unsafe { gn_mem_reload(h, ID1, std::ptr::null(), 3) }, -2);
    assert_eq!(
        stored_image(h, ID1),
        Some((32, vec![(11, 1)])),
        "a refused reload must leave the previous image in place"
    );
}

/// An empty image is legal and its pointer is ignored; the block stays
/// attached with zero length.
#[test]
fn empty_image_is_legal_and_ignores_the_pointer() {
    let h = fresh_handle();
    let ignored = [sub(2, 7, 64, 0)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, ignored.as_ptr(), 0) }, 0);
    assert_eq!(stored_image(h, ID1), Some((0, vec![])));
}

/// The handle is checked before the arguments, so a dead handle never shows
/// up as a bad argument (and `detach` really does check it).
#[test]
fn handle_is_checked_before_arguments() {
    assert_eq!(
        unsafe { gn_mem_attach(u64::MAX, ID1, std::ptr::null(), 3) },
        -1
    );
    // Legal arguments, impossible handle: still `-1`.
    assert_eq!(
        unsafe { gn_mem_reload(u64::MAX, ID1, std::ptr::null(), 0) },
        -1
    );
    assert_eq!(unsafe { gn_mem_detach(u64::MAX, ID1) }, -1);
}

#[test]
fn attach_rejects_bad_arguments() {
    // `-1` is not a representable `u64` handle, so the brief's "impossible
    // handle" is spelled `u64::MAX`: slot `u32::MAX` was never allocated, so
    // `lookup_cell` refuses it exactly like a closed or disposed manager.
    assert_eq!(
        unsafe { gn_mem_attach(u64::MAX, ID1, std::ptr::null(), 0) },
        -1
    );
    assert_eq!(
        unsafe { gn_mem_attach(fresh_handle(), ID1, std::ptr::null(), 3) },
        -2
    );
}

/// Everything `decode_image` refuses is `-2`: a hole, an unknown kind, a
/// negative count and an absurd count. The last one must be refused before
/// the array is read (the array here holds a single element). Kind `5`
/// is not unknown any more — it is the wire-only `Unrouted` tile (J-M3);
/// kind `6` is the wire-only `FileBytesLive` tile (T1 LS-1 C2d); kind `7`
/// takes its place as the refusal probe.
#[test]
fn attach_rejects_bad_layouts_and_counts() {
    let h = fresh_handle();
    let holed = [sub(2, 7, 64, 0), sub(2, 8, 16, 80)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, holed.as_ptr(), 2) }, -2);
    assert_eq!(
        stored_image(h, ID1),
        None,
        "a refused layout stores nothing"
    );

    let unknown_kind = [sub(7, 7, 64, 0)];
    assert_eq!(
        unsafe { gn_mem_attach(h, ID1, unknown_kind.as_ptr(), 1) },
        -2
    );

    let one = [sub(2, 7, 64, 0)];
    assert_eq!(unsafe { gn_mem_attach(h, ID1, one.as_ptr(), -1) }, -2);
    assert_eq!(
        unsafe { gn_mem_attach(h, ID1, one.as_ptr(), MAX_SUBS as i32 + 1) },
        -2,
        "a count above MAX_SUBS must be refused before the array is read"
    );
    assert_eq!(stored_image(h, ID1), None);
}

/* -------------------------------------------------------------- *
 * Read path (Task 3)
 * -------------------------------------------------------------- */

/// The `byte_len` of the image for `block_id`, or `None` when unattached.
///
/// Used by the read tests to prove a read did not mutate the image, and to
/// ask "what does the resolver think this block is made of" without
/// re-deriving it in the test.
fn image_len(bm: u64, block_id: i32) -> Option<i64> {
    stored_image(bm, block_id).map(|(len, _)| len)
}

/// Create a chain of `bytes.len()` bytes, fill it with `bytes`, and hand back
/// its id.
///
/// `gn_chained_create` registers the chain as an open handle, which is what
/// `Bm::with_chained` requires, so the mem read path can serve the span.
fn chain_with(bm: u64, bytes: &[u8]) -> i32 {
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

/// A destination buffer with the alignment [`gn_mem_get_into`] requires.
///
/// A plain `[u8; N]` only promises 1-byte alignment, so the pointer checks in
/// the success cases would depend on where the compiler put the local.
#[repr(align(8))]
struct Dst<const N: usize>([u8; N]);

/// Fill a block id with `subs` and assert it was accepted.
fn attach_image(bm: u64, block_id: i32, subs: &[GnMemSub]) {
    assert_eq!(
        unsafe { gn_mem_attach(bm, block_id, subs.as_ptr(), subs.len() as i32) },
        GN_OK,
        "attach failed"
    );
}

/// The text of the last refusal, the way the Java shell explains a failure.
///
/// Two mem codes are close enough in meaning (`-12` vs `-13`) that the
/// message is the only place a test can see which story the native side told.
fn last_error() -> String {
    unsafe { CStr::from_ptr(crate::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

/// `Bm::chained_ref_count` for `id`: `0` when the manager holds no handle, so
/// it also answers "is this chain open at all".
fn ref_count(bm: u64, id: i32) -> u32 {
    with_bm(bm, |m| Ok(m.chained_ref_count(id))).expect("the manager must be live")
}

/// Assert the destination meets the alignment the ABI requires (M5).
///
/// The success cases are the ones that must not pass by luck of the stack
/// layout: `Dst` asks for 8-byte alignment, and this proves the compiler
/// honoured it before the pointer is handed to the downcall.
fn assert_aligned<const N: usize>(dst: &Dst<N>) {
    assert_eq!(
        dst as *const Dst<N> as usize % OUT_ALIGN,
        0,
        "the test destination must meet the ABI's {}-byte alignment",
        OUT_ALIGN
    );
}

/// Two 64-byte `Buffer` chains — `0..=63` then `100..=163` — tiled into one
/// 128-byte block: a read straddling the seam must take each half from its own
/// chain, and the block end must clamp silently instead of erroring.
#[test]
fn get_into_reads_across_spans_and_clamps() {
    let h = fresh_handle();
    let first = chain_with(h, &(0u8..64).collect::<Vec<u8>>());
    let second = chain_with(h, &(100u8..164).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub(2, first, 64, 0), sub(2, second, 64, 64)]);

    let mut out = Dst([0xAAu8; 128]);
    assert_aligned(&out);
    let n = unsafe { gn_mem_get_into(h, ID1, 60, out.0.as_mut_ptr(), 8) };
    assert_eq!(n, 8, "a read inside the block returns the bytes asked for");
    assert_eq!(
        &out.0[..4],
        &[60, 61, 62, 63],
        "the first four bytes come from the first chain at chain offset 60"
    );
    assert_eq!(
        &out.0[4..8],
        &[100, 101, 102, 103],
        "the last four bytes come from the second chain at chain offset 0, \
         so the seam is crossed by chain, not by one flat range"
    );

    let clamped = unsafe { gn_mem_get_into(h, ID1, 124, out.0.as_mut_ptr(), 64) };
    assert_eq!(
        clamped, 4,
        "a read past the block end is clamped to the tail, not refused"
    );
    assert_eq!(
        &out.0[..4],
        &[160, 161, 162, 163],
        "the clamped read returns the tail bytes (block offset 124 is chain \
         offset 60 of the second chain), not a zero run"
    );

    let mut untouched = Dst([0xAAu8; 4]);
    assert_aligned(&untouched);
    let past_end = unsafe { gn_mem_get_into(h, ID1, 128, untouched.0.as_mut_ptr(), 4) };
    assert_eq!(
        past_end, 0,
        "a read starting at the block end reads nothing"
    );
    assert_eq!(
        untouched.0, [0xAA; 4],
        "a read that returns 0 must not write a single byte"
    );
    assert_eq!(
        image_len(h, ID1),
        Some(128),
        "reads must not mutate the attached image"
    );
}

/// `Uninitialized` bytes read as zeros — the kernel storage layer's real
/// semantics, not a fallback (the Java shell's throwing policy is not
/// exercised here; it never routes such a span to the kernel) — and the
/// returned count covers both spans.
#[test]
fn get_into_fills_uninitialized_with_zeros() {
    let h = fresh_handle();
    let head = (0u8..16).collect::<Vec<u8>>();
    let chain = chain_with(h, &head);
    attach_image(h, ID1, &[sub(2, chain, 16, 0), sub(3, -1, 21, 16)]);

    let mut out = Dst([0xAAu8; 37]);
    assert_aligned(&out);
    let n = unsafe { gn_mem_get_into(h, ID1, 8, out.0.as_mut_ptr(), 64) };
    assert_eq!(
        n, 29,
        "the count covers the Buffer tail plus the whole Uninitialized span"
    );
    assert_eq!(
        &out.0[..8],
        &head[8..16],
        "the Buffer span is served from its chain at the right offset"
    );
    assert!(
        out.0[8..29].iter().all(|&byte| byte == 0),
        "Uninitialized bytes read as zero, not as the destination's old \
         content (the buffer was pre-filled with 0xAA)"
    );
    assert_eq!(
        out.0[29], 0xAA,
        "the bytes past the block end are left alone"
    );
}

/// A `FileBytes` sub-block is served from its own chain: a read that crosses
/// the seam from the block's `Buffer` chain into the file-bytes chain returns
/// both halves, and the counter moves by exactly the `FileBytes` bytes the
/// read produced — not by the whole request.
#[test]
fn file_bytes_spans_are_served_and_counted() {
    let h = fresh_handle();
    let head = (0u8..8).collect::<Vec<u8>>();
    let buffer = chain_with(h, &head);
    let file = chain_with(h, &(100u8..116).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub(2, buffer, 8, 0), sub(4, file, 16, 8)]);

    let mut out = Dst([0xAAu8; 24]);
    assert_aligned(&out);
    let n = unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 24) };
    assert_eq!(n, 24, "a FileBytes span is served, not refused");
    assert_eq!(
        &out.0[..8],
        &head[..],
        "the Buffer span still comes from its own chain"
    );
    assert_eq!(
        &out.0[8..],
        &(100u8..116).collect::<Vec<u8>>()[..],
        "the FileBytes span comes from the file-bytes chain at its window"
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        16,
        "only the FileBytes span's own length is counted (16), not the whole \
         24-byte request"
    );

    let mut buffer_only = Dst([0xAAu8; 8]);
    assert_aligned(&buffer_only);
    let served = unsafe { gn_mem_get_into(h, ID1, 0, buffer_only.0.as_mut_ptr(), 8) };
    assert_eq!(
        served, 8,
        "a request that stays on the Buffer span is served normally"
    );
    assert_eq!(&buffer_only.0[..], &head[..]);
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        16,
        "the counter is per handle and cumulative; a Buffer-only read leaves it alone"
    );
}

/// The window a `FileBytes` segment occupies inside its layer's chain is its
/// `chain_base`: a segment that starts 41 bytes into the layer must return
/// bytes 41.. for a read at block offset 0, and the block offset must keep
/// shifting the read from there. This is the `fileBytesOffset` half of the
/// segment — the field the ABI v1.1 bump added — and it is the whole reason
/// the entry grew from 24 to 32 bytes.
#[test]
fn file_bytes_segment_reads_from_its_chain_base() {
    let h = fresh_handle();
    let layer = chain_with(h, &(0u8..200).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub_at(4, layer, 7, 0, 41)]);

    let mut out = Dst([0xAAu8; 7]);
    assert_aligned(&out);
    let n = unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 7) };
    assert_eq!(n, 7, "the segment's window is served");
    assert_eq!(
        &out.0[..],
        &(41u8..48).collect::<Vec<u8>>()[..],
        "the read starts at chain_base 41, not at the chain's first byte"
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        7,
        "served file-bytes bytes are counted"
    );

    let mut shifted = Dst([0xAAu8; 4]);
    assert_aligned(&shifted);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 3, shifted.0.as_mut_ptr(), 4) },
        4,
        "a read further into the block keeps the window and adds the local offset"
    );
    assert_eq!(
        &shifted.0[..],
        &(44u8..48).collect::<Vec<u8>>()[..],
        "block offset 3 inside a segment at chain_base 41 reads chain bytes 44..48"
    );
}

/// The mapped kinds are refused without being counted, and the refusal is
/// real: the span names a chain that could have served the bytes, so an
/// implementation that ignored `kind` would return 8 here.
#[test]
fn mapped_spans_are_refused_without_counting() {
    let h = fresh_handle();
    let readable = chain_with(h, &[0x5Au8; 8]);

    attach_image(h, ID1, &[sub(0 /* BitMapped */, readable, 8, 0)]);
    let mut bit = Dst([0xAAu8; 8]);
    assert_aligned(&bit);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, bit.0.as_mut_ptr(), 8) },
        -12,
        "a BitMapped span is refused: the mapped bytes are not this block's bytes"
    );
    assert!(
        last_error().contains("sub-block"),
        "the refusal must say the bytes live in a sub-block this path does not \
         serve, so the Java side can explain it and fall back: {}",
        last_error()
    );
    assert_eq!(
        bit.0, [0xAA; 8],
        "the refusal writes nothing, even though a chain was named"
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        0,
        "mapped spans are not FileBytes and must not be counted"
    );

    attach_image(h, ID2, &[sub(1 /* ByteMapped */, readable, 8, 0)]);
    let mut byte_mapped = Dst([0xAAu8; 8]);
    assert_aligned(&byte_mapped);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID2, 0, byte_mapped.0.as_mut_ptr(), 8) },
        -12,
        "a ByteMapped span is refused the same way as a BitMapped one"
    );
    assert_eq!(byte_mapped.0, [0xAA; 8]);
    assert_eq!(unsafe { gn_mem_file_bytes_hits(h) }, 0);
}

/// An unrouted entry only tiles the image: the kernel refuses it before
/// writing a byte and never counts it, while the routable half of the
/// same mixed image still serves. This is the J-M3 regression shape —
/// with the forged FileBytes window the old code pushed, the first read
/// of the unrouted half would have gone to whatever chain offset 0 held.
#[test]
fn unrouted_spans_are_refused_while_the_rest_of_the_image_serves() {
    let h = fresh_handle();
    let readable = chain_with(h, &[0x5Au8; 8]);
    attach_image(
        h,
        ID1,
        &[
            sub(5 /* Unrouted */, -1, 8, 0),
            sub(2 /* Buffer */, readable, 8, 8),
        ],
    );
    let mut first = Dst([0xAAu8; 8]);
    assert_aligned(&first);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, first.0.as_mut_ptr(), 8) },
        -12,
        "an Unrouted span is refused: it names no chain window at all"
    );
    assert!(
        last_error().contains("unrouted"),
        "the refusal must name the unrouted entry: {}",
        last_error()
    );
    assert_eq!(first.0, [0xAA; 8], "the refusal writes nothing");
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        0,
        "an Unrouted span is not a FileBytes hit and must not be counted"
    );

    let mut second = Dst([0xAAu8; 8]);
    assert_aligned(&second);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 8, second.0.as_mut_ptr(), 8) },
        8,
        "the Buffer half of the same image still serves"
    );
    assert_eq!(second.0, [0x5A; 8]);
}

/// Every argument refusal is `-2` (and writes nothing), an unattached block
/// id is `-2`, and the handle check still wins over illegal arguments.
#[test]
fn bad_arguments_are_rejected_before_writing() {
    let h = fresh_handle();
    let chain = chain_with(h, &[0x11u8; 8]);
    attach_image(h, ID1, &[sub(2, chain, 8, 0)]);

    let mut out = Dst([0xAAu8; 16]);
    assert_aligned(&out);
    let dst = out.0.as_mut_ptr();
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, -1, dst, 8) },
        -2,
        "a negative offset is an illegal argument, not an empty read"
    );
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, dst, -1) },
        -2,
        "a negative length is an illegal argument"
    );
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, std::ptr::null_mut(), 8) },
        -2,
        "a null destination with a positive length is illegal"
    );
    let misaligned = unsafe { dst.add(1) };
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, misaligned, 8) },
        -2,
        "a destination that does not meet the 8-byte alignment is illegal"
    );
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID2, 0, dst, 8) },
        -2,
        "an unattached block id is an illegal argument, not 'not in this block'"
    );
    assert_eq!(out.0, [0xAA; 16], "none of the refusals may write a byte");

    assert_eq!(
        unsafe { gn_mem_get_into(u64::MAX, ID1, -1, std::ptr::null_mut(), -1) },
        -1,
        "a dead handle is -1 even when the arguments are illegal too"
    );

    // Non-vacuous: the same block, handle and buffer do serve a legal read.
    assert_eq!(unsafe { gn_mem_get_into(h, ID1, 0, dst, 8) }, 8);
    assert_eq!(&out.0[..8], &[0x11; 8]);
}

/* -------------------------------------------------------------- *
 * Chain ownership and code separation (fix round 1)
 * -------------------------------------------------------------- */

/// mem takes its own owner reference on every chain an image names (R14):
/// the read works even though nobody opened the chain for it, and the
/// reference is given back on detach.
///
/// `gn_chained_create` registers one owner; closing that one leaves the chain
/// on disk with no open handle — exactly the state a Java `ChainedBuffer`
/// object is in as far as native knows, since Java never calls
/// `gn_chained_open` for a read.
#[test]
fn get_into_opens_the_chain_it_was_given() {
    let h = fresh_handle();
    let head = (40u8..48).collect::<Vec<u8>>();
    let id = chain_with(h, &head);
    assert_eq!(
        gn_chained_close(h, id),
        GN_OK,
        "closing the creator's reference failed"
    );
    assert_eq!(
        ref_count(h, id),
        0,
        "precondition: no handle is open for the chain"
    );

    attach_image(h, ID1, &[sub(2, id, 8, 0)]);
    assert_eq!(
        ref_count(h, id),
        1,
        "attach must own one reference to the chain it will read later"
    );

    let mut out = Dst([0xAAu8; 8]);
    assert_aligned(&out);
    let n = unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 8) };
    assert_eq!(n, 8, "a chain mem opened itself must be readable");
    assert_eq!(
        &out.0[..],
        &head[..],
        "the bytes are the chain's, read at its own offset"
    );

    assert_eq!(unsafe { gn_mem_detach(h, ID1) }, GN_OK);
    assert_eq!(
        ref_count(h, id),
        0,
        "detach must give back exactly the one reference attach took"
    );
}

/// A chain that dies after attach is `-13`, not `-12`: the bytes are still
/// this block's, native just cannot reach them, and the Java side must not
/// book that as a FileBytes/mapped coverage hole (R13, R15).
#[test]
fn expired_chain_is_unavailable_not_missing() {
    let h = fresh_handle();
    let id = chain_with(h, &[0x77u8; 8]);
    attach_image(h, ID1, &[sub(2, id, 8, 0)]);
    assert_eq!(
        ref_count(h, id),
        2,
        "the creator's reference plus the one attach took"
    );

    // attach holds a reference of its own, so the creator's close leaves the
    // handle open; the second close is what actually takes the chain away.
    assert_eq!(gn_chained_close(h, id), GN_OK);
    assert_eq!(
        ref_count(h, id),
        1,
        "attach's reference must still hold the chain open"
    );
    assert_eq!(gn_chained_close(h, id), GN_OK);
    assert_eq!(ref_count(h, id), 0, "now no handle is open for the chain");

    let mut out = Dst([0xAAu8; 8]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 8) },
        -13,
        "an unreachable chain means 'native cannot serve this now', not 'not in block'"
    );
    assert!(
        !last_error().contains("not in block"),
        "the two codes must stay distinguishable in the message too: {}",
        last_error()
    );
    assert_eq!(
        out.0, [0xAA; 8],
        "-13 may leave a prefix, but a failure on the first span writes nothing"
    );

    // A chain the manager could not open at attach time is the same verdict,
    // decided in the prescan (R15): the good span before it must not be
    // copied, so the failure is deterministic rather than "however far the
    // loop got".
    let other = chain_with(h, &[0xFFu8; 8]);
    attach_image(h, ID2, &[sub(2, other, 8, 0), sub(2, 4242, 8, 8)]);
    let mut two = Dst([0xAAu8; 16]);
    assert_aligned(&two);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID2, 0, two.0.as_mut_ptr(), 16) },
        -13,
        "a chain that was never openable is 'unavailable' for this block"
    );
    assert_eq!(
        two.0, [0xAA; 16],
        "the prescan must refuse before the earlier Buffer span is copied"
    );
}

/// A `FileBytes` image owns its layer chain exactly like a `Buffer` image:
/// `attach` takes one reference to a chain the Java side has already closed,
/// the read works, and `detach` gives the reference back. Without this the
/// serving path would be `-13` for every file-bytes read.
#[test]
fn file_bytes_chain_is_opened_by_attach_and_released_by_detach() {
    let h = fresh_handle();
    let layer = chain_with(h, &(0u8..64).collect::<Vec<u8>>());
    assert_eq!(
        gn_chained_close(h, layer),
        GN_OK,
        "closing the creator's reference failed"
    );
    assert_eq!(
        ref_count(h, layer),
        0,
        "precondition: no handle is open for the layer chain"
    );

    attach_image(h, ID1, &[sub_at(4, layer, 8, 0, 40)]);
    assert_eq!(
        ref_count(h, layer),
        1,
        "attach must own one reference to a FileBytes chain"
    );

    let mut out = Dst([0xAAu8; 8]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 8) },
        8,
        "a file-bytes chain mem opened itself must be readable"
    );
    assert_eq!(
        &out.0[..],
        &(40u8..48).collect::<Vec<u8>>()[..],
        "the bytes are the layer's, read at the segment's chain_base"
    );

    assert_eq!(unsafe { gn_mem_detach(h, ID1) }, GN_OK);
    assert_eq!(
        ref_count(h, layer),
        0,
        "detach must give back exactly the one reference attach took"
    );
}

/// A file-bytes chain that could not be opened when the image arrived is
/// `-13` on read, the same verdict a `Buffer` chain gets — never `-12`, which
/// would tell Java the bytes belong to another block. The `FileBytes`
/// accounting still runs first, so the bytes are not lost from the counter.
#[test]
fn unopenable_file_bytes_chain_is_unavailable_not_missing() {
    let h = fresh_handle();
    attach_image(h, ID1, &[sub(4, 4242, 8, 0)]);

    let mut out = Dst([0xAAu8; 8]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 8) },
        -13,
        "a FileBytes chain that never opened is 'unavailable', not 'not in block'"
    );
    assert!(
        !last_error().contains("not in block"),
        "the two codes must stay distinguishable in the message too: {}",
        last_error()
    );
    assert_eq!(out.0, [0xAA; 8], "-13 on the first span writes nothing");
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        8,
        "the FileBytes bytes are counted before the chain is known to be missing"
    );
}

/// Only the part of the `FileBytes` span the read actually overlaps is
/// served and counted: a request covering 4 of its 16 bytes returns those 4
/// bytes from the layer's chain at `chain_base` and adds 4 to the counter.
#[test]
fn file_bytes_partial_overlap_serves_the_span_only() {
    let h = fresh_handle();
    let head = (0u8..8).collect::<Vec<u8>>();
    let buffer = chain_with(h, &head);
    let file = chain_with(h, &(100u8..116).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub(2, buffer, 8, 0), sub(4, file, 16, 8)]);

    let mut out = Dst([0xAAu8; 4]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 8, out.0.as_mut_ptr(), 4) },
        4,
        "a read starting inside the FileBytes span is served from that span"
    );
    assert_eq!(
        &out.0[..],
        &[100u8, 101, 102, 103],
        "the segment starts at its own chain_base (0 here), not at the block's \
         first byte"
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        4,
        "the overlap is 4 bytes — not the span's whole length, not the request"
    );
}

/// A zero-length read is legal and dereferences nothing — the destination is
/// NULL — and returns 0; a legal read starting past the end is also 0. The
/// clamp is only ever reached with legal arguments, because `-2` is decided
/// first (M4).
#[test]
fn zero_length_read_is_legal_with_a_null_destination() {
    let h = fresh_handle();
    let chain = chain_with(h, &[0x33u8; 8]);
    attach_image(h, ID1, &[sub(2, chain, 8, 0)]);

    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, std::ptr::null_mut(), 0) },
        0,
        "an empty read with a NULL destination is legal and returns 0"
    );
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 9, std::ptr::null_mut(), 0) },
        0,
        "an empty read past the end is still 0, not an error"
    );

    let mut out = Dst([0xAAu8; 4]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 9, out.0.as_mut_ptr(), 4) },
        0,
        "a read starting past the block end reads nothing"
    );
    assert_eq!(out.0, [0xAA; 4], "past-the-end reads write nothing");
}

/// An `Uninitialized` span and a `FileBytes` span in one request are both
/// served: zeros for the first (kernel storage-layer semantics; the Java
/// shell never routes such a span here), the layer's own bytes for the
/// second, and the counter moves by the `FileBytes` part only.
#[test]
fn uninitialized_then_file_bytes_serves_zeros_then_bytes() {
    let h = fresh_handle();
    let file = chain_with(h, &(200u8..208).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub(3, -1, 8, 0), sub(4, file, 8, 8)]);

    let mut out = Dst([0xAAu8; 16]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, 0, out.0.as_mut_ptr(), 16) },
        16,
        "both spans are served, so the whole request is served"
    );
    assert!(
        out.0[..8].iter().all(|&byte| byte == 0),
        "the Uninitialized span reads as zero, not as the destination's old \
         content (the buffer was pre-filled with 0xAA)"
    );
    assert_eq!(
        &out.0[8..],
        &(200u8..208).collect::<Vec<u8>>()[..],
        "the FileBytes span reads from the layer's chain"
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        8,
        "only the FileBytes span is counted"
    );
}

/// The `FileBytes` accounting runs before the 32-bit chain-offset refusal
/// (M2): a block whose `Buffer` span sits deeper than `i32::MAX` is refused as
/// `-12` (this path cannot reach those bytes) and still counts the
/// `FileBytes` bytes the same request would have served.
///
/// The huge lengths are declared only; attach stores the layout and nothing
/// is allocated for it, so the test costs nothing.
#[test]
fn file_bytes_accounting_survives_a_beyond_32bit_chain_offset() {
    const HUGE: i64 = i32::MAX as i64 + 4096;
    let h = fresh_handle();
    let chain = chain_with(h, &[0x01u8; 8]);
    let file = chain_with(h, &(100u8..116).collect::<Vec<u8>>());
    attach_image(h, ID1, &[sub(2, chain, HUGE, 0), sub(4, file, 16, HUGE)]);

    let mut out = Dst([0xAAu8; 20]);
    assert_aligned(&out);
    assert_eq!(
        unsafe { gn_mem_get_into(h, ID1, HUGE - 4, out.0.as_mut_ptr(), 20) },
        -12,
        "a span deeper than 2 GiB is 'not served by this path', not an illegal argument"
    );
    assert!(
        last_error().contains("32-bit"),
        "the refusal must name the offset limit rather than claim the bytes belong \
         to another block: {}",
        last_error()
    );
    assert_eq!(
        unsafe { gn_mem_file_bytes_hits(h) },
        16,
        "the coverage count must not be lost to the chain-offset refusal"
    );
    assert_eq!(out.0, [0xAA; 20], "the refusal writes nothing");
}

/* -------------------------------------------------------------- *\
 * Block-level writes (LS-1 debt T1)                              *
 * -------------------------------------------------------------- */

/// A write that straddles the seam of two `Buffer` sub-blocks: each half
/// lands in its own chain, and the same range reads back byte for byte.
#[test]
fn put_into_writes_across_spans() {
    let bm = fresh_handle();
    let low = chain_with(bm, &[0u8; 64]);
    let high = chain_with(bm, &[0u8; 64]);
    attach_image(bm, ID1, &[sub(2, low, 64, 0), sub(2, high, 64, 64)]);

    let src = [0x01u8, 0x02, 0x03, 0x04, 0x05, 0x06];
    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID1, 62, src.as_ptr(), src.len() as i64) },
        6,
        "the write reports the bytes it stored"
    );

    // The seam is at block offset 64: two bytes went to the low chain, four
    // to the high one, and neither chain saw the other's bytes.
    let mut dst = Dst::<16>([0; 16]);
    assert_aligned(&dst);
    assert_eq!(
        unsafe { gn_mem_get_into(bm, ID1, 62, dst.0.as_mut_ptr(), 2) },
        2
    );
    assert_eq!(&dst.0[..2], &src[..2], "the low chain holds the first half");
    assert_eq!(
        unsafe { gn_mem_get_into(bm, ID1, 64, dst.0.as_mut_ptr(), 4) },
        4
    );
    assert_eq!(
        &dst.0[..4],
        &src[2..],
        "the high chain holds the second half"
    );
}

/// A `FileBytes` sub-block write is refused `-12`: the image names the
/// segment's original chain (the chain the read path serves from), but the
/// Java shell writes every `FileBytes` byte into the segment's layered
/// chain. Writing through this image would overwrite the original bytes
/// and silently diverge from what Java reads back, so the refusal — like
/// the `Uninitialized` one — is the honest answer until a caller can
/// mirror both chains. Verified through `gn_chained_get` on the original
/// chain itself: the refusal must leave every byte untouched.
#[test]
fn put_into_refuses_file_bytes_bytes() {
    let bm = fresh_handle();
    let original = chain_with(bm, &[0u8; 32]);
    attach_image(bm, ID1, &[sub_at(4, original, 4, 0, 8)]);

    let src = [0x09u8, 0x08, 0x07];
    let code = unsafe { gn_mem_put_into(bm, ID1, 1, src.as_ptr(), 3) };
    assert_eq!(
        code, -12,
        "a file-bytes range is not writable through the read image"
    );
    let message = last_error();
    assert!(
        message.contains("file-bytes") && message.contains("layered chain"),
        "the refusal must say why: {message}"
    );

    let mut chain = [0u8; 32];
    assert_eq!(
        unsafe { gn_chained_get(bm, original, 0, chain.as_mut_ptr(), 32) },
        GN_OK
    );
    assert_eq!(
        &chain, &[0u8; 32],
        "the refused write stored nothing in the original chain"
    );
}

/// Writing an `Uninitialized` range is a structural change, not a byte
/// write: the refusal names it and stores nothing.
#[test]
fn put_into_refuses_uninitialized_bytes() {
    let bm = fresh_handle();
    attach_image(bm, ID1, &[sub(3, -1, 16, 0)]);
    let src = [0x5Au8; 4];
    let code = unsafe { gn_mem_put_into(bm, ID1, 0, src.as_ptr(), 4) };
    assert_eq!(
        code, -12,
        "an uninitialized range is not in this block's chains"
    );
    let message = last_error();
    assert!(
        message.contains("uninitialized") && message.contains("structural change"),
        "the refusal must say why: {message}"
    );
    let mut dst = Dst::<16>([0xAA; 16]);
    assert_eq!(
        unsafe { gn_mem_get_into(bm, ID1, 0, dst.0.as_mut_ptr(), 4) },
        4,
        "the block still reads, as zeros"
    );
    assert_eq!(&dst.0[..4], &[0u8; 4], "the refused write stored nothing");
}

/// The write path's argument checks, mirroring the reader's order: handle
/// first, then offset, length, the pointer, and finally the block id.
#[test]
fn put_into_rejects_bad_arguments() {
    let bm = fresh_handle();
    let chain = chain_with(bm, &[0x11u8; 8]);
    attach_image(bm, ID1, &[sub(2, chain, 8, 0)]);
    let src = [0x22u8; 8];

    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID1, -1, src.as_ptr(), 8) },
        -2,
        "a negative offset is an illegal argument"
    );
    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID1, 0, src.as_ptr(), -1) },
        -2,
        "a negative length is an illegal argument"
    );
    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID1, 0, std::ptr::null(), 8) },
        -2,
        "a null source with a positive length is illegal"
    );
    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID2, 0, src.as_ptr(), 8) },
        -2,
        "an unattached block id is an illegal argument"
    );
    assert_eq!(
        unsafe { gn_mem_put_into(u64::MAX, ID1, -1, std::ptr::null(), -1) },
        -1,
        "a dead handle is -1 even when the arguments are illegal too"
    );

    // A zero-length write dereferences nothing, so a NULL source is legal
    // and the range is not even resolved.
    assert_eq!(
        unsafe { gn_mem_put_into(bm, ID1, 0, std::ptr::null(), 0) },
        0,
        "a zero-length write is legal with a null source"
    );

    // Non-vacuous: nothing above wrote, and the same arguments below do.
    let mut dst = Dst::<8>([0; 8]);
    assert_eq!(
        unsafe { gn_mem_get_into(bm, ID1, 0, dst.0.as_mut_ptr(), 8) },
        8
    );
    assert_eq!(&dst.0[..8], &[0x11u8; 8], "the refusals stored nothing");
    assert_eq!(unsafe { gn_mem_put_into(bm, ID1, 0, src.as_ptr(), 8) }, 8);
    assert_eq!(
        unsafe { gn_mem_get_into(bm, ID1, 0, dst.0.as_mut_ptr(), 8) },
        8
    );
    assert_eq!(&dst.0[..8], &[0x22u8; 8], "the legal write did store");
}
