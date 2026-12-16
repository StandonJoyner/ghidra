use super::*;

/* ------------------------------------------------------------------ *
 * Cross-block read loop (T1 LS-1 U3, A06)
 * ------------------------------------------------------------------ *
 *
 * Java's `MemoryMapDB.getBytes(Address, ...)` (`MemoryMapDB.java:1340-1367`) is
 * not one block read: it starts wherever the address lands, advances block by
 * block with `addr.addNoWrap(lastRead)`, and has three outcomes an FFI caller
 * cannot reconstruct from this module's block-relative entry points — a silent
 * short read (`getBlock` returned null, or the block is neither initialized nor
 * mapped), a mapped run that must stay in Java, and the "no bytes at all" case
 * the oracle turns into `MemoryAccessException("Unable to read bytes at ...")`.
 *
 * [`gn_mem_get_bytes_at`] answers all three in one downcall: it resolves
 * addresses through the U2 index, reads each block through the same
 * [`plan_read`] / [`write_spans`] pair [`gn_mem_get_into`] uses (so the clamps
 * and the `FileBytes` accounting cannot drift), and reports the stopped-at
 * address so the Java shell can re-create the oracle's message text verbatim.
 * The kernel has no `MemoryAccessException`: it reports facts, Java translates.
 */

/// One cross-block read's outcome, 32 bytes with the offsets the Java client
/// spells out (`ghidra_native_db.h` §U3).
///
/// `reserved` stays zero: the 4 bytes after `status` and the 4 bytes of padding
/// before `end_addr` are named so the Java layout has no unnamed hole.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnCrossReadResult {
    /// Bytes produced (the oracle's `numRead`).
    pub count: i64,
    /// One of the `READ_*` values below.
    pub status: i32,
    pub reserved: [i32; 2],
    /// The address the loop stopped at (the oracle's `addr` when it throws).
    pub end_addr: i64,
}

/// The loop stopped because it served the whole request, or because a block was
/// missing / not initialized after some bytes were already produced (the
/// oracle's silent short read).
pub(crate) const READ_OK: i32 = 0;
/// `numRead == 0 && size > 0`: the oracle throws `MemoryAccessException`
/// ("Unable to read bytes at " + `end_addr`). Since C5c (OQ-9④) this also
/// reports a registered mapped window whose source runs out, with `count`
/// carrying the servable prefix before the first failing mapped address
/// (count>0 is therefore possible with status 1).
pub(crate) const READ_NO_BYTES: i32 = 1;
/// The next byte run lives in a mapped block **with no registration**: Java
/// re-runs the remainder on its mapped path. `count` may be non-zero (the
/// bytes served before the mapped run). Registered mapped runs are served
/// by the kernel since C5c.
pub(crate) const READ_NOT_SERVED: i32 = 2;
/// A mirror/ABI failure (`-2` block read, `-13` chain, impossible zero progress).
/// Never reported as a short read: see [`gn_mem_get_bytes_at`].
pub(crate) const READ_INTERNAL: i32 = 3;
/// A span inside an otherwise initialized block is Uninitialized: Java's
/// `UninitializedSubMemoryBlock.getBytes` throws immediately, so this is a
/// distinct loop outcome (`GN_CROSS_READ_UNINITIALIZED`), not a short read and
/// not the mapped `NOT_SERVED` disposition. `count` may be non-zero (the bytes
/// served before the first Uninitialized byte).
pub const GN_CROSS_READ_UNINITIALIZED: i32 = 4;

/// T1 LS-1 C2e: `gn_mem_put_bytes_at`'s status values, placed in the same
/// `GnCrossReadResult` the read loop reports through. The numeric values
/// deliberately mirror the read side (`GN_CROSS_READ_*`) so one shell switch
/// can read both; the `GN_CROSS_WRITE_*` names are the write loop's own —
/// status 1 on this side means "nothing was written and the oracle reported
/// the address as missing" (`NO_BYTES`), not the read side's "unable to read"
/// message. See the header for the per-value oracle text.
pub const GN_CROSS_WRITE_OK: i32 = 0;
/// Nothing written (`count == 0 && len > 0`) because no block covers the
/// address: the oracle throws `MemoryAccessException` with
/// `"Address " + end_addr + " does not exist in memory"`.
pub const GN_CROSS_WRITE_NO_BYTES: i32 = 1;
/// The next run is not served by this path (an **unregistered** mapped
/// block or span, an `Unrouted` span, a kind 4/6 span with no valid
/// layered-chain record, or the plan's other `-12` refusals): an explicit
/// failure. `count` is the bytes already written before the run — they
/// are on disk and must never be re-written by the shell. Registered
/// mapped runs are written by the kernel since C5c.
pub const GN_CROSS_WRITE_NOT_SERVED: i32 = 2;
/// A mirror/chain failure (`-13`, or the loop's zero-progress guard). Never a
/// short write: the shell latches and reports an internal failure; the
/// prefix in `count` is already written and is never rolled back.
pub const GN_CROSS_WRITE_INTERNAL: i32 = 3;
/// The first unwritten span is `Uninitialized`: the oracle throws at
/// `UninitializedSubMemoryBlock.putBytes` (`"Attempted to write to an
/// uninitialized block"`). `count` is the writable prefix already written
/// (possibly 0 inside a later block).
pub const GN_CROSS_WRITE_UNINITIALIZED: i32 = 4;

/// Private aliases for the write statuses, mirroring the read side's `READ_*`.
pub(crate) const WRITE_OK: i32 = GN_CROSS_WRITE_OK;
pub(crate) const WRITE_NO_BYTES: i32 = GN_CROSS_WRITE_NO_BYTES;
pub(crate) const WRITE_NOT_SERVED: i32 = GN_CROSS_WRITE_NOT_SERVED;
pub(crate) const WRITE_INTERNAL: i32 = GN_CROSS_WRITE_INTERNAL;
pub(crate) const WRITE_UNINITIALIZED: i32 = GN_CROSS_WRITE_UNINITIALIZED;

/// Why one block's write stopped before its window was exhausted. The
/// cross-block loop maps this onto `WRITE_UNINITIALIZED`; the plan's `-12`
/// refusals for the other non-writable spans (unregistered mapped / `Unrouted` / no chain
/// record / past a 2 GiB chain offset) ride the error channel instead, and
/// `put_spans` failures and the plan's `-13` never become a `WriteStop` —
/// they are internal failures, not loop outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteStop {
    /// An `Uninitialized` span sits inside this block's window: the writable
    /// prefix before it was written, and Java throws on the span itself.
    /// (`plan_write` refuses the whole window `-12` for this; the prefix is
    /// recovered by [`plan_write_prefix`].)
    Uninitialized,
}

/// Store the outcome and return `rc`.
///
/// # Safety
///
/// `result` must be non-NULL and 8-byte aligned; every caller checks that
/// before the loop starts.
pub(crate) fn write_cross_read_result(
    result: *mut GnCrossReadResult,
    count: i64,
    status: i32,
    end_addr: i64,
    rc: i32,
) -> i32 {
    let outcome = GnCrossReadResult {
        count,
        status,
        reserved: [0; 2],
        end_addr,
    };
    // Safety: checked by the caller; `write_unaligned` keeps the write sound
    // regardless and there is no other reader of this object.
    unsafe { std::ptr::write_unaligned(result, outcome) };
    rc
}

/// Fail the loop with `GN_E_INTERNAL`, carrying `message` to `gn_last_error`.
pub(crate) fn cross_read_internal(
    result: *mut GnCrossReadResult,
    count: i64,
    end_addr: i64,
    message: String,
) -> i32 {
    set_err(&message, GN_E_INTERNAL);
    write_cross_read_result(result, count, READ_INTERNAL, end_addr, GN_E_INTERNAL)
}

/// The first sub-block kind of `block_id`'s attached image.
///
/// This is the native projection of the `subBlocks.get(0)` the oracle consults
/// for `isInitialized()` / `isMapped()`: the image kind is the authority, and a
/// pushed `GnMemBlockDesc.flags` bit can only agree with it.
pub(crate) fn image_first_kind(bm: u64, block_id: i32) -> Result<SubKind, String> {
    let registry = stores();
    let image = registry
        .get(&bm)
        .and_then(|store| store.images.get(&block_id))
        .ok_or_else(|| {
            format!(
                "addr index names block {} but no image is attached",
                block_id
            )
        })?;
    image
        .sub_blocks()
        .first()
        .map(|sub| sub.kind)
        .ok_or_else(|| format!("block {} has an empty image", block_id))
}

/// Advance the loop address by `delta`, in the caller's space ordering
/// (`Address.addNoWrap`).
///
/// `None` is `AddressOverflowException`: the signed space uses `i64`, the
/// unsigned space `u64`, and the caller breaks without assigning, exactly where
/// the Java `try` block catches.
pub(crate) fn advance_addr(addr: i64, delta: i64, signed_space: bool) -> Option<i64> {
    debug_assert!(delta > 0, "the loop only advances by bytes it read");
    if signed_space {
        addr.checked_add(delta)
    } else {
        (addr as u64)
            .checked_add(delta as u64)
            .map(|next| next as i64)
    }
}

/// Read one block-relative window into `out`, clamped at the block end.
///
/// The body of [`get_into_checked`] without its argument gates: the loop's
/// destination is `out + num_read`, which is not necessarily 8-byte aligned (the
/// oracle's `dest` is a plain `byte[]`), and its offset is already known to be
/// inside the block. Re-using [`plan_read`] and [`write_spans`] keeps the clamp,
/// the `-12`/`-13` split and the `FileBytes` accounting identical to the
/// block-relative entrance.
///
/// Returns `(bytes_written, hit_uninitialized)`. The storage layer zero-fills
/// an `Uninitialized` span, but Java's `MemoryBlockDB.getBytes` asks each
/// `SubMemoryBlock` and an `UninitializedSubMemoryBlock` throws. In that case
/// only the initialized prefix is copied, so the cross-read loop can report the
/// independent status 4 at the first byte of the span instead of returning
/// zeros. The initialized prefix before the span is still valid Java output.
pub(crate) fn read_block_into(
    bm: u64,
    block_id: i32,
    offset: i64,
    out: *mut u8,
    len: i64,
) -> Result<(i64, bool), i32> {
    let spans = plan_read(bm, block_id, offset, len)?;
    let (served, hit_uninitialized) = match spans
        .iter()
        .position(|span| span.kind == SubKind::Uninitialized)
    {
        Some(index) => (&spans[..index], true),
        None => (&spans[..], false),
    };
    let total: i64 = served.iter().map(|span| span.len).sum();
    if total == 0 {
        return Ok((0, hit_uninitialized));
    }
    debug_assert!(
        total <= len,
        "resolved {} byte(s) for a {}-byte window",
        total,
        len
    );
    // Safety: `total > 0` implies `len > 0`, so the caller checked `out`
    // non-NULL and promised `count + len <= the request` writable bytes; the
    // slice is exactly the resolved length.
    let dst = unsafe { slice::from_raw_parts_mut(out, total as usize) };
    write_spans(bm, block_id, served, dst)?;
    Ok((total, hit_uninitialized))
}

/// Body of [`gn_mem_get_bytes_at`], inside the panic guard.
pub(crate) fn cross_read_checked(
    bm: u64,
    space_id: u32,
    start_offset: i64,
    out: *mut u8,
    len: u32,
    result: *mut GnCrossReadResult,
) -> i32 {
    // The handle gate runs first, so a dead handle is `-1` even when the other
    // arguments are illegal too (same order as `gn_mem_get_into`).
    if let Err(code) = check_handle(bm) {
        return code;
    }
    let result_align = std::mem::align_of::<GnCrossReadResult>();
    if result.is_null() || result as usize % result_align != 0 {
        return illegal_arg("null or misaligned cross-read result");
    }
    if len > 0 && out.is_null() {
        return illegal_arg("null destination buffer");
    }
    if len > 0 && out as usize % OUT_ALIGN != 0 {
        return illegal_arg(&format!(
            "destination buffer {:#x} is not {}-byte aligned",
            out as usize, OUT_ALIGN
        ));
    }

    let total = len as i64;
    let mut count: i64 = 0;
    let mut status = READ_OK;
    let mut addr = start_offset;

    while count < total {
        // `getBlock(addr)`: a miss ends the loop with whatever was read.
        let Some(hit) = crate::db::mem_addr_index::find_block_for_read(bm, space_id, addr) else {
            break;
        };
        let first_kind = match image_first_kind(bm, hit.block_id) {
            Ok(kind) => kind,
            Err(message) => return cross_read_internal(result, count, addr, message),
        };
        match first_kind {
            // Neither initialized nor mapped: the oracle breaks without reading.
            SubKind::Uninitialized => break,
            // T1 LS-1 C5c: a mapped head is served by the kernel when its
            // block carries a registration; unregistered keeps NOT_SERVED
            // through the -12 arm below (OQ-9③), and a registered window
            // whose source runs out becomes NO_BYTES below (OQ-9④).
            SubKind::BitMapped | SubKind::ByteMapped => {}
            SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive | SubKind::Unrouted => {}
        }
        let remaining = total - count;
        // Safety: `count < total`, so `out + count` is still inside the
        // caller's buffer and `remaining` bytes of it are writable.
        let dst = unsafe { out.add(count as usize) };
        let (read, hit_uninitialized) =
            match read_block_into(bm, hit.block_id, hit.block_offset, dst, remaining) {
                Ok(pair) => pair,
                // Unregistered mapped / unrouted span: the same "this path
                // does not serve those bytes" fact (OQ-9③, status 2).
                Err(code) if code == GN_MEM_NOT_IN_BLOCK => {
                    status = READ_NOT_SERVED;
                    break;
                }
                // T1 LS-1 C5c (OQ-9④): a registered mapped window whose
                // source runs out answers -13 here; the cross-read surface
                // reports NO_BYTES(1) at the first failing mapped address,
                // with the servable prefix counted before it.
                Err(code) if code == GN_MEM_UNAVAILABLE => {
                    match crate::db::mem_mapped::mapped_missing_prefix(
                        bm,
                        hit.block_id,
                        hit.block_offset,
                        remaining,
                    ) {
                        Some(prefix) => {
                            status = READ_NO_BYTES;
                            count += prefix;
                            if prefix > 0 {
                                if let Some(next) = advance_addr(addr, prefix, hit.signed_space) {
                                    addr = next;
                                }
                            }
                            break;
                        }
                        None => {
                            return cross_read_internal(
                                result,
                                count,
                                addr,
                                format!(
                                    "cross-block read of block {} at offset {} failed with {}",
                                    hit.block_id, hit.block_offset, code
                                ),
                            )
                        }
                    }
                }
                // A mapped cycle (`-21`) or a mapping overflow (`-23`): read
                // from the registered source cannot even start or runs past
                // the source block end, so — like the registered source-
                // missing case above (OQ-9④) — the surface is NO_BYTES at
                // the failing address with the servable prefix counted. It
                // must never ride the INTERNAL arm below: `-21`/`-23` are
                // kernel-domain codes, not OS/JNA failures.
                Err(code)
                    if code == crate::db::mem_mapped::GN_MEM_MAPPED_CYCLE
                        || code == crate::db::mem_mapped::GN_MEM_MAPPED_OVERFLOW =>
                {
                    status = READ_NO_BYTES;
                    break;
                }
                Err(code) => {
                    return cross_read_internal(
                        result,
                        count,
                        addr,
                        format!(
                            "cross-block read of block {} at offset {} failed with {}",
                            hit.block_id, hit.block_offset, code
                        ),
                    )
                }
            };
        if hit_uninitialized {
            // `read` is the initialized prefix of this block's window. The
            // Java oracle has copied it and then thrown on the first byte of
            // the Uninitialized span; `count` plus the current loop address
            // reproduce that stop point exactly.
            status = GN_CROSS_READ_UNINITIALIZED;
            count += read;
            if read > 0 {
                match advance_addr(addr, read, hit.signed_space) {
                    Some(next) => addr = next,
                    // `AddressOverflowException`: the assignment never happened,
                    // so the loop ends at the last successfully read byte.
                    None => {}
                }
            }
            break;
        }
        // Guards for a Java-less mirror inconsistency. Java never sees either:
        // a negative `getBytes` and a zero-length read on a non-empty window
        // would spin its loop forever (R-3) or corrupt its `numRead`. The
        // Uninitialized branch above legitimately has `read == 0` when the
        // window starts on the span.
        if read <= 0 || read > remaining {
            return cross_read_internal(
                result,
                count,
                addr,
                format!(
                    "block {} produced {} byte(s) for a remaining {}-byte window",
                    hit.block_id, read, remaining
                ),
            );
        }
        count += read;
        if count >= total {
            // The oracle's `addr` is not advanced by the chunks that finished
            // the request: it exits the loop with the last chunk's address.
            break;
        }
        match advance_addr(addr, read, hit.signed_space) {
            Some(next) => addr = next,
            // `AddressOverflowException`: the assignment never happened, so the
            // loop ends at the last chunk's address.
            None => break,
        }
    }

    if count == 0 && total > 0 && status == READ_OK {
        status = READ_NO_BYTES;
    }
    write_cross_read_result(result, count, status, addr, GN_OK)
}

/// Java `MemoryMapDB.getBytes(Address, byte[], int, int)` without a JVM: the
/// address -> block -> next-address loop in one downcall (T1 LS-1 U3, A06).
///
/// Returns `GN_OK` for every **loop outcome**, including the three the oracle
/// turns into Java-level events: `result.status == 1` is
/// `MemoryAccessException("Unable to read bytes at " + end_addr)`,
/// `result.status == 2` is "the mapped run starts at `end_addr`", and
/// `result.status == 4` is a block-interior Uninitialized span (the oracle's
/// `UninitializedSubMemoryBlock.getBytes` throws at `end_addr`; `count` is the
/// initialized prefix already copied). `-1` (bad handle), `-2` (bad argument)
/// and `-101` (internal) are ABI failures; an internal failure never comes back
/// as a short read, because a silent short read is precisely what the oracle
/// reports as success.
///
/// `len == 0` is served without touching `out`: `count = 0`, `status = 0`,
/// `end_addr = start_offset`.
///
/// # Safety
///
/// `out` must be NULL or point to `len` writable bytes, and `result` must be
/// NULL or point to a writable `GnCrossReadResult`; both are checked here.
#[no_mangle]
pub extern "C" fn gn_mem_get_bytes_at(
    bm: u64,
    space_id: u32,
    start_offset: i64,
    out: *mut u8,
    len: u32,
    result: *mut GnCrossReadResult,
) -> i32 {
    ffi_body!({ cross_read_checked(bm, space_id, start_offset, out, len, result) })
}

/* ------------------------------------------------------------------ *
 * Cross-block write loop (T1 LS-1 C2e, A5)
 * ------------------------------------------------------------------ *
 *
 * Java's `MemoryMapDB.setBytes(Address, ...)` (`MemoryMapDB.java:2228-2268`)
 * is not one block write: it pre-scans the whole range for block existence,
 * then writes block by block (`block.putBytes`), and a block-interior
 * `Uninitialized` sub-block throws after the prefix before it was written.
 * [`gn_mem_put_bytes_at`] answers that loop in one downcall: it resolves
 * addresses through the same U2 index the read loop uses, writes each block
 * through the same [`plan_write_prefix`] / [`put_spans`] pair
 * [`gn_mem_put_into`] uses (so the clamps, the layered-chain prefill and the
 * `-12`/`-13` split cannot drift), and reports the stopped-at address so the
 * Java shell can re-create the oracle's message text verbatim.
 *
 * One deliberate deviation from the oracle, registered in the C2e CONTRACT:
 * the oracle pre-scans, so a missing or not-served *second* block means zero
 * bytes are written before it throws. This loop is single-pass (like the
 * read loop): the earlier blocks' bytes are really on disk when it stops,
 * and `count` reports that written prefix truthfully. The shell must never
 * re-run the remainder after a partial write — the bytes are stored, not
 * staged.
 */

/// Write one block-relative window from `src`, clamped at the block end.
///
/// The write mirror of [`read_block_into`]: the loop's source is
/// `src + count`, which is not necessarily word-aligned (the oracle's
/// source is a plain `byte[]`), and its offset is already known to be inside
/// the block. Re-using [`plan_write_prefix`] and [`put_spans`] keeps the
/// clamp, the layered-chain shadow write and the `-12`/`-13` split identical
/// to the block-relative entrance. The whole-window plan is
/// [`plan_write`]'s; the prefix form only separates the
/// `Uninitialized`-span stop, which stops *after* the writable prefix (the
/// oracle's per-sub-block write order) instead of refusing the window
/// up front.
///
/// Returns `(bytes_written, stop)`. `bytes_written` is the prefix actually
/// stored — the full window when `stop` is `None`. A `GN_EV_MEM_BYTES_CHANGED`
/// event is emitted for every block whose `put_spans` succeeded, with the
/// block-relative `offset` and the bytes just written — the same event
/// [`put_into_checked`] fires, once per block instead of once per call, so
/// the shell must not fire the whole range again. A failed block emits
/// nothing, and an `Uninitialized` stop emits for the prefix it wrote (the
/// bytes really changed). `put_spans`'s `-13` failures return as `Err` with
/// no event, and the bytes of any spans before the failing one are already
/// written without a written count — the single-block entrance's documented
/// partial-write window, carried into the loop unchanged.
pub(crate) fn write_block_into(
    bm: u64,
    block_id: i32,
    offset: i64,
    src: *const u8,
    len: i64,
) -> Result<(i64, Option<WriteStop>), i32> {
    let (targets, stop) = plan_write_prefix(bm, block_id, offset, len)?;
    let total: i64 = targets.iter().map(|target| target.span.len).sum();
    if total == 0 {
        return Ok((0, stop));
    }
    debug_assert!(
        total <= len,
        "resolved {} byte(s) for a {}-byte window",
        total,
        len
    );
    // Safety: `total > 0` implies `len > 0`, so the caller checked `src`
    // non-NULL and promised `count + len <= the request` readable bytes; the
    // slice is exactly the resolved length.
    let source = unsafe { slice::from_raw_parts(src, total as usize) };
    put_spans(bm, block_id, &targets, source)?;
    emit_bytes_changed(bm, block_id, offset, total);
    Ok((total, stop))
}

/// Fail the write loop with status `WRITE_INTERNAL` and return `rc`.
///
/// The write-side mirror of [`cross_read_internal`], except the caller
/// chooses `rc`: a `-13` the loop has already turned into a written prefix
/// is still a *loop outcome* (`rc == GN_OK`, status `WRITE_INTERNAL`) —
/// `count` tells the shell exactly how much landed — while a mirror
/// inconsistency with nothing written keeps the read side's `GN_E_INTERNAL`
/// ABI failure. The message is published through `gn_last_error` either way.
pub(crate) fn cross_write_internal(
    result: *mut GnCrossReadResult,
    count: i64,
    end_addr: i64,
    message: String,
    rc: i32,
) -> i32 {
    set_err(&message, GN_E_INTERNAL);
    write_cross_read_result(result, count, WRITE_INTERNAL, end_addr, rc)
}

/// Body of [`gn_mem_put_bytes_at`], inside the panic guard.
pub(crate) fn cross_write_checked(
    bm: u64,
    space_id: u32,
    start_offset: i64,
    src: *const u8,
    len: u32,
    result: *mut GnCrossReadResult,
) -> i32 {
    // The handle gate runs first, so a dead handle is `-1` even when the other
    // arguments are illegal too (same order as the read loop).
    if let Err(code) = check_handle(bm) {
        return code;
    }
    let result_align = std::mem::align_of::<GnCrossReadResult>();
    if result.is_null() || result as usize % result_align != 0 {
        return illegal_arg("null or misaligned cross-write result");
    }
    // No `src` alignment gate: a byte copy has none (the write side of
    // `gn_mem_put_into` documents the same asymmetry against the read side).
    if len > 0 && src.is_null() {
        return illegal_arg("null source buffer");
    }

    let total = len as i64;
    let mut count: i64 = 0;
    let mut status = WRITE_OK;
    let mut addr = start_offset;

    while count < total {
        // `getBlock(addr)`: a miss ends the loop with whatever was written.
        // Unlike the oracle's pre-scan this is a short write after a written
        // prefix (see the section header above): the bytes before the gap
        // are on disk either way.
        let Some(hit) = crate::db::mem_addr_index::find_block_for_read(bm, space_id, addr) else {
            break;
        };
        let first_kind = match image_first_kind(bm, hit.block_id) {
            Ok(kind) => kind,
            Err(message) => {
                return cross_write_internal(result, count, addr, message, GN_E_INTERNAL)
            }
        };
        match first_kind {
            // Neither initialized nor mapped: the loop breaks without writing
            // (the read side's silent-short mirror; the oracle's pre-scan
            // would have caught the hole before writing anything — the
            // deviation the section header above registers).
            SubKind::Uninitialized => break,
            // T1 LS-1 C5c: a mapped head is written through the kernel when
            // its block carries a registration (`plan_write` refuses `-12`
            // otherwise, mapped to NOT_SERVED below — OQ-9③).
            SubKind::BitMapped | SubKind::ByteMapped => {}
            SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive | SubKind::Unrouted => {}
        }
        let remaining = total - count;
        // Safety: `count < total`, so `src + count` is still inside the
        // caller's buffer and `remaining` bytes of it are readable.
        let source = unsafe { src.add(count as usize) };
        let (written, stop) =
            match write_block_into(bm, hit.block_id, hit.block_offset, source, remaining) {
                Ok(pair) => pair,
                // The window's spans are not this path's to write (a mapped or
                // unrouted span inside the block, a kind 4/6 layer with no
                // record, a >2GiB chain offset): the same explicit failure
                // as a mapped head, with the earlier blocks' prefix kept.
                Err(code) if code == GN_MEM_NOT_IN_BLOCK => {
                    status = WRITE_NOT_SERVED;
                    break;
                }
                // A mapped cycle (`-21`), mapping overflow (`-23`) or
                // registered source missing (`-13`): the bytes through the
                // mapped run are not this path's to write (OQ-9③/④: the
                // earlier blocks' prefix stays on disk, the run itself is
                // handed back to the shell's mapped path), so report
                // NOT_SERVED with the written prefix kept. `-23` cannot ride
                // the INTERNAL arm: that rc exists for OS/JNA failures, and
                // a pure kernel-domain refusal is exactly NOT_SERVED. The
                // mapped-source `-13` is told apart from a plain chain `-13`
                // by asking whether the failing window is covered by a
                // registration (only mapped spans have one): a plain
                // unavailable chain keeps the INTERNAL arm below (w9).
                Err(code)
                    if code == crate::db::mem_mapped::GN_MEM_MAPPED_CYCLE
                        || code == crate::db::mem_mapped::GN_MEM_MAPPED_OVERFLOW
                        || (code == GN_MEM_UNAVAILABLE
                            && crate::db::mem_mapped::mapped_span_covered(
                                bm,
                                hit.block_id,
                                hit.block_offset,
                                remaining,
                            )) =>
                {
                    status = WRITE_NOT_SERVED;
                    break;
                }
                // A chain the manager cannot reach right now (any other
                // `-13`): the prefix before it is really written, so report
                // it in `count` instead of flattening the failure into a
                // no-write. (The mapped-source `-13` above breaks as
                // NOT_SERVED instead; the earlier blocks' prefix is kept in
                // `count` either way.)
                Err(code) => {
                    return cross_write_internal(
                        result,
                        count,
                        addr,
                        format!(
                            "cross-block write of block {} at offset {} failed with {}",
                            hit.block_id, hit.block_offset, code
                        ),
                        GN_OK,
                    )
                }
            };
        if stop == Some(WriteStop::Uninitialized) {
            // `written` is this block's writable prefix before the
            // `Uninitialized` span. The oracle has written it and then throws
            // on the span's first byte; `count` plus the current loop address
            // reproduce that stop point exactly.
            status = WRITE_UNINITIALIZED;
            count += written;
            if written > 0 {
                match advance_addr(addr, written, hit.signed_space) {
                    Some(next) => addr = next,
                    // `AddressOverflowException`: the assignment never happened,
                    // so the loop ends at the last successfully written byte.
                    None => {}
                }
            }
            break;
        }
        // Guards for a Java-less mirror inconsistency. `written == 0` with no
        // stop would spin the loop forever on a non-empty window (the read
        // side's R-3, mirrored): this path never produces it, but the guard
        // keeps a mirror bug from hanging the shell.
        if written <= 0 || written > remaining {
            return cross_write_internal(
                result,
                count,
                addr,
                format!(
                    "block {} produced {} byte(s) for a remaining {}-byte window",
                    hit.block_id, written, remaining
                ),
                GN_E_INTERNAL,
            );
        }
        count += written;
        if count >= total {
            // The oracle's `addr` is not advanced by the chunks that finished
            // the request: it exits the loop with the last chunk's address.
            break;
        }
        match advance_addr(addr, written, hit.signed_space) {
            Some(next) => addr = next,
            // `AddressOverflowException`: the assignment never happened, so the
            // loop ends at the last chunk's address.
            None => break,
        }
    }

    if count == 0 && total > 0 && status == WRITE_OK {
        status = WRITE_NO_BYTES;
    }
    write_cross_read_result(result, count, status, addr, GN_OK)
}

/// Java `MemoryMapDB.setBytes(Address, ...)` without a JVM: the
/// address -> block -> next-address write loop in one downcall (T1 LS-1 C2e,
/// A5).
///
/// Returns `GN_OK` for every **loop outcome**, and the loop outcome carries
/// the truth about the bytes: the write is **not atomic**. Blocks are written
/// in address order and a stop — missing block after a written prefix,
/// unregistered mapped/`Unrouted` run, block-interior `Uninitialized` span, unreachable
/// chain — leaves the earlier bytes on disk; `result.count` is exactly the
/// written prefix and the shell must never re-run the remainder.
/// `result.status == WRITE_NO_BYTES` is
/// `count == 0 && len > 0` with nothing written (the oracle throws
/// `"Address " + end_addr + " does not exist in memory"`);
/// `WRITE_NOT_SERVED` is an explicit failure at `end_addr` (a mapped run,
/// an `Unrouted` span, a kind 4/6 layer without its chain record, or a
/// span past a 2 GiB chain offset); `WRITE_UNINITIALIZED` is the oracle's
/// `"Attempted to write to an uninitialized block"` at `end_addr` with the
/// writable prefix in `count`. `-1` (bad handle), `-2` (bad argument) and
/// `-101` (internal: a mirror inconsistency or a panic) are ABI failures
/// and write nothing. A `-13` chain failure inside the loop is *not* an ABI
/// failure: it comes back as `rc == GN_OK` with `status == WRITE_INTERNAL`,
/// because the bytes before it really landed and flattening it into `-101`
/// would hide the prefix (the read side's `-13` flattens into `-101`
/// because a short read is indistinguishable from success there; a write
/// prefix is not).
///
/// `len == 0` is served without touching `src`: `count = 0`, `status = 0`,
/// `end_addr = start_offset`.
///
/// Each block whose spans were all written fires one
/// `GN_EV_MEM_BYTES_CHANGED` event for exactly the bytes that block stored,
/// after the write; a block the loop stops in fires for its written prefix
/// only, and a refused block fires nothing. The shell dispatches those
/// events once and must not fire the whole range again.
///
/// # Safety
///
/// `src` must be NULL or point to `len` readable bytes, and `result` must be
/// NULL or point to a writable `GnCrossReadResult`; both are checked here.
#[no_mangle]
pub extern "C" fn gn_mem_put_bytes_at(
    bm: u64,
    space_id: u32,
    start_offset: i64,
    src: *const u8,
    len: u32,
    result: *mut GnCrossReadResult,
) -> i32 {
    ffi_body!({ cross_write_checked(bm, space_id, start_offset, src, len, result) })
}

/* ------------------------------------------------------------------ *
 * Tests
 * ------------------------------------------------------------------ */
