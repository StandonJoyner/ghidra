use super::*;

/// Read one record body (§7.3).
///
/// Missing key: `GN_OK`, `*out_found = 0`, `*out_len = 0`. Found but
/// `out_cap < required`: `GN_E_BUFFER_TOO_SMALL` with the exact `*out_len` and
/// no partial write. A NULL `out_body` is a size probe: it behaves like
/// `out_cap == 0` so callers can ask for the length first.
#[no_mangle]
pub extern "C" fn gn_table_get(
    table: u64,
    key: i64,
    out_body: *mut u8,
    out_cap: i32,
    out_len: *mut i32,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({ get_impl(table, false, key, out_body, out_cap, out_len, out_found) })
}

/// Session counterpart of [`gn_table_get`] (L1′ prototype). Same result and
/// error codes; the session token skips the table-handle registry lookup.
#[no_mangle]
pub extern "C" fn gn_session_get(
    session: u64,
    key: i64,
    out_body: *mut u8,
    out_cap: i32,
    out_len: *mut i32,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({ get_impl(session, true, key, out_body, out_cap, out_len, out_found) })
}

pub(crate) fn get_impl(
    handle: u64,
    session: bool,
    key: i64,
    out_body: *mut u8,
    out_cap: i32,
    out_len: *mut i32,
    out_found: *mut u8,
) -> i32 {
    {
        let out_len = match require_out(out_len) {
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
            *out_len = 0;
            *out_found = 0;
        }
        if out_cap < 0 {
            return illegal("negative output capacity");
        }
        let body = if session {
            table::session_get_body(handle, key)
        } else {
            table::get_body(handle, key)
        };
        let body = match body {
            Ok(value) => value,
            Err(code) => return code,
        };
        let body = match body {
            Some(body) => body,
            None => return GN_OK,
        };
        unsafe {
            *out_len = body.len() as i32;
            *out_found = 1;
        }
        if body.is_empty() {
            return GN_OK;
        }
        if out_body.is_null() || (out_cap as usize) < body.len() {
            set_err("output buffer is too small", GN_E_BUFFER_TOO_SMALL);
            return GN_E_BUFFER_TOO_SMALL;
        }
        // Safety: `out_body` holds at least `out_cap >= body.len()` bytes.
        unsafe { std::ptr::copy_nonoverlapping(body.as_ptr(), out_body, body.len()) };
        GN_OK
    }
}

/// Store a record body and report the new root plus the insert flag (§7.3).
#[no_mangle]
pub extern "C" fn gn_table_put(
    table: u64,
    key: i64,
    body: *const u8,
    body_len: i32,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        put_impl(
            table,
            false,
            key,
            body,
            body_len,
            out_root_buffer_id,
            out_inserted,
        )
    })
}

/// Session counterpart of [`gn_table_put`] (L1′ prototype).
#[no_mangle]
pub extern "C" fn gn_session_put(
    session: u64,
    key: i64,
    body: *const u8,
    body_len: i32,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        put_impl(
            session,
            true,
            key,
            body,
            body_len,
            out_root_buffer_id,
            out_inserted,
        )
    })
}

pub(crate) fn put_impl(
    handle: u64,
    session: bool,
    key: i64,
    body: *const u8,
    body_len: i32,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    {
        let out_root = match require_out(out_root_buffer_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_inserted = match require_out(out_inserted) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_root = -1;
            *out_inserted = 0;
        }
        if body_len < 0 {
            return illegal("negative body length");
        }
        if body_len > 0 && body.is_null() {
            return illegal("null body pointer");
        }
        let body: &[u8] = if body_len == 0 {
            &[]
        } else {
            // Safety: the caller passes `body_len` readable bytes.
            unsafe { std::slice::from_raw_parts(body, body_len as usize) }
        };
        let result = if session {
            table::session_put_body(handle, key, body)
        } else {
            table::put_body(handle, key, body)
        };
        match result {
            Ok((root, inserted)) => {
                unsafe {
                    *out_root = root;
                    *out_inserted = u8::from(inserted);
                }
                GN_OK
            }
            Err(code) => code,
        }
    }
}

/// Put a record and invoke `observer` inside the located leaf, before the record
/// is replaced or inserted, so a caller maintaining a secondary index does not
/// pay a second descent to fetch the replaced body. `observer(ctx, key, NULL, 0)`
/// means the key is being inserted; a non-NULL body is the record being replaced.
#[no_mangle]
pub extern "C" fn gn_table_put_observed(
    table: u64,
    key: i64,
    body: *const u8,
    body_len: i32,
    observer: Option<unsafe extern "C" fn(*mut std::ffi::c_void, i64, *const u8, i32) -> i32>,
    observer_ctx: *mut std::ffi::c_void,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        put_observed_impl(
            table,
            false,
            key,
            body,
            body_len,
            observer,
            observer_ctx,
            out_root_buffer_id,
            out_inserted,
        )
    })
}

/// Session counterpart of [`gn_table_put_observed`] (L1′ prototype).
#[no_mangle]
pub extern "C" fn gn_session_put_observed(
    session: u64,
    key: i64,
    body: *const u8,
    body_len: i32,
    observer: Option<unsafe extern "C" fn(*mut std::ffi::c_void, i64, *const u8, i32) -> i32>,
    observer_ctx: *mut std::ffi::c_void,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        put_observed_impl(
            session,
            true,
            key,
            body,
            body_len,
            observer,
            observer_ctx,
            out_root_buffer_id,
            out_inserted,
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn put_observed_impl(
    handle: u64,
    session: bool,
    key: i64,
    body: *const u8,
    body_len: i32,
    observer: Option<unsafe extern "C" fn(*mut std::ffi::c_void, i64, *const u8, i32) -> i32>,
    observer_ctx: *mut std::ffi::c_void,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    {
        let observer = match observer {
            Some(callback) => callback,
            None => return illegal("null old-record observer"),
        };
        let out_root = match require_out(out_root_buffer_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_inserted = match require_out(out_inserted) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_root = -1;
            *out_inserted = 0;
        }
        if body_len < 0 {
            return illegal("negative body length");
        }
        if body_len > 0 && body.is_null() {
            return illegal("null body pointer");
        }
        let body: &[u8] = if body_len == 0 {
            &[]
        } else {
            // Safety: the caller passes `body_len` readable bytes.
            unsafe { std::slice::from_raw_parts(body, body_len as usize) }
        };
        // The observer may re-enter this ABI on another table (index maintenance)
        // and reuse the caller's scratch plane, so keep our own copy for the
        // duration of the put.
        let body = body.to_vec();
        let mut call = |old: Option<&[u8]>| -> Result<(), i32> {
            let (pointer, length) = match old {
                Some(bytes) => (bytes.as_ptr(), bytes.len() as i32),
                None => (std::ptr::null(), 0),
            };
            let rc = unsafe { observer(observer_ctx, key, pointer, length) };
            if rc == GN_OK {
                Ok(())
            } else {
                Err(rc)
            }
        };
        let result = if session {
            table::session_put_body_observed(handle, key, &body, &mut call)
        } else {
            table::put_body_observed(handle, key, &body, &mut call)
        };
        match result {
            Ok((root, inserted)) => {
                unsafe {
                    *out_root = root;
                    *out_inserted = u8::from(inserted);
                }
                GN_OK
            }
            Err(code) => code,
        }
    }
}

/// Report whether a key is present.
#[no_mangle]
pub extern "C" fn gn_table_has(table: u64, key: i64, out_found: *mut u8) -> i32 {
    ffi_body!({ has_impl(table, false, key, out_found) })
}

/// Session counterpart of [`gn_table_has`] (L1′ prototype).
#[no_mangle]
pub extern "C" fn gn_session_has(session: u64, key: i64, out_found: *mut u8) -> i32 {
    ffi_body!({ has_impl(session, true, key, out_found) })
}

pub(crate) fn has_impl(handle: u64, session: bool, key: i64, out_found: *mut u8) -> i32 {
    {
        let out_found = match require_out(out_found) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_found = 0 };
        let result = if session {
            table::session_has_key(handle, key)
        } else {
            table::has_key(handle, key)
        };
        match result {
            Ok(found) => {
                unsafe { *out_found = u8::from(found) };
                GN_OK
            }
            Err(code) => code,
        }
    }
}

/// Delete a record and report the new root plus the delete flag (§7.3).
#[no_mangle]
pub extern "C" fn gn_table_delete(
    table: u64,
    key: i64,
    out_root_buffer_id: *mut i32,
    out_deleted: *mut u8,
) -> i32 {
    ffi_body!({ delete_impl(table, false, key, out_root_buffer_id, out_deleted) })
}

/// Session counterpart of [`gn_table_delete`] (L1′ prototype).
#[no_mangle]
pub extern "C" fn gn_session_delete(
    session: u64,
    key: i64,
    out_root_buffer_id: *mut i32,
    out_deleted: *mut u8,
) -> i32 {
    ffi_body!({ delete_impl(session, true, key, out_root_buffer_id, out_deleted) })
}

/// Insert into a variable-string field-key table (LS-3 T2 Phase 3 probe,
/// DA132; splits, same-key updates and chained bodies since G7, DA173): the
/// table must be a `0x34`/`0x84` index table; a same-key put rewrites the row
/// and returns `inserted = 0`. `key` is the full stored key encoding
/// `[len][value][primaryKey]`.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_table_put_fieldkey(
    table: u64,
    key: *const u8,
    key_len: i32,
    body: *const u8,
    body_len: i32,
    out_root_buffer_id: *mut i32,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        let out_root = match require_out(out_root_buffer_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_inserted = match require_out(out_inserted) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_root = -1;
            *out_inserted = 0;
        }
        if key_len <= 0 || body_len < 0 {
            return illegal("bad field-key or body length");
        }
        if key.is_null() || (body_len > 0 && body.is_null()) {
            return illegal("null field-key or body pointer");
        }
        // Safety: the caller promised `key_len` readable key bytes and
        // `body_len` readable body bytes.
        let key = unsafe { std::slice::from_raw_parts(key, key_len as usize) };
        let body = if body_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(body, body_len as usize) }
        };
        match table::put_fieldkey_body(table, key, body) {
            Ok((root, inserted)) => {
                unsafe {
                    *out_root = root;
                    *out_inserted = u8::from(inserted);
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Delete from a variable-string field-key table (DA132 probe scope, see
/// [`gn_table_put_fieldkey`]). A missing key reports `out_deleted = 0`.
#[no_mangle]
pub extern "C" fn gn_table_delete_fieldkey(
    table: u64,
    key: *const u8,
    key_len: i32,
    out_root_buffer_id: *mut i32,
    out_deleted: *mut u8,
) -> i32 {
    ffi_body!({
        let out_root = match require_out(out_root_buffer_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_deleted = match require_out(out_deleted) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_root = -1;
            *out_deleted = 0;
        }
        if key_len <= 0 || key.is_null() {
            return illegal("bad field-key");
        }
        // Safety: the caller promised `key_len` readable key bytes.
        let key = unsafe { std::slice::from_raw_parts(key, key_len as usize) };
        match table::delete_fieldkey_body(table, key) {
            Ok((root, deleted)) => {
                unsafe {
                    *out_root = root;
                    *out_deleted = u8::from(deleted);
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

pub(crate) fn delete_impl(
    handle: u64,
    session: bool,
    key: i64,
    out_root_buffer_id: *mut i32,
    out_deleted: *mut u8,
) -> i32 {
    {
        let out_root = match require_out(out_root_buffer_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_deleted = match require_out(out_deleted) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe {
            *out_root = -1;
            *out_deleted = 0;
        }
        let result = if session {
            table::session_delete_key(handle, key)
        } else {
            table::delete_key(handle, key)
        };
        match result {
            Ok((root, deleted)) => {
                unsafe {
                    *out_root = root;
                    *out_deleted = u8::from(deleted);
                }
                GN_OK
            }
            Err(code) => code,
        }
    }
}
