use super::*;

/// Open a cursor and return its first page (§7.4).
///
/// `direction` is 0 (forward) or 1 (reverse); `min_key`/`max_key` are
/// inclusive, unbounded is `i64::MIN`/`i64::MAX`; `start_key` with
/// `start_inclusive = 0` starts strictly beyond the start key. A page which
/// stops on a full capacity returns `GN_OK` with the entries that fit and
/// `*out_has_more = 1`; when not even the first entry fits the cursor is still
/// reported (with `GN_E_BUFFER_TOO_SMALL`), so the caller can retry with a
/// larger buffer without losing its position.
#[no_mangle]
pub extern "C" fn gn_table_iter_open(
    table: u64,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        iter_open_impl(
            table,
            false,
            min_key,
            max_key,
            start_key,
            start_inclusive,
            direction,
            out_page,
            out_page_cap,
            out_bytes,
            out_count,
            out_has_more,
            out_cursor,
        )
    })
}

/// Session counterpart of [`gn_table_iter_open`] (L1′ prototype). The cursor it
/// returns is an ordinary cursor handle; later pages go through
/// [`gn_table_iter_next_page`].
#[no_mangle]
pub extern "C" fn gn_session_iter_open(
    session: u64,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        iter_open_impl(
            session,
            true,
            min_key,
            max_key,
            start_key,
            start_inclusive,
            direction,
            out_page,
            out_page_cap,
            out_bytes,
            out_count,
            out_has_more,
            out_cursor,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn iter_open_impl(
    handle: u64,
    session: bool,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    {
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_bytes = 0;
            *out_count = 0;
            *out_has_more = 0;
            *out_cursor = 0;
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() && out_page_cap > 0 {
            return illegal("null page pointer");
        }
        let direction = match parse_direction(direction) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let start_inclusive = match start_inclusive {
            0 => false,
            1 => true,
            _ => return illegal("start_inclusive must be 0 or 1"),
        };
        let bounds = Bounds {
            min_key,
            max_key,
            start_key,
            start_inclusive,
        };
        let opened = if session {
            table::session_open_cursor(handle, bounds)
        } else {
            table::open_cursor(handle, bounds)
        };
        let cursor = match opened {
            Ok(value) => value,
            Err(code) => return code,
        };
        match table::next_page(cursor, direction, out_page_cap as usize) {
            Ok(page) => {
                unsafe { *out_cursor = cursor };
                write_page(out_page, out_bytes, out_count, out_has_more, &page)
            }
            Err(code) => {
                // Never leak the cursor of a failed open.
                let _ = table::close_cursor(cursor);
                code
            }
        }
    }
}

/// Continue a cursor in `direction` (§7.4).
///
/// A page which stops because the *next* entry does not fit is not an error: it
/// returns `GN_OK` with the entries that fit and `*out_has_more = 1`, and the
/// next call resumes at the entry that did not fit. Only a page where not even
/// the first entry fits returns `GN_E_BUFFER_TOO_SMALL`, with `*out_bytes`
/// required, `*out_count = 0`, `*out_has_more = 1`, nothing written and no
/// position change; retrying the same direction then returns that same entry.
/// `out_page == NULL` with `out_page_cap == 0` is a probe: it reports
/// `GN_OK`/count 0/has_more 0 when no entry remains and the required size
/// otherwise.
#[no_mangle]
pub extern "C" fn gn_table_iter_next_page(
    cursor: u64,
    direction: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_bytes = 0;
            *out_count = 0;
            *out_has_more = 0;
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() && out_page_cap > 0 {
            return illegal("null page pointer");
        }
        let direction = match parse_direction(direction) {
            Ok(value) => value,
            Err(code) => return code,
        };
        match table::next_page(cursor, direction, out_page_cap as usize) {
            Ok(page) => write_page(out_page, out_bytes, out_count, out_has_more, &page),
            Err(code) => code,
        }
    })
}

/// Positioned read with an optional cursor (P5 window read).
///
/// `max_records == 1` is a one-shot read: no cursor slot is created, the first
/// matching record is returned, and `*out_cursor` stays 0. A larger
/// `max_records` returns up to that many records and a cursor for
/// [`gn_table_read_window`], so a caller can continue without another descent.
/// The page envelope is the same `[key][bodyLen][body]` layout used by
/// `gn_table_iter_open`. A page which does not fit even one record reports
/// `GN_E_BUFFER_TOO_SMALL`, writes nothing, closes the cursor and lets the
/// caller retry with the reported size.
#[no_mangle]
pub extern "C" fn gn_table_read_at(
    table: u64,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    max_records: i32,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        read_at_impl(
            table,
            false,
            min_key,
            max_key,
            start_key,
            start_inclusive,
            direction,
            max_records,
            out_page,
            out_page_cap,
            out_bytes,
            out_count,
            out_has_more,
            out_cursor,
        )
    })
}

/// Session counterpart of [`gn_table_read_at`] (L1′ prototype).
#[no_mangle]
pub extern "C" fn gn_session_read_at(
    session: u64,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    max_records: i32,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        read_at_impl(
            session,
            true,
            min_key,
            max_key,
            start_key,
            start_inclusive,
            direction,
            max_records,
            out_page,
            out_page_cap,
            out_bytes,
            out_count,
            out_has_more,
            out_cursor,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn read_at_impl(
    handle: u64,
    session: bool,
    min_key: i64,
    max_key: i64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    max_records: i32,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_cursor: *mut u64,
) -> i32 {
    {
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_bytes = 0;
            *out_count = 0;
            *out_has_more = 0;
            *out_cursor = 0;
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() && out_page_cap > 0 {
            return illegal("null page pointer");
        }
        if max_records < 1 {
            return illegal("max_records must be at least 1");
        }
        let direction = match parse_direction(direction) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let start_inclusive = match start_inclusive {
            0 => false,
            1 => true,
            _ => return illegal("start_inclusive must be 0 or 1"),
        };
        let bounds = Bounds {
            min_key,
            max_key,
            start_key,
            start_inclusive,
        };
        let max_records = max_records as usize;
        if max_records == 1 {
            let read = if session {
                table::session_read_at(handle, bounds, direction, out_page_cap as usize, 1)
            } else {
                table::read_at(handle, bounds, direction, out_page_cap as usize, 1)
            };
            return match read {
                Ok(page) => write_page(out_page, out_bytes, out_count, out_has_more, &page),
                Err(code) => code,
            };
        }
        let opened = if session {
            table::session_open_cursor(handle, bounds)
        } else {
            table::open_cursor(handle, bounds)
        };
        let cursor = match opened {
            Ok(value) => value,
            Err(code) => return code,
        };
        match table::next_page_limited(cursor, direction, out_page_cap as usize, max_records) {
            Ok(page) => {
                let rc = write_page(out_page, out_bytes, out_count, out_has_more, &page);
                if rc == crate::GN_OK {
                    unsafe { *out_cursor = cursor };
                } else {
                    // Nothing was written and the caller retries the open.
                    let _ = table::close_cursor(cursor);
                }
                rc
            }
            Err(code) => {
                let _ = table::close_cursor(cursor);
                code
            }
        }
    }
}

/// Continue a window read (§P5). Resumes strictly beyond the last key returned
/// by the previous window; a page with no remaining record reports count 0 and
/// `*out_has_more = 0`.
#[no_mangle]
pub extern "C" fn gn_table_read_window(
    cursor: u64,
    direction: u8,
    max_records: i32,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_bytes = 0;
            *out_count = 0;
            *out_has_more = 0;
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() && out_page_cap > 0 {
            return illegal("null page pointer");
        }
        if max_records < 1 {
            return illegal("max_records must be at least 1");
        }
        let direction = match parse_direction(direction) {
            Ok(value) => value,
            Err(code) => return code,
        };
        match table::next_page_limited(
            cursor,
            direction,
            out_page_cap as usize,
            max_records as usize,
        ) {
            Ok(page) => write_page(out_page, out_bytes, out_count, out_has_more, &page),
            Err(code) => code,
        }
    })
}

/// Smallest key in an inclusive range without creating a cursor (task 14d-2).
///
/// A single descent (plus a short sibling walk at a leaf boundary). `*out_found`
/// is 0 when the range holds no record; the table is never modified.
#[no_mangle]
pub extern "C" fn gn_table_first_key_in_range(
    table: u64,
    min_key: i64,
    max_key: i64,
    out_key: *mut i64,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({
        let out_key = match require_out(out_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_found = match require_out(out_found) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_key = 0;
            *out_found = 0;
        }
        match table::first_key_in_range(table, min_key, max_key) {
            Ok(Some(key)) => {
                unsafe {
                    *out_key = key;
                    *out_found = 1;
                }
                GN_OK
            }
            Ok(None) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Largest key in an inclusive range without creating a cursor (task 14d-2).
#[no_mangle]
pub extern "C" fn gn_table_last_key_in_range(
    table: u64,
    min_key: i64,
    max_key: i64,
    out_key: *mut i64,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({
        let out_key = match require_out(out_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_found = match require_out(out_found) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_key = 0;
            *out_found = 0;
        }
        match table::last_key_in_range(table, min_key, max_key) {
            Ok(Some(key)) => {
                unsafe {
                    *out_key = key;
                    *out_found = 1;
                }
                GN_OK
            }
            Ok(None) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Open a cursor with a direction-agnostic first window (DA61).
///
/// The window is the leaf holding `anchor`, in ascending key order, starting at
/// its first in-range entry. `*out_anchor_index` is the position in the returned
/// window of the first entry satisfying the anchor predicate (`>= anchor` when
/// `anchor_inclusive` is 1, `> anchor` otherwise), or the window length when no
/// entry matches. `*out_has_prev` reports that entries before the window may
/// still be in range. Capacity follows [`gn_table_iter_open`]: when the whole
/// window does not fit, `GN_E_BUFFER_TOO_SMALL` reports the required bytes and
/// the caller retries; the returned cursor is closed by the caller.
#[no_mangle]
pub extern "C" fn gn_table_iter_open_anchored(
    table: u64,
    min_key: i64,
    max_key: i64,
    anchor: i64,
    anchor_inclusive: u8,
    out_page: *mut u8,
    out_page_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_has_prev: *mut u8,
    out_anchor_index: *mut i32,
    out_cursor: *mut u64,
) -> i32 {
    ffi_body!({
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_prev = match require_out(out_has_prev) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_anchor_index = match require_out(out_anchor_index) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_cursor = match require_out(out_cursor) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_bytes = 0;
            *out_count = 0;
            *out_has_more = 0;
            *out_has_prev = 0;
            *out_anchor_index = 0;
            *out_cursor = 0;
        }
        if out_page_cap < 0 {
            return illegal("negative page capacity");
        }
        if out_page.is_null() && out_page_cap > 0 {
            return illegal("null page pointer");
        }
        let anchor_inclusive = match anchor_inclusive {
            0 => false,
            1 => true,
            _ => return illegal("anchor_inclusive must be 0 or 1"),
        };
        let bounds = Bounds {
            min_key,
            max_key,
            start_key: anchor,
            start_inclusive: anchor_inclusive,
        };
        match table::open_cursor_anchored(
            table,
            bounds,
            anchor,
            anchor_inclusive,
            out_page_cap as usize,
        ) {
            Ok((cursor, page)) => {
                unsafe {
                    *out_cursor = cursor;
                    *out_has_prev = u8::from(page.has_prev);
                    *out_anchor_index = page.anchor_index;
                }
                write_page(out_page, out_bytes, out_count, out_has_more, &page.page)
            }
            Err(code) => code,
        }
    })
}

/// Release a cursor. Unknown handles report `GN_E_BAD_HANDLE`.
#[no_mangle]
pub extern "C" fn gn_table_iter_close(cursor: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let rc = match table::close_cursor(cursor) {
            Ok(()) => GN_OK,
            Err(code) => code,
        };
        rc
    })
}
