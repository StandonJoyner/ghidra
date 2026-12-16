use super::*;

/// Open a read-only ascending iterator over a raw-key table (§7.4 extension).
///
/// Long-key tables use [`gn_table_iter_open`]; this entry point exists for the
/// index backing tables (`key_type` `0x33`, `0x34`, `0x36`), whose node families
/// hold field bytes rather than `i64` keys. The returned handle is closed through
/// the ordinary [`gn_table_iter_close`], so callers keep a single close path.
#[no_mangle]
pub extern "C" fn gn_table_raw_iter_open(table: u64, out_cursor: *mut u64) -> i32 {
    ffi_body!({
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out_cursor = 0 };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::raw_iter_open(table) {
            Ok(handle) => {
                unsafe { *out_cursor = handle };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Open a read-only descending iterator over a raw-key table (§7.4 extension).
///
/// The backward twin of [`gn_table_raw_iter_open`]: the scan starts at the last leaf
/// and runs towards the first, so a descending index stream needs no buffering. The
/// handle closes through [`gn_table_iter_close`] like the ascending one, and
/// [`gn_table_raw_iter_next_page`] serves both directions.
#[no_mangle]
pub extern "C" fn gn_table_raw_iter_open_reverse(table: u64, out_cursor: *mut u64) -> i32 {
    ffi_body!({
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out_cursor = 0 };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::raw_iter_open_reverse(table) {
            Ok(handle) => {
                unsafe { *out_cursor = handle };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Open a read-only iterator over a raw-key range (§7.4 extension).
///
/// `min_flags`/`max_flags` are `0` for "no bound on this side", `1` for an inclusive
/// bound and `2` for an exclusive one; `direction` is `0` for ascending and `1` for
/// descending. Bounds compare as unsigned bytes, the order the Java `BTree` search uses
/// for `Field.getBinaryData()`, so a caller can pass `IndexField` bytes verbatim. A
/// range no key satisfies opens an iterator whose first page is empty, not an error.
/// Variable-string keys (0x34, DA130) compare by decoded Java string order
/// instead (see `table::KeyOrder::var_pk`); their bound bytes are the full
/// stored encoding including the length prefix.
#[no_mangle]
pub extern "C" fn gn_table_raw_iter_open_range(
    table: u64,
    min: *const u8,
    min_len: i32,
    min_flags: u8,
    max: *const u8,
    max_len: i32,
    max_flags: u8,
    direction: u8,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out_cursor = 0 };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let lower = match bound_from(min, min_len, min_flags) {
            Ok(bound) => bound,
            Err(code) => return code,
        };
        let upper = match bound_from(max, max_len, max_flags) {
            Ok(bound) => bound,
            Err(code) => return code,
        };
        let reverse = match direction {
            0 => false,
            1 => true,
            _ => return illegal("unknown raw-key direction"),
        };
        match table::raw_iter_open_range(table, lower, upper, reverse) {
            Ok(handle) => {
                unsafe { *out_cursor = handle };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Decode one optional byte-key bound: `flags` `0` = absent, `1` = inclusive, `2` =
/// exclusive.
pub(crate) fn bound_from(bytes: *const u8, length: i32, flags: u8) -> Result<Option<KeyBound>, i32> {
    if flags == 0 {
        if length != 0 || !bytes.is_null() {
            return Err(illegal("bound flags say absent but bytes were passed"));
        }
        return Ok(None);
    }
    if flags > 2 {
        return Err(illegal("unknown raw-key bound flags"));
    }
    if length <= 0 {
        return Err(illegal("bound bytes missing"));
    }
    if bytes.is_null() {
        return Err(illegal("null bound bytes"));
    }
    // Safety: the caller passes `length` readable bytes for the duration of the call.
    let key = unsafe { std::slice::from_raw_parts(bytes, length as usize) }.to_vec();
    Ok(Some(KeyBound {
        key,
        inclusive: flags == 1,
    }))
}

/// Next page of a raw-key iterator: `[keyLen:u32be][key][bodyLen:i32be][body]`.
///
/// Keys are the node's own bytes (an index key is `value || primary key`; a
/// primary-key table's key is the key field) and bodies the record bytes, so
/// nothing is reinterpreted as a long key. `out_page_cap` is a byte budget and an
/// entry is never split: a page that cannot hold even one entry writes nothing,
/// reports the entry's size in `*out_bytes` and answers `GN_E_BUFFER_TOO_SMALL`,
/// so a retry with a larger page sees the same entry.
#[no_mangle]
pub extern "C" fn gn_table_raw_iter_next_page(
    cursor: u64,
    direction: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_entries: *mut i32,
    out_bytes: *mut i32,
) -> i32 {
    ffi_body!({
        let out_entries = match require_out(out_entries) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe {
            *out_entries = 0;
            *out_bytes = 0;
        }
        let direction = match parse_direction(direction) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let reverse = match table::raw_iter_direction(cursor) {
            Ok(value) => value,
            Err(code) => return code,
        };
        if (direction == Direction::Reverse) != reverse {
            return illegal("page direction does not match the cursor's direction");
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() {
            return illegal("null page pointer");
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let (rows, required) = match table::raw_iter_next_page(cursor, out_page_cap as usize) {
            Ok(page) => page,
            Err(code) => return code,
        };
        if let Some(required) = required {
            // Nothing was written and the row stays pending: report the retry size.
            unsafe {
                *out_bytes = required;
                *out_entries = 0;
            }
            set_err("page output buffer is too small", GN_E_BUFFER_TOO_SMALL);
            return GN_E_BUFFER_TOO_SMALL;
        }
        let mut page: Vec<u8> = Vec::with_capacity(out_page_cap as usize);
        for (key, body) in &rows {
            page.extend_from_slice(&(key.len() as u32).to_be_bytes());
            page.extend_from_slice(key);
            page.extend_from_slice(&(body.len() as i32).to_be_bytes());
            page.extend_from_slice(body);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(page.as_ptr(), out_page, page.len());
            *out_entries = rows.len() as i32;
            *out_bytes = page.len() as i32;
        }
        GN_OK
    })
}

/// Mutations this table has seen through the kernel (`>= 0`), or a negative
/// code.
///
/// The Java side compares this with `Table.modCount` before serving a cached
/// page: a kernel write that the Java counter never saw has to invalidate the
/// page, and this is the only signal that can say so. Conservative by design
/// — a failed write counts, because the engine's own `view_epoch` already
/// treats a failed write as "may have touched a page".
#[no_mangle]
pub extern "C" fn gn_table_mod_count(table: u64, out: *mut i64) -> i32 {
    ffi_body!({ mod_count_impl(table, out) })
}

pub(crate) fn mod_count_impl(table: u64, out: *mut i64) -> i32 {
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    match table::table_mod_count(table) {
        Ok(count) => {
            unsafe {
                *out = count as i64;
            }
            GN_OK
        }
        Err(code) => code,
    }
}
