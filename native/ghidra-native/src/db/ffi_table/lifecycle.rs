use super::*;

/// Open a table over a live native buffer manager (§7.3).
///
/// `root_buffer_id < 0` denotes an empty table. The table binds `bmgr` for its
/// whole lifetime and never closes it. On failure `*out_table` is 0.
#[no_mangle]
pub extern "C" fn gn_table_open(
    bmgr: u64,
    root_buffer_id: i32,
    key_type: u8,
    schema_version: i32,
    field_types: *const u8,
    field_types_len: i32,
    out_table: *mut u64,
) -> i32 {
    ffi_body!({
        let out_table = match require_out(out_table) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out_table = 0 };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        if field_types_len < 0 {
            return illegal("negative field type count");
        }
        let field_types: &[u8] = if field_types_len == 0 {
            &[]
        } else {
            if field_types.is_null() {
                return illegal("null field type pointer");
            }
            // Safety: the caller passes `field_types_len` readable bytes.
            unsafe { std::slice::from_raw_parts(field_types, field_types_len as usize) }
        };
        let schema_version = match u8::try_from(schema_version) {
            Ok(value) => value,
            Err(_) => return illegal("schema version out of range"),
        };
        let fixed_length = match parse_schema(key_type, field_types) {
            Ok(value) => value,
            Err(code) => return code,
        };
        match table::open_table_typed(
            bmgr,
            root_buffer_id,
            schema_version,
            field_types,
            fixed_length,
            key_type,
        ) {
            Ok(handle) => {
                unsafe { *out_table = handle };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Close the table and every cursor built on it. Idempotent (§7.3).
#[no_mangle]
pub extern "C" fn gn_table_close(table: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::close_table(table) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Release the table handle. Idempotent, including for unknown handles.
#[no_mangle]
pub extern "C" fn gn_table_dispose(table: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::dispose_table(table) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Bind a session to a live table handle (L1′ prototype). The session is
/// closed exactly once, before the table; `*out_session` is 0 on failure.
#[no_mangle]
pub extern "C" fn gn_session_open(table: u64, out_session: *mut u64) -> i32 {
    ffi_body!({
        let out_session = match require_out(out_session) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out_session = 0 };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::session_open(table) {
            Ok(session) => {
                unsafe { *out_session = session };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Release a session token (L1′ prototype). The token must not be reused.
#[no_mangle]
pub extern "C" fn gn_session_close(session: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::session_close(session) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Register a zero-copy view of one record (L1′ prototype, step 2).
///
/// Given a start key, an inclusivity flag and a direction, descend once and
/// return the record's location inside the already-loaded page image: token in
/// `*out_view`, byte offset and length inside that image, and the record key.
/// No body is copied and no page is assembled. `*out_found = 0` means the range
/// is empty. `GN_E_ILLEGAL_STATE` means the record exists but its bytes are not
/// inside a page image (an indirect variable record, or a tree read without the
/// image store); the caller must keep the copying read.
#[no_mangle]
pub extern "C" fn gn_session_lookup_view(
    session: u64,
    start_key: i64,
    start_inclusive: u8,
    direction: u8,
    out_view: *mut u64,
    out_offset: *mut u64,
    out_length: *mut u64,
    out_key: *mut i64,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({
        let out_view = match require_out(out_view) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_offset = match require_out(out_offset) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_length = match require_out(out_length) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_key = match require_out(out_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_found = match require_out(out_found) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe {
            *out_view = 0;
            *out_offset = 0;
            *out_length = 0;
            *out_key = 0;
            *out_found = 0;
        }
        if let Err(code) = table::ensure_linked() {
            return code;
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
        match table::session_lookup_view(session, start_key, start_inclusive, direction) {
            Ok(Some((view, offset, length, key))) => {
                unsafe {
                    *out_view = view;
                    *out_offset = offset;
                    *out_length = length;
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

/// Resolve a view token to `(address, length, key)` in its page image.
///
/// The address is borrowed: it stays valid only until `gn_session_view_release`
/// or any write/close/invalidate on the session, and the caller must not keep it
/// across another table call. `GN_E_ILLEGAL_STATE` means the token is stale or
/// unknown; the caller falls back to the copying read.
#[no_mangle]
pub extern "C" fn gn_session_view(
    session: u64,
    view: u64,
    out_address: *mut u64,
    out_length: *mut u64,
    out_key: *mut i64,
) -> i32 {
    ffi_body!({
        let out_address = match require_out(out_address) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_length = match require_out(out_length) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_key = match require_out(out_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe {
            *out_address = 0;
            *out_length = 0;
            *out_key = 0;
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::session_view(session, view) {
            Ok(Some((address, length, key))) => {
                unsafe {
                    *out_address = address;
                    *out_length = length;
                    *out_key = key;
                }
                GN_OK
            }
            Ok(None) => {
                set_err("view is stale or unknown", table::GN_E_ILLEGAL_STATE);
                table::GN_E_ILLEGAL_STATE
            }
            Err(code) => code,
        }
    })
}

/// Drop one view. Releasing an unknown or already stale token succeeds.
#[no_mangle]
pub extern "C" fn gn_session_view_release(session: u64, view: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::session_view_release(session, view) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Invalidate every view of the session (undo/redo and close hook).
#[no_mangle]
pub extern "C" fn gn_session_invalidate_views(session: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::session_invalidate_views(session) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}
