use super::*;

/* ------------------------------------------------------------------ *
 * Standalone mapped get/put (plan-before-copy, same discipline as ffi_mem)
 * ------------------------------------------------------------------ */

/// Read `len` view bytes of `block_id` at `offset` through the registered
/// mapped record, returning the byte count or a negative code.
///
/// Byte-mapped reads clamp at the view end like the oracle's `getBytes`
/// (`Math.min`): an offset at/past the end serves 0. Bit-mapped reads are
/// all-or-nothing: any source byte past the source block's end is `-23`
/// with `dst` untouched.
#[no_mangle]
pub extern "C" fn gn_mem_mapped_get(
    bm: u64,
    block_id: i32,
    offset: i64,
    dst: *mut u8,
    len: i64,
) -> i64 {
    match catch_unwind(AssertUnwindSafe(|| {
        mapped_get_checked(bm, block_id, offset, dst, len)
    })) {
        Ok(count) => count,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            GN_E_INTERNAL as i64
        }
    }
}

/// Body of [`gn_mem_mapped_get`], inside the panic guard.
pub(crate) fn mapped_get_checked(bm: u64, block_id: i32, offset: i64, dst: *mut u8, len: i64) -> i64 {
    if let Err(code) = check_handle(bm) {
        return code as i64;
    }
    if offset < 0 {
        return illegal_arg(&format!("negative mapped offset {}", offset)) as i64;
    }
    if len < 0 {
        return illegal_arg(&format!("negative mapped length {}", len)) as i64;
    }
    if len == 0 {
        return 0;
    }
    if dst.is_null() {
        return illegal_arg("null mapped destination buffer") as i64;
    }
    // Alignment: the mapped read copies bytewise into a caller-owned slice
    // formed here, so no ABI alignment requirement applies (unlike
    // `gn_mem_get_into`, whose machine-word copy needs one).
    let records = mapped_records(bm, block_id);
    let record = match covering_record(&records, offset) {
        Some(record) => record,
        None => {
            if records.is_empty() {
                return unsupported(&format!("block {} has no mapped registration", block_id))
                    as i64;
            }
            // The oracle clamps `getBytes` at the sub-block end: a read that
            // starts at (or past) the view end copies zero bytes.
            return 0;
        }
    };
    // Safety: dst was checked non-NULL and len >= 0; the caller promised
    // `len` writable bytes.
    let dst_slice = unsafe { slice::from_raw_parts_mut(dst, len as usize) };
    if record.kind == 0 {
        bit_get(bm, block_id, &record, offset, dst_slice)
    } else {
        byte_get(bm, block_id, &record, offset, dst_slice)
    }
}

/// Write `len` view bytes of `block_id` at `offset` through the registered
/// mapped record, returning the byte count or a negative code.
///
/// Byte-mapped writes are all-or-nothing at the plan stage (a view overrun
/// is `-23`, like the resolve surface), bit-mapped writes likewise: every
/// touched source byte is validated in bounds before the first store.
#[no_mangle]
pub extern "C" fn gn_mem_mapped_put(
    bm: u64,
    block_id: i32,
    offset: i64,
    src: *const u8,
    len: i64,
) -> i64 {
    match catch_unwind(AssertUnwindSafe(|| {
        mapped_put_checked(bm, block_id, offset, src, len)
    })) {
        Ok(count) => count,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            GN_E_INTERNAL as i64
        }
    }
}

/// Body of [`gn_mem_mapped_put`], inside the panic guard.
pub(crate) fn mapped_put_checked(bm: u64, block_id: i32, offset: i64, src: *const u8, len: i64) -> i64 {
    if let Err(code) = check_handle(bm) {
        return code as i64;
    }
    if offset < 0 {
        return illegal_arg(&format!("negative mapped offset {}", offset)) as i64;
    }
    if len < 0 {
        return illegal_arg(&format!("negative mapped length {}", len)) as i64;
    }
    if len == 0 {
        return 0;
    }
    if src.is_null() {
        return illegal_arg("null mapped source buffer") as i64;
    }
    let records = mapped_records(bm, block_id);
    let record = match covering_record(&records, offset) {
        Some(record) => record,
        None => {
            return unsupported(&format!(
                "block {} has no mapped registration covering offset {}",
                block_id, offset
            )) as i64
        }
    };
    // Safety: src was checked non-NULL and len >= 0; the caller promised
    // `len` readable bytes.
    let src_slice = unsafe { slice::from_raw_parts(src, len as usize) };
    if record.kind == 0 {
        bit_put(bm, block_id, &record, offset, src_slice)
    } else {
        byte_put(bm, block_id, &record, offset, src_slice)
    }
}
