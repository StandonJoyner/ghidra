use super::*;

/* ------------------------------------------------------------------ *
 * Byte-mapped transfer
 * ------------------------------------------------------------------ */

/// The source block a record maps into, resolved through the address index.
/// `None` is the oracle's "No memory at address" — `-23` at this layer.
pub(crate) fn source_hit(bm: u64, record: &GnMemMappedSub) -> Result<(i32, i64), i32> {
    match find_block_for_read(bm, record.source_space_id, record.source_base) {
        Some(hit) => Ok((hit.block_id, hit.block_offset)),
        None => Err(overflow(&format!(
            "mapped source base {} in space {} is outside every source block",
            record.source_base, record.source_space_id
        ))),
    }
}

/// `GN_MEM_UNAVAILABLE` (`ffi_mem`): the bytes are this block's, but the
/// registered mapped source cannot be reached right now. Mirrored here
/// because `ffi_mem`'s constant is private (the `GN_MEM_BAD_HANDLE` pattern).
pub(crate) const GN_MEM_UNAVAILABLE: i32 = -13;

/// `GN_MEM_UNAVAILABLE` with the reason published through `gn_last_error`.
pub(crate) fn unavailable(msg: &str) -> i32 {
    set_err(msg, GN_MEM_UNAVAILABLE);
    GN_MEM_UNAVAILABLE
}

/// Whether a registered mapped record may serve `len` bytes of `block_id`'s
/// view starting at block-relative `span_offset` (T1 LS-1 C5c `plan_spans`
/// gate).
///
/// The image kind is authoritative for *which* sub-block is mapped; this
/// check only asks whether the shell's registration covers the whole span:
/// a byte-mapped record spans `sub_length` view bytes, a bit-mapped record
/// spans [`bit_length`] view bits, and a hit must lie inside one record
/// whose `sub_offset` matches the span's sub-block. An unregistered span
/// stays `-12` (OQ-9①); a registered span whose source is gone answers
/// `-13` at copy time, not here.
pub(crate) fn mapped_span_covered(bm: u64, block_id: i32, span_offset: i64, len: i64) -> bool {
    let records = mapped_records(bm, block_id);
    records.iter().any(|record| {
        let width = if record.kind == 0 {
            bit_length(record)
        } else {
            record.sub_length
        };
        span_offset >= record.sub_offset
            && span_offset
                .checked_add(len)
                .is_some_and(|end| end <= record.sub_offset + width)
    })
}

/// Length of one mapped record's view in the units its span counts:
/// view bytes for byte-mapped, view bits for bit-mapped.
///
/// `pub(crate)` so `plan_spans` can run the same width rule while it
/// already holds the registry lock (calling [`mapped_span_covered`]
/// there would re-lock the non-reentrant mutex and deadlock).
pub(crate) fn mapped_record_width(record: &GnMemMappedSub) -> i64 {
    if record.kind == 0 {
        bit_length(record)
    } else {
        record.sub_length
    }
}

/// The record covering block-relative `offset`, with the mapped-span
/// (bit-aware) width rather than the standalone entries' `sub_length` rule
/// in [`covering_record`]: a bit-mapped record whose `sub_length` counts
/// bytes covers `bit_length` offsets, not `sub_length`.
pub(crate) fn covering_span_record(records: &[GnMemMappedSub], offset: i64) -> Option<GnMemMappedSub> {
    records.iter().copied().find(|record| {
        offset >= record.sub_offset
            && offset
                < record
                    .sub_offset
                    .saturating_add(mapped_record_width(record))
    })
}

/// Enter `(block_id, sub_offset)` on the caller-held mapped cycle stack.
/// Re-entry is `-21` (OQ-8: every mapped kind reports the cycle uniformly).
/// The frame is popped by the caller when the copy is done, so sibling
/// spans of one request never false-positive.
pub(crate) fn push_mapped_frame(
    stack: &mut Vec<(i32, i64)>,
    block_id: i32,
    sub_offset: i64,
) -> Result<(), i32> {
    if stack.contains(&(block_id, sub_offset)) {
        return Err(cycle(&format!(
            "cyclic mapped access through block {} sub-block at offset {}",
            block_id, sub_offset
        )));
    }
    stack.push((block_id, sub_offset));
    Ok(())
}

/// Read one mapped span (`dst.len()` view bytes/bits at block-relative
/// `span_offset` of `block_id`) through its registered record (T1 LS-1 C5c).
/// Returns the byte count served, or a negative code: `-13` when the
/// registered source block is missing (OQ-9④), `-21` on a cycle, `-23` on
/// overflow. The source read recurses into the source block's own
/// `plan_read`/`write_spans_stack` with the same stack; direct chain reads
/// are never taken.
pub(crate) fn mapped_read_into(
    bm: u64,
    block_id: i32,
    span_offset: i64,
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> Result<i64, i32> {
    let records = mapped_records(bm, block_id);
    let record = match covering_span_record(&records, span_offset) {
        Some(record) => record,
        None => {
            return Err(unavailable(&format!(
                "block {} offset {} is a mapped sub-block with no registration covering it",
                block_id, span_offset
            )))
        }
    };
    // Registered but source block gone: -13 (OQ-9④), the single-block
    // surface's "these are this block's bytes, native cannot reach them".
    let present = find_block_for_read(bm, record.source_space_id, record.source_base).is_some();
    if !present {
        return Err(unavailable(&format!(
            "mapped source address {} in space {} of block {} at offset {} is outside every source block",
            record.source_base, record.source_space_id, block_id, span_offset
        )));
    }
    let served = if record.kind == 0 {
        bit_get_stack(bm, block_id, &record, span_offset, dst, stack)
    } else {
        byte_get_stack(bm, block_id, &record, span_offset, dst, stack)
    };
    if served < 0 {
        Err(served as i32)
    } else {
        Ok(served)
    }
}

/// Write one mapped span (`src` view bytes/bits at block-relative
/// `span_offset` of `block_id`) through its registered record (T1 LS-1 C5c).
/// The mirror of [`mapped_read_into`]: `-13` when the registered source
/// block is missing, `-21` on a cycle, `-23` on overflow; the source write
/// recurses into the source block's own `plan_write`/`put_spans_stack`.
pub(crate) fn mapped_write_from(
    bm: u64,
    block_id: i32,
    span_offset: i64,
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> Result<i64, i32> {
    let records = mapped_records(bm, block_id);
    let record = match covering_span_record(&records, span_offset) {
        Some(record) => record,
        None => {
            return Err(unavailable(&format!(
                "block {} offset {} is a mapped sub-block with no registration covering it",
                block_id, span_offset
            )))
        }
    };
    let present = find_block_for_read(bm, record.source_space_id, record.source_base).is_some();
    if !present {
        return Err(unavailable(&format!(
            "mapped source address {} in space {} of block {} at offset {} is outside every source block",
            record.source_base, record.source_space_id, block_id, span_offset
        )));
    }
    let stored = if record.kind == 0 {
        bit_put_stack(bm, block_id, &record, span_offset, src, stack)
    } else {
        byte_put_stack(bm, block_id, &record, span_offset, src, stack)
    };
    if stored < 0 {
        Err(stored as i32)
    } else {
        Ok(stored)
    }
}

/// The servable prefix of a mapped read window whose source is missing
/// (T1 LS-1 C5c cross-block read, OQ-9④): `Some(n)` with `0 <= n < len`
/// when the window starting at block-relative `offset` of `block_id` is
/// covered by a registered mapped record whose forward-mapped source runs
/// out — `n` view units are servable before the first failing mapped
/// address. `None` when the window is not such a mapped window (the caller
/// keeps its existing status dispatch).
pub(crate) fn mapped_missing_prefix(bm: u64, block_id: i32, offset: i64, len: i64) -> Option<i64> {
    let records = mapped_records(bm, block_id);
    let record = covering_span_record(&records, offset)?;
    let (src_block, src_base_off) = match source_hit(bm, &record) {
        Ok(pair) => pair,
        Err(_) => return Some(0),
    };
    let extent = stores()
        .get(&bm)
        .and_then(|store| store.images.get(&src_block))
        .map(|image| image.byte_len())?;
    let avail_end = extent - src_base_off;
    if record.kind == 0 {
        let bits = bit_length(&record);
        let view_off = offset - record.sub_offset;
        if view_off < 0 || view_off >= bits {
            return None;
        }
        let want = len.min(bits - view_off);
        let first_byte = view_off / 8;
        let last_byte = (view_off + want - 1) / 8;
        if last_byte < avail_end {
            return None;
        }
        if first_byte >= avail_end {
            return Some(0);
        }
        return Some(((avail_end - first_byte) * 8 - (view_off % 8)).min(want));
    }
    let view_off = offset - record.sub_offset;
    if view_off < 0 || view_off >= record.sub_length {
        return None;
    }
    let want = len.min(record.sub_length - view_off);
    for i in 0..want {
        let source_off = match map_offset(&record, view_off + i) {
            Ok(value) => value,
            Err(_) => return Some(i),
        };
        if add_no_wrap(record.source_base, source_off).is_err() || source_off >= avail_end {
            return Some(i);
        }
    }
    None
}

/// Stack-carrying byte-mapped read: mirrors C5a `byte_get` (every position
/// planned before `dst` moves) but recurses through
/// `write_spans_stack` so cycles surface at `(block, sub_offset)` grain.
pub(crate) fn byte_get_stack(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    push_mapped_frame(stack, block_id, record.sub_offset).map_or_else(
        |code| code as i64,
        |()| {
            let served = byte_get_stack_inner(bm, block_id, record, offset, dst, stack);
            stack.pop();
            served
        },
    )
}

pub(crate) fn byte_get_stack_inner(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    let _ = block_id;
    let view_off = offset - record.sub_offset;
    let view_end = record.sub_length;
    if view_off >= view_end {
        return 0;
    }
    let want = (dst.len() as i64).min(view_end - view_off);
    if want <= 0 {
        return 0;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return unavailable(&format!("mapped source: {}", code)) as i64,
    };
    let mut positions: Vec<i64> = Vec::with_capacity(want as usize);
    for i in 0..want {
        let source_off = match map_offset(record, view_off + i) {
            Ok(value) => value,
            Err(code) => return code as i64,
        };
        if record.source_base.checked_add(source_off).is_none()
            || record.source_base.checked_add(source_off).unwrap() < 0
        {
            return overflow("mapped address overflow") as i64;
        }
        positions.push(src_base_off + source_off);
    }
    let first = positions[0];
    let last = positions[positions.len() - 1];
    let span_len = last - first + 1;
    let spans = match plan_read(bm, src_block, first, span_len) {
        Ok(spans) => spans,
        Err(code) => return code as i64,
    };
    let planned: i64 = spans.iter().map(|span| span.len).sum();
    if planned < span_len {
        return overflow(&format!(
            "mapped source range runs past source block {} end",
            src_block
        )) as i64;
    }
    let mut staging = vec![0u8; span_len as usize];
    if let Err(code) = write_spans_stack(bm, src_block, &spans, &mut staging, stack) {
        return code as i64;
    }
    for (i, &pos) in positions.iter().enumerate() {
        dst[i] = staging[(pos - first) as usize];
    }
    want
}

/// Stack-carrying byte-mapped write: mirrors C5a `byte_put` (every position
/// planned before the first store) through `put_spans_stack`.
pub(crate) fn byte_put_stack(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    push_mapped_frame(stack, block_id, record.sub_offset).map_or_else(
        |code| code as i64,
        |()| {
            let stored = byte_put_stack_inner(bm, block_id, record, offset, src, stack);
            stack.pop();
            stored
        },
    )
}

pub(crate) fn byte_put_stack_inner(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    let _ = block_id;
    let view_off = offset - record.sub_offset;
    let want = src.len() as i64;
    if view_off
        .checked_add(want)
        .map_or(true, |end| end > record.sub_length)
    {
        return overflow(&format!(
            "mapped write of {} byte(s) at view offset {} crosses the sub-block end {}",
            want, view_off, record.sub_length
        )) as i64;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return unavailable(&format!("mapped source: {}", code)) as i64,
    };
    let mut positions: Vec<i64> = Vec::with_capacity(want as usize);
    for i in 0..want {
        let source_off = match map_offset(record, view_off + i) {
            Ok(value) => value,
            Err(code) => return code as i64,
        };
        if record.source_base.checked_add(source_off).is_none()
            || record.source_base.checked_add(source_off).unwrap() < 0
        {
            return overflow("mapped address overflow") as i64;
        }
        positions.push(src_base_off + source_off);
    }
    for (i, &pos) in positions.iter().enumerate() {
        let targets = match plan_write(bm, src_block, pos, 1) {
            Ok(targets) => targets,
            Err(code) => return code as i64,
        };
        if targets.iter().map(|target| target.span.len).sum::<i64>() < 1 {
            return overflow(&format!(
                "mapped source position {} is past source block {} end",
                pos, src_block
            )) as i64;
        }
        if let Err(code) = put_spans_stack(bm, src_block, &targets, &src[i..i + 1], stack) {
            return code as i64;
        }
    }
    want
}

/// Stack-carrying bit-mapped read: `bit_get` through `write_spans_stack`.
pub(crate) fn bit_get_stack(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    push_mapped_frame(stack, block_id, record.sub_offset).map_or_else(
        |code| code as i64,
        |()| {
            let served = bit_get_stack_inner(bm, block_id, record, offset, dst, stack);
            stack.pop();
            served
        },
    )
}

pub(crate) fn bit_get_stack_inner(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    let _ = block_id;
    let bits = bit_length(record);
    let view_off = offset - record.sub_offset;
    if view_off >= bits {
        return 0;
    }
    let want = (dst.len() as i64).min(bits - view_off);
    if want <= 0 {
        return 0;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return unavailable(&format!("mapped source: {}", code)) as i64,
    };
    let first_byte = view_off / 8;
    let last_byte = (view_off + want - 1) / 8;
    let byte_len = last_byte - first_byte + 1;
    if add_no_wrap(record.source_base, first_byte).is_err()
        || add_no_wrap(record.source_base, last_byte).is_err()
    {
        return overflow("bit-mapped source address overflow") as i64;
    }
    let first_pos = src_base_off + first_byte;
    let spans = match plan_read(bm, src_block, first_pos, byte_len) {
        Ok(spans) => spans,
        Err(code) => return code as i64,
    };
    let planned: i64 = spans.iter().map(|span| span.len).sum();
    if planned < byte_len {
        return overflow(&format!(
            "bit-mapped source range runs past source block {} end",
            src_block
        )) as i64;
    }
    let mut staging = vec![0u8; byte_len as usize];
    if let Err(code) = write_spans_stack(bm, src_block, &spans, &mut staging, stack) {
        return code as i64;
    }
    for i in 0..want {
        let bit = view_off + i;
        let byte = staging[((bit / 8) - first_byte) as usize];
        dst[i as usize] = (byte >> (bit % 8)) & 0x01;
    }
    want
}

/// Stack-carrying bit-mapped write: `bit_put` through `put_spans_stack`.
pub(crate) fn bit_put_stack(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    push_mapped_frame(stack, block_id, record.sub_offset).map_or_else(
        |code| code as i64,
        |()| {
            let stored = bit_put_stack_inner(bm, block_id, record, offset, src, stack);
            stack.pop();
            stored
        },
    )
}

pub(crate) fn bit_put_stack_inner(
    bm: u64,
    block_id: i32,
    record: &GnMemMappedSub,
    offset: i64,
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> i64 {
    let _ = block_id;
    let bits = bit_length(record);
    let view_off = offset - record.sub_offset;
    let want = src.len() as i64;
    if want == 0 {
        return 0;
    }
    if view_off.checked_add(want).map_or(true, |end| end > bits) {
        return overflow(&format!(
            "bit-mapped write of {} bit(s) at view offset {} crosses the sub-block end {} bits",
            want, view_off, bits
        )) as i64;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return unavailable(&format!("mapped source: {}", code)) as i64,
    };
    let first_byte = view_off / 8;
    let last_byte = (view_off + want - 1) / 8;
    let byte_len = last_byte - first_byte + 1;
    if add_no_wrap(record.source_base, first_byte).is_err()
        || add_no_wrap(record.source_base, last_byte).is_err()
    {
        return overflow("bit-mapped source address overflow") as i64;
    }
    let first_pos = src_base_off + first_byte;
    let spans = match plan_read(bm, src_block, first_pos, byte_len) {
        Ok(spans) => spans,
        Err(code) => return code as i64,
    };
    let planned: i64 = spans.iter().map(|span| span.len).sum();
    if planned < byte_len {
        return overflow(&format!(
            "bit-mapped source range runs past source block {} end",
            src_block
        )) as i64;
    }
    let mut staging = vec![0u8; byte_len as usize];
    if let Err(code) = write_spans_stack(bm, src_block, &spans, &mut staging, stack) {
        return code as i64;
    }
    for i in 0..want {
        let bit = view_off + i;
        let index = ((bit / 8) - first_byte) as usize;
        let mask: u8 = 1 << (bit % 8);
        if src[i as usize] != 0 {
            staging[index] |= mask;
        } else {
            staging[index] &= !mask;
        }
    }
    let targets = match plan_write(bm, src_block, first_pos, byte_len) {
        Ok(targets) => targets,
        Err(code) => return code as i64,
    };
    if let Err(code) = put_spans_stack(bm, src_block, &targets, &staging, stack) {
        return code as i64;
    }
    want
}

/// Byte-mapped read: gather each view byte from its forward-mapped source
/// position. The view end clamps the request (the oracle's `getBytes`
/// `Math.min`); a forward map past the source block's end is `-23`.
///
/// The copy itself goes through the ordinary block read path
/// (`plan_read` + `write_spans`) on the source block, so chain faults keep
/// the mem namespace's `-13` semantics.
pub(crate) fn byte_get(bm: u64, _block_id: i32, record: &GnMemMappedSub, offset: i64, dst: &mut [u8]) -> i64 {
    let view_off = offset - record.sub_offset;
    let view_end = record.sub_length;
    if view_off >= view_end {
        return 0;
    }
    let want = (dst.len() as i64).min(view_end - view_off);
    // Cycle check on this record alone: its source range must not resolve
    // back into the queried block (the mutual case is caught by the stack
    // in `resolve_inner`; a direct self-map is the one-step case here).
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return code as i64,
    };
    if let Err(code) = source_chain_guard(bm, _block_id, offset, src_block, src_base_off) {
        return code as i64;
    }
    // Plan every source byte first: any forward map past the source block
    // end (or past addNoWrap) refuses the whole read before dst moves.
    let mut positions: Vec<i64> = Vec::with_capacity(want as usize);
    for i in 0..want {
        let source_off = match map_offset(record, view_off + i) {
            Ok(value) => value,
            Err(code) => return code as i64,
        };
        let _ = add_no_wrap(record.source_base, source_off);
        // `map_offset` succeeded; the no-wrap check mirrors the oracle's
        // `mappedAddress.addNoWrap(...)` and its failure is -23 as well.
        if record.source_base.checked_add(source_off).is_none()
            || record.source_base.checked_add(source_off).unwrap() < 0
        {
            return overflow("mapped address overflow") as i64;
        }
        let block_pos = src_base_off + source_off;
        positions.push(block_pos);
    }
    // Read the touched source range in one plan: from the first position,
    // `want` source bytes may span skipped copies, so read
    // [first, last] and pick. The source block's own plan clamps at its end,
    // so the explicit end check below is what refuses a tail overrun.
    let first = positions[0];
    let last = positions[positions.len() - 1];
    let span_len = last - first + 1;
    let spans = match plan_read(bm, src_block, first, span_len) {
        Ok(spans) => spans,
        Err(code) => return code as i64,
    };
    // plan_read clamped at the source block end; a short plan means the
    // forward map ran past it.
    let planned: i64 = spans.iter().map(|span| span.len).sum();
    if planned < span_len {
        return overflow(&format!(
            "mapped source range runs past source block {} end",
            src_block
        )) as i64;
    }
    let mut staging = vec![0u8; span_len as usize];
    if let Err(code) = write_spans(bm, src_block, &spans, &mut staging) {
        return code as i64;
    }
    for (i, &pos) in positions.iter().enumerate() {
        dst[i] = staging[(pos - first) as usize];
    }
    want
}

/// C5a standalone-entry chain guard, kept verbatim for the `gn_mem_mapped_*`
/// surface: a non-cyclic chain into another mapped block is not served by
/// the standalone transfer path (its source read would land on a mapped
/// span of the source block, which the old `write_spans` could not serve);
/// the kernel path (`*_stack`) recurses instead. Since C5c the old
/// `write_spans`/`put_spans` serve mapped spans through the `*_stack`
/// helpers, so this guard now only catches a direct self-map for the
/// standalone entry (`resolve_inner` bound) — the chained case resolves
/// through the stack on the kernel path.
pub(crate) fn source_chain_guard(
    bm: u64,
    block_id: i32,
    offset: i64,
    src_block: i32,
    src_base_off: i64,
) -> Result<(), i32> {
    if covering_record(&mapped_records(bm, src_block), src_base_off).is_none() {
        return Ok(());
    }
    let mut stack = vec![block_id];
    match resolve_inner(bm, block_id, offset, &mut stack) {
        Ok(_) => Err(unsupported("chained mapped access is not served until C5c")),
        Err(code) => Err(code),
    }
}

/// Byte-mapped write: scatter each view byte to its forward-mapped source
/// position. Non-mapped copies (the skipped source bytes) are untouched —
/// the oracle writes only the mapped positions (`putBytes` walks
/// `getMappedSourceAddress` per byte).
pub(crate) fn byte_put(bm: u64, _block_id: i32, record: &GnMemMappedSub, offset: i64, src: &[u8]) -> i64 {
    let view_off = offset - record.sub_offset;
    // All-or-nothing at the view end (the resolve surface's rule): a write
    // that would cross the view end is -23, unlike the read-side clamp.
    let want = src.len() as i64;
    if view_off
        .checked_add(want)
        .map_or(true, |end| end > record.sub_length)
    {
        return overflow(&format!(
            "mapped write of {} byte(s) at view offset {} crosses the sub-block end {}",
            want, view_off, record.sub_length
        )) as i64;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return code as i64,
    };
    if src_block == _block_id {
        return cycle(&format!("cyclic mapped access through block {}", _block_id)) as i64;
    }
    // Plan stage: every position must exist before the first store, so a
    // refused write leaves the source untouched.
    let mut positions: Vec<i64> = Vec::with_capacity(want as usize);
    for i in 0..want {
        let source_off = match map_offset(record, view_off + i) {
            Ok(value) => value,
            Err(code) => return code as i64,
        };
        if record.source_base.checked_add(source_off).is_none()
            || record.source_base.checked_add(source_off).unwrap() < 0
        {
            return overflow("mapped address overflow") as i64;
        }
        positions.push(src_base_off + source_off);
    }
    // Store through the ordinary write path, one single-byte target per
    // position: plan_write refuses what cannot be stored (uninitialized
    // source bytes, unrecorded FileBytes layers) with the mem namespace's
    // codes, before any byte moves for that target.
    for (i, &pos) in positions.iter().enumerate() {
        let targets = match plan_write(bm, src_block, pos, 1) {
            Ok(targets) => targets,
            Err(code) => return code as i64,
        };
        if targets.iter().map(|target| target.span.len).sum::<i64>() < 1 {
            return overflow(&format!(
                "mapped source position {} is past source block {} end",
                pos, src_block
            )) as i64;
        }
        if let Err(code) = put_spans(bm, src_block, &targets, &src[i..i + 1]) {
            return code as i64;
        }
    }
    want
}
