use super::*;

/* ------------------------------------------------------------------ *
 * Scheme codec (pure functions; `ByteMappingScheme.java`)
 * ------------------------------------------------------------------ */

/// Encode a byte-mapping ratio `m:s` into the persisted scheme integer.
///
/// Validation is the oracle's `validateMappingScheme` (`:307-314`): both
/// components in `1..=127` and `m <= s`, else the oracle throws
/// `IllegalArgumentException("invalid byte mapping ratio: m:s")` — here
/// `-22`. As in `MemoryMapDB.createByteMappedBlock` (`:1450-1456`), any 1:1
/// ratio is normalized to the canonical persisted `0`; every other valid
/// ratio packs `(m << 7) | s`.
pub fn encode_byte_scheme(m: u32, s: u32) -> Result<u32, i32> {
    if m == 0 || s == 0 || m > 127 || s > 127 || m > s {
        return Err(bad_scheme(&format!(
            "invalid byte mapping ratio: {}:{}",
            m, s
        )));
    }
    if m == 1 && s == 1 {
        return Ok(0);
    }
    Ok((m << 7) | s)
}

/// Decode a persisted scheme integer into its `(m, s)` ratio, refusing every
/// value outside the oracle's `(m << 7) | s` packing with `1 <= m <= s <= 127`
/// (the C4 `decode_byte_scheme`, promoted to `pub(crate)` for this reuse).
///
/// `0` decodes to the canonical 1:1 and `129` to the non-canonical 1:1;
/// both are the identity map (`isOneToOneMapping` judges `s <= 1`).
pub(crate) fn decode_scheme(scheme: u32) -> Option<(i64, i64)> {
    let scheme = i64::try_from(scheme).ok()?;
    let scheme_i32 = i32::try_from(scheme).ok()?;
    decode_byte_scheme(scheme_i32).map(|(m, s)| (m as i64, s as i64))
}

/// `addNoWrap` (`GenericAddress.addNoWrap`): `base + delta` with overflow or
/// a negative result refused. The resolver treats a negative sum exactly like
/// an overflow — both mean the mapped address left the address space the
/// oracle would have produced.
pub(crate) fn add_no_wrap(base: i64, delta: i64) -> Result<i64, i32> {
    match base.checked_add(delta) {
        Some(sum) if sum >= 0 => Ok(sum),
        _ => Err(overflow(&format!(
            "mapped address overflow: {} + {}",
            base, delta
        ))),
    }
}

/// Forward map, byte-mapped: view offset -> source offset within the mapped
/// range (`ByteMappingScheme.getMappedSourceAddress`, `:159-171`).
///
/// 1:1 is the identity. Otherwise `s * (off / m) + (off % m)`. `off < 0` is
/// illegal in the oracle; callers validate before calling, so this function
/// treats it as `-2` defensively via the debug invariants of its callers.
pub(crate) fn map_offset(sub: &GnMemMappedSub, offset_in_view: i64) -> Result<i64, i32> {
    debug_assert!(offset_in_view >= 0);
    if is_one_to_one_byte_scheme(sub.mapping_scheme as i32) {
        return Ok(offset_in_view);
    }
    let (m, s) = match decode_scheme(sub.mapping_scheme) {
        Some(pair) => pair,
        None => {
            return Err(bad_scheme(&format!(
                "invalid byte mapping ratio encoding: {}",
                sub.mapping_scheme
            )))
        }
    };
    // s * (off / m) + (off % m); every term is non-negative and bounded by
    // the view length validation at registration, so this cannot overflow
    // i64 for any record the kernel stored.
    let source = s
        .checked_mul(offset_in_view / m)
        .and_then(|head| head.checked_add(offset_in_view % m));
    match source {
        Some(value) => Ok(value),
        None => Err(overflow("mapped source offset overflow")),
    }
}

/// Reverse map, byte-mapped: source offset -> view offset
/// (`ByteMappingScheme.getMappedAddress`, `:186-207`).
///
/// Returns `Err(GN_MEM_MAPPED_UNSUPPORTED)` for the oracle's `null`: the
/// source byte is one of the skipped copies, `skipBack` is false and the next
/// mapped byte would land past the view end. With `skipBack` the byte falls
/// back to the previous mapped position. 1:1 is the identity (the oracle
/// performs no end check on that path; the caller bounds by the view).
pub(crate) fn unmap_offset(sub: &GnMemMappedSub, src_off: i64, skip_back: bool) -> Result<i64, i32> {
    if is_one_to_one_byte_scheme(sub.mapping_scheme as i32) {
        return Ok(src_off);
    }
    let (m, s) = match decode_scheme(sub.mapping_scheme) {
        Some(pair) => pair,
        None => {
            return Err(bad_scheme(&format!(
                "invalid byte mapping ratio encoding: {}",
                sub.mapping_scheme
            )))
        }
    };
    // mappedOff = m * (srcOff / s); mod = srcOff % s.
    let mut mapped = m * (src_off / s);
    let rem = src_off % s;
    if rem < m {
        mapped += rem;
    } else if !skip_back {
        mapped += m;
        // The oracle compares against the *block* size; here the bound is
        // the sub-block's view length, which is the same edge for a single
        // mapped sub-block covering the query.
        if mapped > sub.sub_length - 1 {
            return Err(unsupported(
                "source byte has no mapped view position (non-mapped copy)",
            ));
        }
    }
    Ok(mapped)
}

/// Effective bit length of a bit-mapped view: `length_bits` when nonzero,
/// else `sub_length * 8` — or `sub_length` itself when
/// `GN_MEM_MAPPED_FLAG_LENGTH_BITS` says the field already counts bits.
pub(crate) fn bit_length(sub: &GnMemMappedSub) -> i64 {
    if sub.length_bits != 0 {
        return sub.length_bits;
    }
    if sub.flags & GN_MEM_MAPPED_FLAG_LENGTH_BITS != 0 {
        return sub.sub_length;
    }
    sub.sub_length.saturating_mul(8)
}

/* ------------------------------------------------------------------ *
 * Scheme encode (pure FFI; no handle involved)
 * ------------------------------------------------------------------ */

/// Encode the byte-mapping ratio `m:s` and write the persisted scheme into
/// `*out` (`0` for 1:1, `(m << 7) | s` otherwise).
///
/// An invalid ratio is [`GN_MEM_MAPPED_BAD_SCHEME`] and writes nothing; a
/// NULL `out` is `-2` (checked after the ratio, so a bad ratio with a NULL
/// out still reports the scheme — the argument order the tests pin).
#[no_mangle]
pub extern "C" fn gn_mem_mapped_scheme_encode(m: u32, s: u32, out: *mut u32) -> i32 {
    ffi_body!({
        let encoded = match encode_byte_scheme(m, s) {
            Ok(value) => value,
            Err(code) => return code,
        };
        if out.is_null() {
            return illegal_arg("null scheme output");
        }
        // Safety: `out` was checked non-NULL; the caller promised one u32.
        unsafe { *out = encoded };
        GN_OK
    })
}
