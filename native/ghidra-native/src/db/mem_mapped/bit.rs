use super::*;

/* ------------------------------------------------------------------ *
 * Bit-mapped transfer (LSB-first; oracle `getBitOverlayByte`/`doPutByte`)
 * ------------------------------------------------------------------ */

/// Read `len` view bytes (bits) at `offset`: bit `i` of the result is view
/// bit `offset + i`, produced LSB-first from the source byte that holds it.
///
/// All-or-nothing: the whole touched source range is validated against the
/// source block end before `dst` moves, so a runaway read is `-23` with the
/// destination untouched (the oracle surfaces address overflow the same
/// way, minus its swallowed-catch quirks — M-DEC-7). The view end clamps
/// the request like the byte path's `Math.min`, except that a request
/// starting inside the view and running past the *source* extent is `-23`.
pub(crate) fn bit_get(bm: u64, _block_id: i32, record: &GnMemMappedSub, offset: i64, dst: &mut [u8]) -> i64 {
    let bits = bit_length(record);
    let view_off = offset - record.sub_offset;
    if view_off >= bits {
        return 0;
    }
    let want = (dst.len() as i64).min(bits - view_off);
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return code as i64,
    };
    if src_block == _block_id {
        return cycle(&format!("cyclic mapped access through block {}", _block_id)) as i64;
    }
    let first_byte = view_off / 8;
    let last_byte = (view_off + want - 1) / 8;
    let byte_len = last_byte - first_byte + 1;
    // addNoWrap on both ends of the touched source range.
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
    if let Err(code) = write_spans(bm, src_block, &spans, &mut staging) {
        return code as i64;
    }
    for i in 0..want {
        let bit = view_off + i;
        let byte = staging[((bit / 8) - first_byte) as usize];
        dst[i as usize] = (byte >> (bit % 8)) & 0x01;
    }
    want
}

/// Write `len` view bytes (bits) at `offset`: a nonzero input byte sets the
/// bit, zero clears it, all other bits preserved (`doPutByte`).
///
/// All-or-nothing at the plan stage: the touched source bytes are read
/// first (validating the whole range against the source block end), the new
/// bytes are computed in staging, and only then stored through the ordinary
/// write path — so a refused write leaves the source untouched.
pub(crate) fn bit_put(bm: u64, _block_id: i32, record: &GnMemMappedSub, offset: i64, src: &[u8]) -> i64 {
    let bits = bit_length(record);
    let view_off = offset - record.sub_offset;
    let want = src.len() as i64;
    if view_off.checked_add(want).map_or(true, |end| end > bits) {
        return overflow(&format!(
            "bit-mapped write of {} bit(s) at view offset {} crosses the sub-block end {} bits",
            want, view_off, bits
        )) as i64;
    }
    let (src_block, src_base_off) = match source_hit(bm, record) {
        Ok(pair) => pair,
        Err(code) => return code as i64,
    };
    if src_block == _block_id {
        return cycle(&format!("cyclic mapped access through block {}", _block_id)) as i64;
    }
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
    if let Err(code) = write_spans(bm, src_block, &spans, &mut staging) {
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
    if let Err(code) = put_spans(bm, src_block, &targets, &staging) {
        return code as i64;
    }
    want
}
