//! C2 B1 (DA199): the two append-only downcalls that move the last pure-Java
//! loops of `MemoryMapDBBase` into the kernel.
//!
//! * K06 — `gn_mem_search_open` / `gn_mem_search_step` / `gn_mem_search_close`,
//!   the kernel side of `findBytes` + `match`.
//! * K07 — `gn_mem_get_multibyte`, the kernel side of
//!   `getShorts` / `getInts` / `getLongs`.
//!
//! Every case is a **two-sided check**: the same memory image is scanned by the
//! Java algorithm, transcribed line by line into this file from
//! `MemoryMapDBBase.findBytesBody` (`:1781-1891`) / `match` (`:1914-1984`) and
//! `getShortsBody` (`:2172-2213`) / `getIntsBody` / `getLongsBody`, and by the
//! kernel export. The assertion is that both answer the same address, the same
//! element values and the same short-read count. The Java transcription is not
//! production code: it is the oracle these exports have to agree with, and it is
//! what makes "the kernel result equals the Java result" a measurement instead
//! of a claim.

// The ABI entry points are safe `extern "C"` fns; the `unsafe` wrappers below
// mirror the way the Java shell calls them through FFM downcalls.
#![allow(unused_unsafe)]

use ghidra_native::db::ffi_bmgr::gn_bmgr_open;
use ghidra_native::db::ffi_chained::{gn_chained_create, gn_chained_put};
use ghidra_native::db::ffi_mem::{
    gn_mem_attach, gn_mem_get_bytes_at, gn_mem_get_multibyte, gn_mem_search_close,
    gn_mem_search_open, gn_mem_search_step, GnCrossReadResult, GnMemMultibyteRes, GnMemSearchRange,
    GnMemSearchStepRes, GnMemSub, GN_MEM_SEARCH_BUDGET, GN_MEM_SEARCH_EXHAUSTED,
    GN_MEM_SEARCH_FORWARD, GN_MEM_SEARCH_FOUND,
};
use ghidra_native::db::mem_addr_index::{gn_mem_set_addr_index, GnMemBlockDesc};
use std::collections::BTreeMap;
use std::ffi::CStr;

const GN_OK: i32 = 0;
const GN_MEM_BAD_HANDLE: i32 = -1;
const GN_MEM_ILLEGAL_ARG: i32 = -2;

/// `GnMemBlockDesc.flags` bits (U2): bit1 = initialized.
const FLAG_INITIALIZED: u32 = 0x2;

/// Space id the search and multi-byte cases use.
const SPACE: u32 = 7;

/// Block ids: two contiguous initialized blocks, one uninitialized block and one
/// mixed block (initialized window, then an uninitialized tail).
const BLOCK_A: i32 = 10;
const BLOCK_B: i32 = 11;
const BLOCK_U: i32 = 12;
const BLOCK_M: i32 = 13;
/// One block that lives in a second address space (the kernel never interprets
/// space ids; it only routes reads by them).
const BLOCK_OTHER: i32 = 14;
/// The second space: an overlay-like space whose offsets overlap space 7's.
const OTHER_SPACE: u32 = 8;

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

/// One `Buffer` sub-block (`kind 2`) covering the whole chain.
const fn buffer_sub(chain_id: i32, byte_len: i64) -> GnMemSub {
    GnMemSub {
        kind: 2,
        chain_id,
        byte_len,
        block_offset: 0,
        chain_base: 0,
    }
}

/// One `Uninitialized` sub-block (`kind 3`): chain id -1, as `MemoryBlockDB`
/// pushes it for a block with no storage.
const fn uninitialized_sub(byte_len: i64) -> GnMemSub {
    GnMemSub {
        kind: 3,
        chain_id: -1,
        byte_len,
        block_offset: 0,
        chain_base: 0,
    }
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

fn attach(bm: u64, block_id: i32, subs: &[GnMemSub]) {
    assert_eq!(
        unsafe { gn_mem_attach(bm, block_id, subs.as_ptr(), subs.len() as i32) },
        GN_OK,
        "attach of block {} failed",
        block_id
    );
}

const fn desc(block_id: i32, base_offset: i64, length: u64, initialized: bool) -> GnMemBlockDesc {
    GnMemBlockDesc {
        block_id,
        space_id: SPACE,
        base_offset,
        length,
        perm: 5,
        flags: if initialized { FLAG_INITIALIZED } else { 0 },
    }
}

const fn desc_in(
    space_id: u32,
    block_id: i32,
    base_offset: i64,
    length: u64,
    initialized: bool,
) -> GnMemBlockDesc {
    GnMemBlockDesc {
        block_id,
        space_id,
        base_offset,
        length,
        perm: 5,
        flags: if initialized { FLAG_INITIALIZED } else { 0 },
    }
}

/// A destination buffer with the alignment the ABI requires.
#[repr(align(8))]
struct Aligned<const N: usize>([u8; N]);

/// The memory image the oracle walks: `address -> byte`, plus the candidate
/// ranges the Java shell would hand down.
///
/// The image is deliberately sparse: an address that is absent is a hole, and a
/// window that touches a hole is a short read for Java (`getBytesBody` throws,
/// `match` catches it and returns 0).
struct Image {
    bytes: BTreeMap<u64, u8>,
}

impl Image {
    fn put(&mut self, start: u64, data: &[u8]) {
        for (index, byte) in data.iter().enumerate() {
            self.bytes.insert(start + index as u64, *byte);
        }
    }

    /// Java `getBytesBody(addr, dest)`: fill `dest` from `addr`, stopping at the
    /// first address the block layer cannot serve. Returns the byte count, so a
    /// short result is the oracle's "n < data.length".
    fn get_bytes(&self, addr: u64, dest: &mut [u8]) -> usize {
        for (index, slot) in dest.iter_mut().enumerate() {
            match self.bytes.get(&(addr + index as u64)) {
                Some(byte) => *slot = *byte,
                None => return index,
            }
        }
        dest.len()
    }
}

/// Java `MemoryMapDBBase.match` (`:1914-1984`), transcribed.
///
/// Returns `1` for a match, `-i` for "skip i addresses" (forward only) and `0`
/// for "no match, advance one address".
fn java_match(image: &Image, addr: u64, bytes: &[u8], masks: Option<&[u8]>, forward: bool) -> i64 {
    let mut data = vec![0u8; bytes.len()];
    if image.get_bytes(addr, &mut data) < data.len() {
        return 0;
    }
    let matches_at = |offset: usize| -> bool {
        (0..bytes.len()).all(|index| match masks {
            Some(mask) => {
                let bits = mask[offset + index];
                (bytes[offset + index] & bits) == (data[offset + index] & bits)
            }
            None => bytes[offset + index] == data[offset + index],
        })
    };
    if matches_at(0) {
        return 1;
    }
    if !forward {
        return 0;
    }
    for j in 1..bytes.len() {
        // Java compares bytes[off] against data[j + off] under masks[off], i.e.
        // the mask is indexed by `off`, not by `j + off`. The transcription
        // keeps that (see the loop below), because it decides which addresses a
        // masked scan visits.
        let mut off = 0;
        while off < data.len() - j {
            let equal = match masks {
                Some(mask) => (bytes[off] & mask[off]) == (data[j + off] & mask[off]),
                None => bytes[off] == data[j + off],
            };
            if !equal {
                break;
            }
            off += 1;
        }
        if off + j == data.len() {
            return -(j as i64);
        }
    }
    -(bytes.len() as i64)
}

/// Java `findBytesBody`, transcribed over the image: returns the first matching
/// address and the number of `match` calls it took.
///
/// The `ranges` are the already-clipped candidate set (`AddressSetView` ranges
/// in scan order), exactly what the Java shell hands the kernel.
fn java_find_bytes(
    image: &Image,
    ranges: &[(u64, u64)],
    bytes: &[u8],
    masks: Option<&[u8]>,
    forward: bool,
) -> (Option<u64>, usize) {
    let mut calls = 0usize;
    let mut index = 0usize;
    if ranges.is_empty() {
        return (None, 0);
    }
    let mut next = if forward { ranges[0].0 } else { ranges[0].1 };
    loop {
        if index >= ranges.len() {
            return (None, calls);
        }
        calls += 1;
        let moffset = java_match(image, next, bytes, masks, forward);
        if moffset == 1 {
            return (Some(next), calls);
        }
        // `getAddresses(addr2 + -moffset, forward)` yields the first set address
        // at or past the jumped-to address — across holes and ranges.
        let jump = if moffset < 0 {
            next.wrapping_add((-moffset) as u64)
        } else if forward {
            match next.checked_add(1) {
                Some(jump) => jump,
                None => return (None, calls),
            }
        } else {
            match next.checked_sub(1) {
                Some(jump) => jump,
                None => return (None, calls),
            }
        };
        loop {
            if index >= ranges.len() {
                return (None, calls);
            }
            let (lo, hi) = ranges[index];
            if forward {
                if hi >= jump {
                    next = if jump < lo { lo } else { jump };
                    break;
                }
            } else if lo <= jump {
                next = if jump > hi { hi } else { jump };
                break;
            }
            index += 1;
        }
    }
}

// ------------------------------------------------------------------ //
// Kernel drivers
// ------------------------------------------------------------------ //

/// Outcome of one kernel search, in the same terms as the oracle.
struct KernelSearch {
    found: Option<u64>,
    /// Space of the found address; `None` when nothing matched.
    found_space: Option<u32>,
    steps: usize,
    statuses: Vec<u32>,
    skipped: u64,
}

/// One search over ranges that all live in [`SPACE`].
fn kernel_search(
    bm: u64,
    ranges: &[(u64, u64)],
    bytes: &[u8],
    masks: Option<&[u8]>,
    forward: bool,
    budget: u32,
) -> KernelSearch {
    let ranges: Vec<(u32, u64, u64)> = ranges.iter().map(|(lo, hi)| (SPACE, *lo, *hi)).collect();
    let outcome = kernel_search_ranges(bm, &ranges, bytes, masks, forward, budget);
    if outcome.found.is_some() {
        assert_eq!(
            outcome.found_space,
            Some(SPACE),
            "a single-space search must answer in its own space"
        );
    }
    outcome
}

/// One search over explicit `(space, lo, hi)` ranges, in scan order.
fn kernel_search_ranges(
    bm: u64,
    ranges: &[(u32, u64, u64)],
    bytes: &[u8],
    masks: Option<&[u8]>,
    forward: bool,
    budget: u32,
) -> KernelSearch {
    let mut abi_ranges: Vec<GnMemSearchRange> = ranges
        .iter()
        .map(|(space_id, lo, hi)| GnMemSearchRange {
            space_id: *space_id,
            reserved: 0,
            lo: *lo as i64,
            hi: *hi as i64,
        })
        .collect();
    let mut cursor = 0u64;
    let rc = unsafe {
        gn_mem_search_open(
            bm,
            if abi_ranges.is_empty() {
                std::ptr::null()
            } else {
                abi_ranges.as_mut_ptr()
            },
            abi_ranges.len() as u32,
            if bytes.is_empty() {
                std::ptr::null()
            } else {
                bytes.as_ptr()
            },
            match masks {
                None => std::ptr::null(),
                Some(mask) => mask.as_ptr(),
            },
            bytes.len() as u32,
            if forward { GN_MEM_SEARCH_FORWARD } else { 0 },
            &mut cursor,
        )
    };
    assert_eq!(rc, GN_OK, "search open was refused: {}", last_error());

    let mut outcome = KernelSearch {
        found: None,
        found_space: None,
        steps: 0,
        statuses: Vec::new(),
        skipped: 0,
    };
    loop {
        let mut step = GnMemSearchStepRes {
            size: 24,
            status: 99,
            space_id: 99,
            skipped: 99,
            offset: -99,
        };
        let rc = unsafe { gn_mem_search_step(bm, cursor, budget, &mut step) };
        assert_eq!(rc, GN_OK, "search step was refused: {}", last_error());
        assert_eq!(step.size, 24);
        outcome.steps += 1;
        outcome.statuses.push(step.status);
        outcome.skipped += step.skipped as u64;
        match step.status {
            GN_MEM_SEARCH_FOUND => {
                outcome.found = Some(step.offset as u64);
                outcome.found_space = Some(step.space_id);
                break;
            }
            GN_MEM_SEARCH_EXHAUSTED => break,
            GN_MEM_SEARCH_BUDGET => {
                assert!(outcome.steps < 1_000_000, "the budget loop did not end");
            }
            other => panic!("unknown search status {}", other),
        }
    }
    assert_eq!(
        unsafe { gn_mem_search_close(bm, cursor) },
        GN_OK,
        "search close was refused"
    );
    outcome
}

fn last_error() -> String {
    unsafe {
        let ptr = ghidra_native::gn_last_error();
        if ptr.is_null() {
            String::from("<null>")
        } else {
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }
}

/// Run one multi-byte read; returns `(rc, status, elements, bytes)` where
/// `bytes` is what the kernel wrote (host order).
fn multibyte(
    bm: u64,
    start: u64,
    width: u32,
    big_endian: u32,
    count: u32,
) -> (i32, u32, i64, Vec<u8>) {
    let capacity = (width as usize) * (count as usize);
    let mut out = Aligned::<256>([0u8; 256]);
    assert!(capacity <= 256);
    let mut res = GnMemMultibyteRes {
        size: 24,
        status: 99,
        count: -99,
        end_addr: -99,
    };
    let rc = unsafe {
        gn_mem_get_multibyte(
            bm,
            SPACE,
            start as i64,
            width,
            big_endian,
            count,
            out.0.as_mut_ptr(),
            capacity as i64,
            &mut res,
        )
    };
    if rc != GN_OK {
        return (rc, res.status, res.count, Vec::new());
    }
    assert_eq!(res.size, 24);
    (rc, res.status, res.count, out.0[..capacity].to_vec())
}

// ------------------------------------------------------------------ //
// The memory image under test
// ------------------------------------------------------------------ //

/// Block A: `00 11 22 33 44 55 66 77 88 99 AA BB CC DD EE FF` at 0x1000.
const A_BYTES: [u8; 16] = [
    0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF,
];
/// Block B: `DE AD BE EF 12 34 56 78 9A BC DE F0 0D F0 0D F0` at 0x1010.
const B_BYTES: [u8; 16] = [
    0xDE, 0xAD, 0xBE, 0xEF, 0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0, 0x0D, 0xF0, 0x0D, 0xF0,
];

/// Build the image: A at 0x1000, B at 0x1010 (contiguous), U at 0x2000
/// (uninitialized, 16 bytes), and nothing in 0x1020..0x1030 (a hole).
fn build(bm: u64) -> Image {
    let chain_a = chain(bm, &A_BYTES);
    let chain_b = chain(bm, &B_BYTES);
    attach(bm, BLOCK_A, &[buffer_sub(chain_a, 16)]);
    attach(bm, BLOCK_B, &[buffer_sub(chain_b, 16)]);
    attach(bm, BLOCK_U, &[uninitialized_sub(16)]);
    let chain_m = chain(bm, &A_BYTES[..8]);
    attach(
        bm,
        BLOCK_M,
        &[
            buffer_sub(chain_m, 8),
            GnMemSub {
                kind: 3,
                chain_id: -1,
                byte_len: 8,
                block_offset: 8,
                chain_base: 0,
            },
        ],
    );
    // The index requires strictly ascending, non-overlapping descriptors.
    let mut index = [
        desc(BLOCK_A, 0x1000, 16, true),
        desc(BLOCK_B, 0x1010, 16, true),
        desc(BLOCK_M, 0x1030, 16, true),
        desc(BLOCK_U, 0x2000, 16, false),
    ];
    assert_eq!(
        gn_mem_set_addr_index(bm, index.as_mut_ptr(), index.len() as u32, 0),
        GN_OK,
        "the address index was refused"
    );
    let mut image = Image {
        bytes: BTreeMap::new(),
    };
    image.put(0x1000, &A_BYTES);
    image.put(0x1010, &B_BYTES);
    image.put(0x1030, &A_BYTES[..8]);
    image
}

/// The candidate ranges the Java shell would push for `loadedAndInitialized`:
/// A and B are contiguous, so the `AddressSet` merges them into one range.
const CONTIGUOUS: [(u64, u64); 1] = [(0x1000, 0x101F)];

// ------------------------------------------------------------------ //
// K06: search — kernel vs oracle
// ------------------------------------------------------------------ //

#[test]
fn forward_search_finds_the_same_address_as_the_oracle() {
    let bm = fresh_handle();
    let image = build(bm);

    for pattern in [
        vec![0xDE, 0xAD, 0xBE, 0xEF],
        vec![0x11, 0x22],
        vec![0xFF, 0xDE], // straddles the A/B block boundary
        vec![0x0D, 0xF0, 0x0D, 0xF0],
        vec![0x42], // absent
        vec![0x00], // first byte of A
        vec![0xF0], // last byte of B
    ] {
        let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &pattern, None, true);
        let kernel = kernel_search(bm, &CONTIGUOUS, &pattern, None, true, 1024);
        assert_eq!(
            kernel.found,
            expected,
            "pattern {:02X?}: kernel {} vs oracle {:?}",
            pattern,
            kernel
                .found
                .map(|address| format!("{:#x}", address))
                .unwrap_or_else(|| "none".to_string()),
            expected
        );
    }
    assert_eq!(
        unsafe { gn_mem_search_close(bm, 0) },
        GN_OK,
        "unknown close is 0"
    );
}

#[test]
fn backward_search_finds_the_same_address_as_the_oracle() {
    let bm = fresh_handle();
    let image = build(bm);

    for pattern in [
        vec![0xF0],
        vec![0xDE, 0xF0],
        vec![0x0D, 0xF0, 0x0D, 0xF0],
        vec![0x42],
        vec![0x00],
    ] {
        let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &pattern, None, false);
        let kernel = kernel_search(bm, &CONTIGUOUS, &pattern, None, false, 1024);
        assert_eq!(kernel.found, expected, "pattern {:02X?}", pattern);
    }
}

#[test]
fn masked_search_matches_only_the_masked_bits() {
    let bm = fresh_handle();
    let image = build(bm);

    // High nibble of the first byte and the whole second byte.
    let pattern = [0xA0u8, 0xBB];
    let mask = [0xF0u8, 0xFF];
    let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &pattern, Some(&mask), true);
    assert_eq!(expected, Some(0x100A), "0xAA & 0xF0 == 0xA0, 0xBB exact");

    let kernel = kernel_search(bm, &CONTIGUOUS, &pattern, Some(&mask), true, 1024);
    assert_eq!(kernel.found, expected);

    // A mask that hides the only difference: 0xAA and 0xBB both satisfy it.
    let loose = [0xFFu8, 0x00];
    let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &[0x00u8, 0x11], Some(&loose), true);
    let kernel = kernel_search(bm, &CONTIGUOUS, &[0x00u8, 0x11], Some(&loose), true, 1024);
    assert_eq!(kernel.found, expected);
}

#[test]
fn the_skip_rule_walks_the_same_addresses_as_the_oracle() {
    let bm = fresh_handle();
    let image = build(bm);

    // "22 33 44 55" leaves a tail match at j = 2 ("22 33" is the head), so the
    // oracle skips 2 addresses per miss instead of 4. With `budget = 1` every
    // step examines exactly one candidate, so the kernel's step count is the
    // oracle's `match` call count — a direct equivalence check of the walk.
    let pattern = [0x22u8, 0x33, 0x44, 0x55];
    let (expected, calls) = java_find_bytes(&image, &CONTIGUOUS, &pattern, None, true);
    let kernel = kernel_search(bm, &CONTIGUOUS, &pattern, None, true, 1);
    assert_eq!(kernel.found, expected);
    assert_eq!(kernel.steps, calls, "one step per examined candidate");
    assert_eq!(expected, Some(0x1002));

    // A pattern whose head never matches the window tail: skip the length.
    let flat = [0x01u8, 0x02, 0x03];
    let (expected, calls) = java_find_bytes(&image, &CONTIGUOUS, &flat, None, true);
    let kernel = kernel_search(bm, &CONTIGUOUS, &flat, None, true, 1);
    assert_eq!(kernel.found, expected);
    // A miss also needs one final step to report EXHAUSTED.
    assert_eq!(
        kernel.steps,
        calls + usize::from(kernel.found.is_none()),
        "one step per examined candidate plus the exhaustion probe"
    );
    // The kernel reports the skipped addresses so the shell can keep the old
    // TaskMonitor progress: every miss skipped at least one address here.
    assert!(
        kernel.skipped > 0,
        "the skip rule must report the addresses it passed over"
    );
}

#[test]
fn a_budgeted_search_returns_the_same_answer_as_one_big_step() {
    let bm = fresh_handle();
    let image = build(bm);
    let pattern = [0x0D, 0xF0];

    let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &pattern, None, true);
    let one = kernel_search(bm, &CONTIGUOUS, &pattern, None, true, 1024);
    let many = kernel_search(bm, &CONTIGUOUS, &pattern, None, true, 1);
    assert_eq!(one.found, expected);
    assert_eq!(many.found, expected);
    assert!(many.steps >= one.steps);
    assert!(
        many.statuses[..many.statuses.len() - 1]
            .iter()
            .all(|status| *status == GN_MEM_SEARCH_BUDGET),
        "every slice before the last must report BUDGET"
    );
}

#[test]
fn a_window_that_runs_past_the_range_is_not_a_match() {
    let bm = fresh_handle();
    let image = build(bm);

    // 0x101E..0x1021 is "0D F0" + a hole: the oracle's read is short, so the
    // address is not a match. The same bytes *inside* the range do match.
    let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &[0x0D, 0xF0], None, true);
    let kernel = kernel_search(bm, &CONTIGUOUS, &[0x0D, 0xF0], None, true, 1024);
    assert_eq!(kernel.found, expected);
    assert_eq!(expected, Some(0x101C), "the first inside-range occurrence");

    // The six-argument `findBytes` clips *candidates* to its `end`, but `match`
    // still reads the window from memory (`getBytesBody` has no set view). So a
    // candidate at the clipped end matches when the bytes after it exist — the
    // kernel must not bound the read by the range.
    let clipped = [(0x1000u64, 0x101Cu64)];
    let (expected, _) = java_find_bytes(&image, &clipped, &[0x0D, 0xF0], None, true);
    let kernel = kernel_search(bm, &clipped, &[0x0D, 0xF0], None, true, 1024);
    assert_eq!(kernel.found, expected);
    assert_eq!(
        expected,
        Some(0x101C),
        "the window reads past the range end"
    );

    // And when the bytes after the candidate really are absent, it does not.
    let hole_side = [(0x101Fu64, 0x101Fu64)];
    let (expected, _) = java_find_bytes(&image, &hole_side, &[0xF0, 0xF0], None, true);
    let kernel = kernel_search(bm, &hole_side, &[0xF0, 0xF0], None, true, 1024);
    assert_eq!(kernel.found, expected);
    assert_eq!(expected, None, "0x1020 is a hole, so the window is short");
}

#[test]
fn an_uninitialized_block_in_the_range_is_a_non_match() {
    let bm = fresh_handle();
    build(bm);

    // 0x2000..0x200F is uninitialized: `match` catches the block layer's throw
    // and returns 0, so the scan walks it without matching and without error.
    let ranges = [(0x2000u64, 0x200Fu64)];
    let kernel = kernel_search(bm, &ranges, &[0x00], None, true, 1024);
    assert_eq!(kernel.found, None);
    assert_eq!(kernel.statuses, vec![GN_MEM_SEARCH_EXHAUSTED]);
}

#[test]
fn a_hole_between_ranges_is_jumped_whole() {
    let bm = fresh_handle();
    let image = build(bm);

    // Two ranges: A+B, then 0x3000..0x3007 (absent from the image = a hole with
    // no block, i.e. a range the shell would never push, but the kernel must
    // still not invent bytes there), then nothing matches.
    let ranges = [(0x1000u64, 0x101Fu64), (0x3000u64, 0x3007u64)];
    let kernel = kernel_search(bm, &ranges, &[0xDE, 0xAD], None, true, 1024);
    assert_eq!(kernel.found, Some(0x1010));

    let absent = [(0x3000u64, 0x3007u64)];
    let (expected, _) = java_find_bytes(&image, &absent, &[0xDE], None, true);
    let kernel = kernel_search(bm, &absent, &[0xDE], None, true, 1024);
    assert_eq!(kernel.found, expected);
    assert_eq!(expected, None);
}

#[test]
fn a_range_in_another_space_is_searched_in_that_space() {
    let bm = fresh_handle();
    build(bm);
    // "DE AD CA FE ..." at (space 8, 0x10)..(space 8, 0x1F). The offsets overlap
    // space 7's and "DE AD" also sits at (space 7, 0x1010), so a kernel that
    // ignored the space id would answer the wrong address.
    const OTHER_BYTES: [u8; 16] = [
        0xDE, 0xAD, 0xCA, 0xFE, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B,
        0x0C,
    ];
    let chain_other = chain(bm, &OTHER_BYTES);
    attach(bm, BLOCK_OTHER, &[buffer_sub(chain_other, 16)]);
    let mut index = [
        desc(BLOCK_A, 0x1000, 16, true),
        desc(BLOCK_B, 0x1010, 16, true),
        desc(BLOCK_M, 0x1030, 16, true),
        desc(BLOCK_U, 0x2000, 16, false),
        desc_in(OTHER_SPACE, BLOCK_OTHER, 0x10, 16, true),
    ];
    assert_eq!(
        gn_mem_set_addr_index(bm, index.as_mut_ptr(), index.len() as u32, 0),
        GN_OK,
        "the two-space address index was refused"
    );

    // AddressSet order is space then offset, so the space 7 blocks come first.
    let ranges = [
        (SPACE, 0x1000u64, 0x101Fu64),
        (OTHER_SPACE, 0x10u64, 0x1Fu64),
    ];

    // A pattern that exists only in the second space is found there.
    let kernel = kernel_search_ranges(bm, &ranges, &[0xCA, 0xFE], None, true, 1024);
    assert_eq!(kernel.found, Some(0x12));
    assert_eq!(kernel.found_space, Some(OTHER_SPACE));

    // "DE AD" exists in both spaces: forward answers the earlier candidate
    // (space 7, 0x1010), backward the later one (space 8, 0x10).
    let both = kernel_search_ranges(bm, &ranges, &[0xDE, 0xAD], None, true, 1024);
    assert_eq!(
        both.found,
        Some(0x1010),
        "space 7 is scanned before space 8"
    );
    assert_eq!(both.found_space, Some(SPACE));

    // And a backward scan answers the later space first — the array is the scan
    // order, so a backward scan passes the same ranges descending (exactly what
    // `AddressSetView.getAddressRanges(start, false)` hands the shell).
    let descending = [
        (OTHER_SPACE, 0x10u64, 0x1Fu64),
        (SPACE, 0x1000u64, 0x101Fu64),
    ];
    let backward = kernel_search_ranges(bm, &descending, &[0xDE, 0xAD], None, false, 1024);
    assert_eq!(backward.found, Some(0x10));
    assert_eq!(backward.found_space, Some(OTHER_SPACE));
}

#[test]
fn an_empty_pattern_matches_at_the_first_candidate() {
    let bm = fresh_handle();
    let image = build(bm);

    let (expected, _) = java_find_bytes(&image, &CONTIGUOUS, &[], None, true);
    assert_eq!(
        expected,
        Some(0x1000),
        "Java matches an empty array at once"
    );
    let kernel = kernel_search(bm, &CONTIGUOUS, &[], None, true, 1024);
    assert_eq!(kernel.found, expected);

    let backward = kernel_search(bm, &CONTIGUOUS, &[], None, false, 1024);
    assert_eq!(
        backward.found,
        Some(0x101F),
        "backward starts at the far end"
    );
}

#[test]
fn an_empty_candidate_set_is_exhausted_immediately() {
    let bm = fresh_handle();
    build(bm);
    let kernel = kernel_search(bm, &[], &[0x00], None, true, 16);
    assert_eq!(kernel.found, None);
    assert_eq!(kernel.statuses, vec![GN_MEM_SEARCH_EXHAUSTED]);
    assert_eq!(kernel.steps, 1);
}

#[test]
fn search_refusals_are_explicit() {
    let bm = fresh_handle();
    build(bm);
    let mut cursor = 0u64;
    let pattern = [0x00u8];
    let mut ranges = [GnMemSearchRange {
        space_id: SPACE,
        reserved: 0,
        lo: 0x1000,
        hi: 0x101F,
    }];
    let mut step = GnMemSearchStepRes {
        size: 24,
        status: 0,
        space_id: 0,
        skipped: 0,
        offset: 0,
    };

    // A NULL cursor pointer, an unknown flag bit and a null pattern are -2.
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                ranges.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                std::ptr::null_mut(),
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                ranges.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                0x8000_0000,
                &mut cursor,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                ranges.as_mut_ptr(),
                1,
                std::ptr::null(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );

    // A nonzero reserved field and an inverted range are -2.
    let mut reserved = [GnMemSearchRange {
        space_id: SPACE,
        reserved: 1,
        lo: 0x1000,
        hi: 0x101F,
    }];
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                reserved.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    let mut inverted = [GnMemSearchRange {
        space_id: SPACE,
        reserved: 0,
        lo: 0x101F,
        hi: 0x1000,
    }];
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                inverted.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );

    // A bad handle is -1 even when the arguments are fine.
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                0,
                ranges.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_MEM_BAD_HANDLE
    );

    // A legal open, then: budget 0, an unknown cursor, and close idempotence.
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                ranges.as_mut_ptr(),
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                1,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_OK
    );
    assert_ne!(cursor, 0);
    assert_eq!(
        unsafe { gn_mem_search_step(bm, cursor, 0, &mut step) },
        GN_MEM_ILLEGAL_ARG,
        "a zero budget would be an unbounded call"
    );
    assert_eq!(
        unsafe { gn_mem_search_step(bm, 0, 1, &mut step) },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(unsafe { gn_mem_search_close(bm, cursor) }, GN_OK);
    assert_eq!(
        unsafe { gn_mem_search_close(bm, cursor) },
        GN_OK,
        "close is idempotent"
    );
    assert_eq!(
        unsafe { gn_mem_search_step(bm, cursor, 1, &mut step) },
        GN_MEM_ILLEGAL_ARG,
        "a closed cursor no longer steps"
    );
}

#[test]
fn a_cursor_belongs_to_one_handle_and_one_thread() {
    let bm = fresh_handle();
    build(bm);
    let other = fresh_handle();
    build(other);

    let ranges = [GnMemSearchRange {
        space_id: SPACE,
        reserved: 0,
        lo: 0x1000,
        hi: 0x101F,
    }];
    let pattern = [0xDEu8, 0xAD];
    let mut cursor = 0u64;
    assert_eq!(
        unsafe {
            gn_mem_search_open(
                bm,
                ranges.as_ptr() as *mut GnMemSearchRange,
                1,
                pattern.as_ptr(),
                std::ptr::null(),
                2,
                GN_MEM_SEARCH_FORWARD,
                &mut cursor,
            )
        },
        GN_OK
    );

    let mut step = GnMemSearchStepRes {
        size: 24,
        status: 0,
        space_id: 0,
        skipped: 0,
        offset: 0,
    };
    // Another manager cannot drive it.
    assert_eq!(
        unsafe { gn_mem_search_step(other, cursor, 8, &mut step) },
        GN_MEM_ILLEGAL_ARG
    );
    // Nor can another thread.
    let handle = std::thread::spawn(move || {
        let mut step = GnMemSearchStepRes {
            size: 24,
            status: 0,
            space_id: 0,
            skipped: 0,
            offset: 0,
        };
        unsafe { gn_mem_search_step(bm, cursor, 8, &mut step) }
    });
    assert_eq!(handle.join().unwrap(), GN_MEM_ILLEGAL_ARG);
    assert_eq!(unsafe { gn_mem_search_close(bm, cursor) }, GN_OK);
    assert_eq!(unsafe { gn_mem_search_close(other, cursor) }, GN_OK);
}

// ------------------------------------------------------------------ //
// K07: multi-byte — kernel vs the Java assembly
// ------------------------------------------------------------------ //

/// Java `getShortsBody` / `getIntsBody` / `getLongsBody`, transcribed: read
/// `count * width` bytes through the cross-block loop, round the byte count
/// down, assemble each group with the requested endianness.
///
/// Returns `(status, elements, values)`; `status` is the cross-read loop's
/// vocabulary, which is exactly what makes `getShortsBody` raise.
fn java_multibyte(
    bm: u64,
    start: u64,
    width: u32,
    big_endian: bool,
    count: u32,
) -> (i32, usize, Vec<u64>) {
    let capacity = (width * count) as usize;
    let mut buf = vec![0u8; capacity];
    let mut result = GnCrossReadResult {
        count: 0,
        status: 0,
        reserved: [0; 2],
        end_addr: 0,
    };
    let rc = unsafe {
        gn_mem_get_bytes_at(
            bm,
            SPACE,
            start as i64,
            buf.as_mut_ptr(),
            capacity as u32,
            &mut result,
        )
    };
    assert_eq!(rc, GN_OK);
    let elements = result.count as usize / width as usize;
    let mut values = Vec::with_capacity(elements);
    for element in 0..elements {
        let offset = element * width as usize;
        let value = match width {
            2 => {
                let bytes = [buf[offset], buf[offset + 1]];
                if big_endian {
                    u16::from_be_bytes(bytes) as u64
                } else {
                    u16::from_le_bytes(bytes) as u64
                }
            }
            4 => {
                let bytes = [
                    buf[offset],
                    buf[offset + 1],
                    buf[offset + 2],
                    buf[offset + 3],
                ];
                if big_endian {
                    u32::from_be_bytes(bytes) as u64
                } else {
                    u32::from_le_bytes(bytes) as u64
                }
            }
            8 => {
                let mut bytes = [0u8; 8];
                bytes.copy_from_slice(&buf[offset..offset + 8]);
                if big_endian {
                    u64::from_be_bytes(bytes)
                } else {
                    u64::from_le_bytes(bytes)
                }
            }
            _ => unreachable!(),
        };
        values.push(value);
    }
    (result.status as i32, elements, values)
}

/// Read the values the kernel wrote back out of its host-order buffer.
fn kernel_values(bytes: &[u8], width: u32, elements: usize) -> Vec<u64> {
    (0..elements)
        .map(|element| {
            let offset = element * width as usize;
            match width {
                2 => {
                    let mut raw = [0u8; 2];
                    raw.copy_from_slice(&bytes[offset..offset + 2]);
                    u16::from_ne_bytes(raw) as u64
                }
                4 => {
                    let mut raw = [0u8; 4];
                    raw.copy_from_slice(&bytes[offset..offset + 4]);
                    u32::from_ne_bytes(raw) as u64
                }
                8 => {
                    let mut raw = [0u8; 8];
                    raw.copy_from_slice(&bytes[offset..offset + 8]);
                    u64::from_ne_bytes(raw)
                }
                _ => unreachable!(),
            }
        })
        .collect()
}

#[test]
fn multibyte_matches_the_java_assembly_in_both_endiannesses() {
    let bm = fresh_handle();
    build(bm);

    for width in [2u32, 4, 8] {
        for big_endian in [false, true] {
            for count in [1u32, 2, 4] {
                let (java_status, java_elements, java_values) =
                    java_multibyte(bm, 0x1000, width, big_endian, count);
                let (rc, status, elements, bytes) =
                    multibyte(bm, 0x1000, width, if big_endian { 1 } else { 0 }, count);
                assert_eq!(rc, GN_OK);
                assert_eq!(
                    status, java_status as u32,
                    "width {} count {}",
                    width, count
                );
                assert_eq!(elements, java_elements as i64);
                assert_eq!(
                    kernel_values(&bytes, width, elements as usize),
                    java_values,
                    "width {} big_endian {} count {}",
                    width,
                    big_endian,
                    count
                );
            }
        }
    }
}

#[test]
fn multibyte_agrees_with_the_java_short_read_rounding() {
    let bm = fresh_handle();
    build(bm);

    // 6 bytes left in block A from 0x100A, but the cross-block loop continues
    // into block B, so 4 shorts and 3 ints are available; a fifth short at
    // 0x101E is short by one byte.
    for (start, width, count) in [
        (0x100Au64, 2u32, 4u32),
        (0x100Au64, 2, 5),
        (0x100Au64, 4, 3),
        (0x100Au64, 8, 1),
        (0x101Fu64, 2, 1), // one byte before the range end: 1 byte, 0 shorts
    ] {
        let (java_status, java_elements, java_values) =
            java_multibyte(bm, start, width, false, count);
        let (rc, status, elements, bytes) = multibyte(bm, start, width, 0, count);
        assert_eq!(rc, GN_OK);
        assert_eq!(
            status, java_status as u32,
            "start {:#x} width {}",
            start, width
        );
        assert_eq!(
            elements, java_elements as i64,
            "start {:#x} width {} count {}",
            start, width, count
        );
        assert_eq!(kernel_values(&bytes, width, elements as usize), java_values);
    }

    // The two byte case is the "Could not read shorts at" path in Java: byte
    // count 1 < width 2, so zero elements.
    let (_, _, elements, _) = multibyte(bm, 0x101F, 2, 0, 1);
    assert_eq!(elements, 0);
}

#[test]
fn multibyte_reports_the_cross_read_status() {
    let bm = fresh_handle();
    build(bm);

    // A hole (no block at 0x1020) is status 1 and zero elements.
    let (rc, status, elements, _) = multibyte(bm, 0x1020, 2, 0, 2);
    assert_eq!(rc, GN_OK);
    assert_eq!(status, 1, "no bytes");
    assert_eq!(elements, 0);

    // A block whose head is uninitialized stops the loop before a byte is read,
    // so the loop reports "no bytes" (status 1) — the C7 behaviour of the
    // existing cross-read surface, which this export reuses unchanged.
    let (rc, status, elements, _) = multibyte(bm, 0x2000, 2, 0, 2);
    assert_eq!(rc, GN_OK);
    assert_eq!(status, 1, "no bytes");
    assert_eq!(elements, 0);

    // A mixed block (8 initialized bytes, then an uninitialized tail) is the
    // status-4 case: the servable prefix is copied, then the loop reports the
    // uninitialized span, so only the 8-byte prefix decodes to elements.
    let (rc, status, elements, bytes) = multibyte(bm, 0x1030, 2, 0, 8);
    assert_eq!(rc, GN_OK);
    assert_eq!(status, 4, "uninitialized");
    assert_eq!(elements, 4, "the 8-byte prefix is four shorts");
    let (java_status, java_elements, java_values) = java_multibyte(bm, 0x1030, 2, false, 8);
    assert_eq!(status, java_status as u32);
    assert_eq!(elements, java_elements as i64);
    assert_eq!(kernel_values(&bytes, 2, 4), java_values);

    // A window that starts in A and runs into the hole is short: two shorts are
    // not available, so Java's `n / width` yields one element and no exception.
    let (rc, status, elements, _) = multibyte(bm, 0x101E, 2, 0, 2);
    assert_eq!(rc, GN_OK);
    assert_eq!(status, 0, "two bytes were served");
    assert_eq!(elements, 1, "one short, the second falls in the hole");
}

#[test]
fn multibyte_refusals_are_explicit() {
    let bm = fresh_handle();
    build(bm);
    let mut res = GnMemMultibyteRes {
        size: 24,
        status: 0,
        count: 0,
        end_addr: 0,
    };
    let mut out = Aligned::<32>([0u8; 32]);

    // A bad handle is -1.
    assert_eq!(
        unsafe { gn_mem_get_multibyte(0, SPACE, 0x1000, 2, 0, 1, out.0.as_mut_ptr(), 2, &mut res) },
        GN_MEM_BAD_HANDLE
    );
    // width 3 is not 2/4/8.
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(bm, SPACE, 0x1000, 3, 0, 1, out.0.as_mut_ptr(), 3, &mut res)
        },
        GN_MEM_ILLEGAL_ARG
    );
    // big_endian 2 is not a flag.
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(bm, SPACE, 0x1000, 2, 2, 1, out.0.as_mut_ptr(), 2, &mut res)
        },
        GN_MEM_ILLEGAL_ARG
    );
    // A destination smaller than the request is refused before any byte moves.
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(bm, SPACE, 0x1000, 2, 0, 4, out.0.as_mut_ptr(), 7, &mut res)
        },
        GN_MEM_ILLEGAL_ARG
    );
    // A null result and a null destination.
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(
                bm,
                SPACE,
                0x1000,
                2,
                0,
                1,
                out.0.as_mut_ptr(),
                2,
                std::ptr::null_mut(),
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(
                bm,
                SPACE,
                0x1000,
                2,
                0,
                1,
                std::ptr::null_mut(),
                2,
                &mut res,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    // A misaligned destination.
    assert_eq!(
        unsafe {
            gn_mem_get_multibyte(
                bm,
                SPACE,
                0x1000,
                2,
                0,
                1,
                out.0.as_mut_ptr().add(1),
                2,
                &mut res,
            )
        },
        GN_MEM_ILLEGAL_ARG
    );
    // count 0 is legal and writes nothing.
    let (rc, status, elements, _) = multibyte(bm, 0x1000, 2, 0, 0);
    assert_eq!(rc, GN_OK);
    assert_eq!(status, 0);
    assert_eq!(elements, 0);
}

// ------------------------------------------------------------------ //
// C2 B1 red: a window across adjacent *initialized sub-blocks*
// ------------------------------------------------------------------ //

/// Attach one initialized block of `len` bytes filled with `fill`, split into
/// sub-blocks of `sub` bytes — the shape `MemoryMapDBAdapterV3(..., 16, ...)`
/// gives `MemBlockDBTest#testInitializedBlockAcrossSubBlocks`: every sub-block
/// is its own buffer (its own chain) at its own block offset.
fn attach_split_block(bm: u64, block_id: i32, len: usize, sub: usize, fill: u8) {
    let mut subs = Vec::new();
    let mut offset = 0usize;
    while offset < len {
        let take = std::cmp::min(sub, len - offset);
        let chunk = vec![fill; take];
        let chain_id = chain(bm, &chunk);
        subs.push(GnMemSub {
            kind: 2,
            chain_id,
            byte_len: take as i64,
            block_offset: offset as u64,
            chain_base: 0,
        });
        offset += take;
    }
    assert!(subs.len() > 1, "the shape must actually contain sub-blocks");
    attach(bm, block_id, &subs);
}

/// One 100-byte initialized block split into 16-byte sub-blocks, indexed at 0.
const SUB_BLOCK_ID: i32 = 20;

/// `MemBlockDBTest#testInitializedBlockAcrossSubBlocks`:
/// `createInitializedBlock("test", addr(0), 100, (byte)1, ...)` then
/// `getLong(addr(MAX_SUB_BLOCK_SIZE - 1))` must answer `0x0101010101010101`.
/// The 8-byte window at offset 15 crosses from sub-block 0 into sub-block 1, so
/// both sub-blocks are initialized and adjacent — a read the Java oracle serves
/// and that the kernel must serve too.
#[test]
fn a_long_across_adjacent_initialized_sub_blocks_is_served() {
    let bm = fresh_handle();
    attach_split_block(bm, SUB_BLOCK_ID, 100, 16, 0x01);
    let mut index = [desc(SUB_BLOCK_ID, 0x0, 100, true)];
    assert_eq!(
        gn_mem_set_addr_index(bm, index.as_mut_ptr(), index.len() as u32, 0),
        GN_OK
    );

    // The byte surface first: 8 bytes at 15 is one span pair, no refusal.
    let mut raw = Aligned::<16>([0u8; 16]);
    let mut cross = GnCrossReadResult {
        count: -1,
        status: 99,
        reserved: [0; 2],
        end_addr: -1,
    };
    let rc = unsafe { gn_mem_get_bytes_at(bm, SPACE, 15, raw.0.as_mut_ptr(), 8, &mut cross) };
    assert_eq!(rc, GN_OK, "{}", last_error());
    assert_eq!((cross.count, cross.status), (8, 0), "{}", last_error());

    // And the multi-byte surface the shell's getLong() now goes through.
    let (rc, status, count, bytes) = multibyte(bm, 15, 8, 0, 1);
    assert_eq!(
        rc,
        GN_OK,
        "get_multibyte refused the window: {}",
        last_error()
    );
    assert_eq!((status, count), (0, 1));
    assert_eq!(bytes, vec![0x01; 8], "little-endian 0x0101010101010101");
}

/// The same crossing window at the other widths: two ints, four shorts and one
/// long all start at 15 and run into the next sub-block.
#[test]
fn every_width_crosses_an_initialized_sub_block_boundary() {
    let bm = fresh_handle();
    attach_split_block(bm, SUB_BLOCK_ID, 100, 16, 0x01);
    let mut index = [desc(SUB_BLOCK_ID, 0x0, 100, true)];
    assert_eq!(
        gn_mem_set_addr_index(bm, index.as_mut_ptr(), index.len() as u32, 0),
        GN_OK
    );

    let (rc, status, count, bytes) = multibyte(bm, 15, 2, 0, 4);
    assert_eq!(rc, GN_OK, "shorts: {}", last_error());
    assert_eq!((status, count), (0, 4));
    assert_eq!(bytes, vec![0x01; 8]);

    let (rc, status, count, bytes) = multibyte(bm, 15, 4, 0, 2);
    assert_eq!(rc, GN_OK, "ints: {}", last_error());
    assert_eq!((status, count), (0, 2));
    assert_eq!(bytes, vec![0x01; 8]);

    let (rc, status, count, bytes) = multibyte(bm, 15, 8, 0, 1);
    assert_eq!(rc, GN_OK, "longs: {}", last_error());
    assert_eq!((status, count), (0, 1));
    assert_eq!(bytes, vec![0x01; 8]);

    // A boundary later in the same block behaves the same way.
    let (rc, status, count, bytes) = multibyte(bm, 31, 2, 0, 4);
    assert_eq!(rc, GN_OK, "shorts at 31: {}", last_error());
    assert_eq!((status, count), (0, 4));
    assert_eq!(bytes, vec![0x01; 8]);
}
