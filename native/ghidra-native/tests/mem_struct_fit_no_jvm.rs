//! C2 B4 (K08): `gn_mem_struct_fit` without a JVM.
//!
//! The kernel answers the one structure-admission question its own address
//! index can decide: does `[start_offset, end_offset]` of `space_id` overlap a
//! block that is already registered? The Java oracles are
//! `MemoryMapDBBase.checkRange`'s `allAddrSet.intersects(start, end)` and
//! `moveBlock`'s `set.intersects(newStartAddr, newEndAddr)` after
//! `set.delete(block.getStart(), block.getEnd())`.
//!
//! Every case drives the real exports: the index is pushed with
//! `gn_mem_set_addr_index` (the same call the shell makes after each structural
//! change) and the question is asked with `gn_mem_struct_fit`. Nothing here
//! needs a table, a chain or an image, which is the point of putting the
//! question in `mem_addr_index`.

use ghidra_native::db::ffi_bmgr::gn_bmgr_open;
use ghidra_native::db::mem_addr_index::{
    gn_mem_addr_index_generation, gn_mem_find_block, gn_mem_set_addr_index, GnMemAddrBlock,
    GnMemBlockDesc,
};
use ghidra_native::db::mem_struct::gn_mem_struct_fit;

const GN_OK: i32 = 0;
/// The structure family reports the buffer manager's own handle code
/// (`GN_E_BAD_HANDLE`), not the mem read family's flattened `-1`.
const GN_E_BAD_HANDLE: i32 = -100;
const GN_MEM_ILLEGAL_ARG: i32 = -2;

/// Header `GN_MEM_FIT_*` (the Rust constants are crate-private).
const FIT_OK: u32 = 0;
const FIT_OVERLAP: u32 = 1;
const FIT_NO_INDEX: u32 = 2;

/// bit2 of `GnMemBlockDesc.flags`: the caller's signed-space fact.
const FLAG_SIGNED: u32 = 0x4;

fn fresh_handle() -> u64 {
    let mut bm: u64 = 0;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
        GN_OK
    );
    bm
}

fn desc(block_id: i32, space_id: u32, base_offset: i64, length: u64, flags: u32) -> GnMemBlockDesc {
    GnMemBlockDesc {
        block_id,
        space_id,
        base_offset,
        length,
        perm: 7,
        flags,
    }
}

/// Push the shell's facts: the shell sorts them, so a test may pass them in any
/// order (the push sorts too, but sorting here keeps the intent explicit).
fn set_index(bm: u64, blocks: &mut [GnMemBlockDesc]) {
    assert_eq!(
        gn_mem_set_addr_index(bm, blocks.as_ptr(), blocks.len() as u32, 0),
        GN_OK
    );
}

fn fit(bm: u64, space_id: u32, start: i64, end: i64, exclude: i32) -> u32 {
    let mut status = u32::MAX;
    assert_eq!(
        gn_mem_struct_fit(bm, space_id, start, end, exclude, &mut status),
        GN_OK
    );
    status
}

fn generation(bm: u64) -> u64 {
    let mut g = 0u64;
    assert_eq!(gn_mem_addr_index_generation(bm, &mut g), GN_OK);
    g
}

/// Two touching blocks of one space, the shape every structural check meets:
/// `[0x1000, 0x1fff]` and `[0x2000, 0x2fff]`.
fn two_blocks(bm: u64) {
    let mut blocks = [desc(1, 3, 0x1000, 0x1000, 0), desc(2, 3, 0x2000, 0x1000, 0)];
    set_index(bm, &mut blocks);
}

#[test]
fn fit_allows_a_free_interval_and_both_sides() {
    let bm = fresh_handle();
    two_blocks(bm);
    assert_eq!(fit(bm, 3, 0x0, 0xfff, -1), FIT_OK, "below the first block");
    assert_eq!(
        fit(bm, 3, 0x3000, 0x3fff, -1),
        FIT_OK,
        "above the last block"
    );
    assert_eq!(fit(bm, 3, 0x3000, 0x3000, -1), FIT_OK, "one free byte");
}

#[test]
fn fit_reports_overlap_on_every_edge() {
    let bm = fresh_handle();
    two_blocks(bm);
    assert_eq!(fit(bm, 3, 0x1000, 0x1fff, -1), FIT_OVERLAP, "whole block");
    assert_eq!(fit(bm, 3, 0x1000, 0x1000, -1), FIT_OVERLAP, "first byte");
    assert_eq!(fit(bm, 3, 0x1fff, 0x1fff, -1), FIT_OVERLAP, "last byte");
    assert_eq!(fit(bm, 3, 0x1800, 0x1800, -1), FIT_OVERLAP, "inside");
    assert_eq!(
        fit(bm, 3, 0x0fff, 0x1000, -1),
        FIT_OVERLAP,
        "one byte below"
    );
    assert_eq!(
        fit(bm, 3, 0x1fff, 0x2000, -1),
        FIT_OVERLAP,
        "across the seam"
    );
    assert_eq!(fit(bm, 3, 0x0, 0xffff, -1), FIT_OVERLAP, "covering both");
}

#[test]
fn fit_treats_touching_blocks_as_free() {
    let bm = fresh_handle();
    two_blocks(bm);
    // [0x1fff] and [0x2000] are distinct addresses: a range that ends on the
    // first block's last byte and starts after it touches nothing.
    assert_eq!(
        fit(bm, 3, 0x1fff, 0x1fff, 1),
        FIT_OK,
        "first block excluded"
    );
    assert_eq!(
        fit(bm, 3, 0x2000, 0x2000, 2),
        FIT_OK,
        "second block excluded"
    );
}

#[test]
fn fit_excludes_only_the_named_block() {
    let bm = fresh_handle();
    two_blocks(bm);
    // The move oracle: `set.delete(block)` then `set.intersects(...)`.
    assert_eq!(fit(bm, 3, 0x1000, 0x1fff, 1), FIT_OK, "own range is free");
    assert_eq!(
        fit(bm, 3, 0x2000, 0x2fff, 1),
        FIT_OVERLAP,
        "neighbour still counts"
    );
    assert_eq!(fit(bm, 3, 0x2000, 0x2fff, 2), FIT_OK, "neighbour excluded");
    assert_eq!(
        fit(bm, 3, 0x1500, 0x2500, 1),
        FIT_OVERLAP,
        "neighbour is in the way"
    );
    assert_eq!(
        fit(bm, 3, 0x1500, 0x2500, 99),
        FIT_OVERLAP,
        "unknown id excludes nothing"
    );
    assert_eq!(fit(bm, 3, 0x3000, 0x4fff, 1), FIT_OK, "free above both");
}

#[test]
fn fit_answers_per_space() {
    let bm = fresh_handle();
    let mut blocks = [desc(1, 3, 0x1000, 0x1000, 0), desc(2, 4, 0x1000, 0x1000, 0)];
    set_index(bm, &mut blocks);
    assert_eq!(fit(bm, 3, 0x1000, 0x1fff, -1), FIT_OVERLAP, "space 3");
    assert_eq!(fit(bm, 4, 0x1000, 0x1fff, -1), FIT_OVERLAP, "space 4");
    assert_eq!(fit(bm, 5, 0x1000, 0x1fff, -1), FIT_OK, "space 5 is empty");
    assert_eq!(fit(bm, 0, 0x0, i64::MAX, -1), FIT_OK, "an unused space id");
}

#[test]
fn fit_does_not_exist_without_an_index() {
    let bm = fresh_handle();
    let mut status = u32::MAX;
    assert_eq!(
        gn_mem_struct_fit(bm, 3, 0x1000, 0x1fff, -1, &mut status),
        GN_OK
    );
    assert_eq!(status, FIT_NO_INDEX, "nothing was pushed for this manager");
    // Pushing an index (even an empty one) is the shell's statement that the
    // index is live; the same question now has an answer.
    assert_eq!(gn_mem_set_addr_index(bm, std::ptr::null(), 0, 0), GN_OK);
    assert_eq!(fit(bm, 3, 0x1000, 0x1fff, -1), FIT_OK);
}

#[test]
fn fit_uses_the_space_ordering_of_the_pushed_blocks() {
    let bm = fresh_handle();
    // An unsigned space: the top of the u64 range is a legal block, and its
    // last byte is `0xffff_ffff_ffff_ffff`, i.e. -1 as i64.
    let mut blocks = [desc(1, 3, -1, 1, 0)];
    set_index(bm, &mut blocks);
    assert_eq!(
        fit(bm, 3, -1, -1, -1),
        FIT_OVERLAP,
        "the last byte of the space"
    );
    assert_eq!(fit(bm, 3, 0, 1, -1), FIT_OK, "the low end stays free");

    // A signed space says the same offsets are ordered differently; the kernel
    // never guesses it from the space id.
    let bm2 = fresh_handle();
    let mut signed = [desc(1, 3, -1, 1, FLAG_SIGNED)];
    set_index(bm2, &mut signed);
    assert_eq!(fit(bm2, 3, -1, -1, -1), FIT_OVERLAP);
    assert_eq!(fit(bm2, 3, -2, -2, -1), FIT_OK, "below the signed block");
}

#[test]
fn fit_rejects_bad_arguments_before_answering() {
    let bm = fresh_handle();
    two_blocks(bm);
    let mut status = u32::MAX;
    // start > end is a caller bug, not an overlap.
    assert_eq!(
        gn_mem_struct_fit(bm, 3, 0x2000, 0x1000, -1, &mut status),
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(status, u32::MAX, "a refusal writes no status");
    // Null output.
    assert_eq!(
        gn_mem_struct_fit(bm, 3, 0x1000, 0x1000, -1, std::ptr::null_mut()),
        GN_MEM_ILLEGAL_ARG
    );
    // Misaligned output: a u32 must sit on a 4-byte boundary.
    let mut raw = [0u8; 8];
    let misaligned = unsafe { raw.as_mut_ptr().add(2) as *mut u32 };
    assert_eq!(
        gn_mem_struct_fit(bm, 3, 0x1000, 0x1000, -1, misaligned),
        GN_MEM_ILLEGAL_ARG
    );
    // Bad handle.
    assert_eq!(
        gn_mem_struct_fit(bm ^ 0xdead, 3, 0x1000, 0x1000, -1, &mut status),
        GN_E_BAD_HANDLE
    );
}

#[test]
fn fit_is_read_only() {
    let bm = fresh_handle();
    two_blocks(bm);
    let before = generation(bm);
    for (space, start, end) in [
        (3u32, 0x0i64, 0xfffi64),
        (3, 0x1000, 0x1fff),
        (9, 0, 0xffff),
    ] {
        let _ = fit(bm, space, start, end, -1);
        let _ = fit(bm, space, start, end, 1);
    }
    assert_eq!(generation(bm), before, "the index generation never moves");

    // The blocks are still exactly where they were.
    let mut hit = GnMemAddrBlock::default();
    assert_eq!(gn_mem_find_block(bm, 3, 0x1000, &mut hit), GN_OK);
    assert_eq!(hit.found, 1);
    assert_eq!(hit.block_id, 1);
    assert_eq!(hit.base_offset, 0x1000);
    assert_eq!(hit.length, 0x1000);
}

#[test]
fn fit_survives_a_replaced_index() {
    let bm = fresh_handle();
    two_blocks(bm);
    assert_eq!(fit(bm, 3, 0x2000, 0x2fff, -1), FIT_OVERLAP);
    // A structural change replaces the whole index; the answer follows it.
    let mut replaced = [desc(7, 3, 0x2000, 0x1000, 0)];
    set_index(bm, &mut replaced);
    assert_eq!(
        fit(bm, 3, 0x1000, 0x1fff, -1),
        FIT_OK,
        "the old block is gone"
    );
    assert_eq!(
        fit(bm, 3, 0x2000, 0x2fff, -1),
        FIT_OVERLAP,
        "the new one is there"
    );
    assert_eq!(fit(bm, 3, 0x2000, 0x2fff, 7), FIT_OK, "and is excludable");
}
