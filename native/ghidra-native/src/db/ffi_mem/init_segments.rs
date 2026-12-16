use super::*;

/* ------------------------------------------------------------------ *
 * Initialized-address projection (LS-2 code-M3-6, DA123 route C)
 * ------------------------------------------------------------------ *
 *
 * The mirror above knows spans; it does not know addresses. These exports
 * add the address facts Java pushes alongside the image — per block a
 * space id, a base offset and permissions, per span an opaque long-key
 * range computed by Java's single `AddressMapDB` implementation — and
 * serve the initialized spans (Buffer and FileBytes kinds, the same two
 * the read path serves) as key-sorted segments. The kernel never derives,
 * decodes or does arithmetic on a key: it stores, sorts and compares the
 * longs Java handed it. That boundary is the DA123 settlement of the
 * DA122 conflict; `gn_mem_key_*` does not exist and must not be added
 * here.
 */

/// One span's opaque long-key range `[key_lo, key_hi)` as Java computed it
/// (`AddressMapDB.getKey` of the first and last byte, hi exclusive). 16
/// bytes, 8-byte aligned; `NativeMemoryView` asserts the same arithmetic.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnMemSpanKey {
    pub key_lo: i64,
    pub key_hi: i64,
}

/// One initialized segment served by [`gn_mem_initialized_iter`]: the span's
/// key range, its space-offset range (`base_offset + block_offset`, plain
/// offset addition, no key arithmetic), and the block it came from.
/// 48 bytes: four `i64` fields, then `space_id` at 32, `perm` at 36,
/// `block_id` at 40.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnMemInitSeg {
    pub key_lo: i64,
    pub key_hi: i64,
    pub off_lo: i64,
    pub off_hi: i64,
    pub space_id: u32,
    pub perm: u8,
    pub _pad: [u8; 3],
    pub block_id: i32,
}

/// Push the address facts of one attached block: its space id, the space
/// offset of its first byte and its permissions (`read=1 | write=2 |
/// execute=4`, so `perm > 7` is illegal). Re-pushable; the last push wins.
/// The block must currently hold an image — facts for a block with no
/// image are refused (`-2`) rather than stored against a future attach,
/// whose `put_image` would clear them anyway.
#[no_mangle]
pub extern "C" fn gn_mem_set_block_addr(
    bm: u64,
    block_id: i32,
    space_id: u32,
    base_offset: i64,
    perm: u32,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if perm > 7 {
            return illegal_arg("perm packs read/write/execute bits only (0..=7)");
        }
        if base_offset < 0 {
            return illegal_arg("negative block base offset");
        }
        let mut registry = stores();
        let store = match registry.get_mut(&bm) {
            Some(store) => store,
            None => return illegal_arg("block not attached"),
        };
        if !store.images.contains_key(&block_id) {
            return illegal_arg("block not attached");
        }
        store.block_addr.insert(
            block_id,
            BlockAddrInfo {
                space_id,
                base_offset,
                perm: perm as u8,
            },
        );
        store.generation = store.generation.wrapping_add(1);
        GN_OK
    })
}

/// Push one block's per-span key ranges: `keys[0..count]` aligned with the
/// image's sub-blocks in block-offset order (the order Java attached them
/// in — Java builds that order, the kernel validated it into the image).
/// `count` must equal the image's entry count, every range must be
/// non-empty (`key_hi > key_lo`); anything else is `-2` and stores nothing.
#[no_mangle]
pub extern "C" fn gn_mem_set_span_keys(
    bm: u64,
    block_id: i32,
    keys: *const GnMemSpanKey,
    count: u32,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if count > 0 && keys.is_null() {
            return illegal_arg("null span-key array");
        }
        if count > 0 && keys as usize % std::mem::align_of::<GnMemSpanKey>() != 0 {
            return illegal_arg("misaligned span-key array");
        }
        let mut registry = stores();
        let store = match registry.get_mut(&bm) {
            Some(store) => store,
            None => return illegal_arg("block not attached"),
        };
        let image_len = match store.images.get(&block_id) {
            Some(image) => image.sub_blocks().len(),
            None => return illegal_arg("block not attached"),
        };
        // The count is checked against the image BEFORE the caller's array is
        // touched: `count` is caller-claimed, and copying first would read
        // `count` entries out of an array that may hold fewer (R-M1).
        if count as usize != image_len {
            return illegal_arg("span-key count does not match the block image");
        }
        let raw: Vec<GnMemSpanKey> = if count == 0 {
            Vec::new()
        } else {
            // Safety: non-NULL and aligned (checked above), and `count` now
            // equals the attached image's entry count, so the copy stays
            // within what the caller must have provided for this block.
            unsafe { slice::from_raw_parts(keys, count as usize) }.to_vec()
        };
        for key in &raw {
            if key.key_hi <= key.key_lo {
                return illegal_arg("empty or reversed span-key range");
            }
        }
        store.span_keys.insert(
            block_id,
            raw.iter().map(|key| (key.key_lo, key.key_hi)).collect(),
        );
        store.generation = store.generation.wrapping_add(1);
        GN_OK
    })
}

/// The store's mutation generation (see [`MemStore::generation`]): written
/// to `out_gen`, which must be non-null. A handle with no store yet reads
/// as generation `0` — the same lookup-or-zero courtesy
/// [`gn_mem_file_bytes_hits`] extends to its counter — while an invalid
/// handle is `-1`.
#[no_mangle]
pub extern "C" fn gn_mem_initialized_generation(bm: u64, out_gen: *mut u64) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if out_gen.is_null() {
            return illegal_arg("null generation out");
        }
        let generation = {
            let registry = stores();
            registry.get(&bm).map_or(0, |store| store.generation)
        };
        // Safety: `out_gen` was checked non-NULL; the caller promised one
        // writable `u64`.
        unsafe { *out_gen = generation };
        GN_OK
    })
}

/// Snapshot of the initialized projection: the store's generation and
/// the sorted segment set, taken under one registry lock so the pair is
/// always consistent. Shared with the code unit merge
/// (`gn_code_unit_merge_page`), whose memory stream is exactly this set;
/// a missing store snapshots as generation 0 with no segments. The
/// caller must have validated the handle (`check_handle`) first.
pub(crate) fn initialized_segments_snapshot(bm: u64) -> (u64, Vec<GnMemInitSeg>) {
    let registry = stores();
    let store = match registry.get(&bm) {
        Some(store) => store,
        None => return (0, Vec::new()),
    };
    let mut collected: Vec<GnMemInitSeg> = Vec::new();
    for (block_id, image) in &store.images {
        let (addr, keys) = match (
            store.block_addr.get(block_id),
            store.span_keys.get(block_id),
        ) {
            (Some(addr), Some(keys)) => (addr, keys),
            _ => continue,
        };
        for (index, sub) in image.sub_blocks().iter().enumerate() {
            if !matches!(
                sub.kind,
                SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive
            ) {
                continue;
            }
            let &(key_lo, key_hi) = match keys.get(index) {
                Some(pair) => pair,
                None => continue,
            };
            let off_lo = match addr.base_offset.checked_add(sub.block_offset) {
                Some(value) => value,
                None => continue,
            };
            let off_hi = match off_lo.checked_add(sub.byte_len) {
                Some(value) => value,
                None => continue,
            };
            collected.push(GnMemInitSeg {
                key_lo,
                key_hi,
                off_lo,
                off_hi,
                space_id: addr.space_id,
                perm: addr.perm,
                _pad: [0; 3],
                block_id: *block_id,
            });
        }
    }
    collected.sort_by_key(|seg| (seg.key_lo, seg.block_id, seg.off_lo));
    (store.generation, collected)
}

/// U7 (A14/A15): the encoded address of `block_id`'s `offset`, or `None` when
/// the shell has not pushed that block's address facts
/// (`gn_mem_set_block_addr`) or the result does not fit the 15/48 encoding.
///
/// This is the only bridge between the memory mirror and the event queue:
/// `mem_struct` asks it for the address of a *committed* block, so the event
/// never carries a caller-computed address.
pub(crate) fn mem_event_address(bm: u64, block_id: i32, offset: i64) -> Option<i64> {
    let registry = stores();
    let addr = registry.get(&bm)?.block_addr.get(&block_id)?;
    let absolute = addr.base_offset.checked_add(offset)?;
    encode_mem_address(i64::from(addr.space_id), absolute)
}

/// Serve the initialized segments of every block that currently carries
/// both address facts and span keys, sorted by `(key_lo, block_id,
/// off_lo)`. Writes up to `cap` segments into `out` (which may be NULL
/// exactly when `cap` is 0, the count-only form), always reporting the
/// total segment count in `out_total` and the written count in
/// `out_written`; `written < total` means the caller's buffer was short.
/// Segments are rebuilt per call from the live mirror — there is no
/// cursor, so a generation change between a count call and a fetch call
/// is detected by comparing [`gn_mem_initialized_generation`] around the
/// pair, never by resuming inside a changed set.
#[no_mangle]
pub extern "C" fn gn_mem_initialized_iter(
    bm: u64,
    out: *mut GnMemInitSeg,
    cap: u32,
    out_total: *mut u32,
    out_written: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if out_total.is_null() || out_written.is_null() {
            return illegal_arg("null count out");
        }
        if cap > 0 && out.is_null() {
            return illegal_arg("null segment array");
        }
        if cap > 0 && out as usize % std::mem::align_of::<GnMemInitSeg>() != 0 {
            return illegal_arg("misaligned segment array");
        }
        let (_generation, segments) = initialized_segments_snapshot(bm);
        let total = u32::try_from(segments.len()).unwrap_or(u32::MAX);
        let written = segments.len().min(cap as usize);
        if written > 0 {
            // Safety: `out` was checked non-NULL and aligned, and `written`
            // never exceeds `cap` nor the collected segment count.
            let dst = unsafe { slice::from_raw_parts_mut(out, written) };
            dst.copy_from_slice(&segments[..written]);
        }
        // Safety: both outs were checked non-NULL above.
        unsafe {
            *out_total = total;
            *out_written = written as u32;
        }
        GN_OK
    })
}
