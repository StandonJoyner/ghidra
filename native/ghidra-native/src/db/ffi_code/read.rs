use super::*;

#[no_mangle]
pub extern "C" fn gn_code_inst_get(table: u64, key: i64, out: *mut GnCodeInst) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out = empty_inst(key) };
        match table::get_body(table, key) {
            Ok(None) => GN_OK,
            Ok(Some(body)) => match code::decode_instruction(&body) {
                Ok((proto_id, flags)) => {
                    unsafe {
                        *out = GnCodeInst {
                            key,
                            proto_id,
                            flags,
                            found: 1,
                            pad: [0; 2],
                        }
                    };
                    GN_OK
                }
                Err(error) => malformed_at("Instructions", key, error),
            },
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_code_inst_boundary(
    table: u64,
    min: i64,
    max: i64,
    start: i64,
    inclusive: u8,
    direction: u8,
    out: *mut GnCodeInst,
) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out = empty_inst(start) };
        match read_one(table, min, max, start, inclusive, direction) {
            Ok(None) => GN_OK,
            Ok(Some((key, body))) => match code::decode_instruction(&body) {
                Ok((proto_id, flags)) => {
                    unsafe {
                        *out = GnCodeInst {
                            key,
                            proto_id,
                            flags,
                            found: 1,
                            pad: [0; 2],
                        }
                    };
                    GN_OK
                }
                Err(error) => malformed_at("Instructions", key, error),
            },
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_code_data_get(table: u64, key: i64, out: *mut GnCodeData) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out = empty_data(key) };
        match table::get_body(table, key) {
            Ok(None) => GN_OK,
            Ok(Some(body)) => match code::decode_data(&body) {
                Ok(datatype_id) => {
                    unsafe {
                        *out = GnCodeData {
                            key,
                            datatype_id,
                            found: 1,
                            pad: [0; 7],
                        }
                    };
                    GN_OK
                }
                Err(error) => malformed_at("Data", key, error),
            },
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_code_data_boundary(
    table: u64,
    min: i64,
    max: i64,
    start: i64,
    inclusive: u8,
    direction: u8,
    out: *mut GnCodeData,
) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        unsafe { *out = empty_data(start) };
        match read_one(table, min, max, start, inclusive, direction) {
            Ok(None) => GN_OK,
            Ok(Some((key, body))) => match code::decode_data(&body) {
                Ok(datatype_id) => {
                    unsafe {
                        *out = GnCodeData {
                            key,
                            datatype_id,
                            found: 1,
                            pad: [0; 7],
                        }
                    };
                    GN_OK
                }
                Err(error) => malformed_at("Data", key, error),
            },
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_code_comment_get(
    table: u64,
    key: i64,
    out: *mut GnCodeComment,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_used: *mut i32,
    out_required: *mut i32,
) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_required = match require_out(out_required) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let dst = match out_slice(out_bytes, out_bytes_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        unsafe {
            *out = empty_comment(key);
            *out_used = 0;
            *out_required = 0;
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let body = match table::get_body(table, key) {
            Ok(Some(body)) => body,
            Ok(None) => return GN_OK,
            Err(code) => return code,
        };
        let fields = match code::decode_comment(&body) {
            Ok(fields) => fields,
            Err(error) => return malformed_at("Comments", key, error),
        };
        let total = blob_total(&[
            fields.eol,
            fields.pre,
            fields.post,
            fields.plate,
            fields.repeatable,
        ]);
        unsafe { *out_required = total as i32 };
        if total > dst.len() {
            set_err(
                "code Comments: output byte buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let mut at = 0usize;
        let (eol_off, eol_len) = match put_blob(dst, &mut at, fields.eol) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (pre_off, pre_len) = match put_blob(dst, &mut at, fields.pre) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (post_off, post_len) = match put_blob(dst, &mut at, fields.post) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (plate_off, plate_len) = match put_blob(dst, &mut at, fields.plate) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (repeat_off, repeat_len) = match put_blob(dst, &mut at, fields.repeatable) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeComment {
                key,
                found: 1,
                eol_off,
                eol_len,
                pre_off,
                pre_len,
                post_off,
                post_len,
                plate_off,
                plate_len,
                repeat_off,
                repeat_len,
            };
            *out_used = at as i32;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_proto_get(
    table: u64,
    proto_id: i64,
    out: *mut GnCodeProto,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_used: *mut i32,
    out_required: *mut i32,
) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_required = match require_out(out_required) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let dst = match out_slice(out_bytes, out_bytes_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        unsafe {
            *out = empty_proto(proto_id);
            *out_used = 0;
            *out_required = 0;
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let body = match table::get_body(table, proto_id) {
            Ok(Some(body)) => body,
            Ok(None) => return GN_OK,
            Err(code) => return code,
        };
        let (bytes, address, in_delay_slot) = match code::decode_prototype(&body) {
            Ok(value) => value,
            Err(error) => return malformed_at("Prototypes", proto_id, error),
        };
        let total = blob_total(&[bytes]);
        unsafe { *out_required = total as i32 };
        if total > dst.len() {
            set_err(
                "code Prototypes: output byte buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let mut at = 0usize;
        let (bytes_off, bytes_len) = match put_blob(dst, &mut at, bytes) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeProto {
                proto_id,
                address,
                bytes_off,
                bytes_len,
                in_delay_slot: u8::from(in_delay_slot),
                found: 1,
                pad: [0; 4],
            };
            *out_used = at as i32;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_context_get(
    table: u64,
    key: i64,
    out: *mut GnCodeContext,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_used: *mut i32,
    out_required: *mut i32,
) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_required = match require_out(out_required) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let dst = match out_slice(out_bytes, out_bytes_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        unsafe {
            *out = empty_context(key);
            *out_used = 0;
            *out_required = 0;
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let body = match table::get_body(table, key) {
            Ok(Some(body)) => body,
            Ok(None) => return GN_OK,
            Err(code) => return code,
        };
        let text = match code::decode_context(&body) {
            Ok(text) => text,
            Err(error) => return malformed_at("ContextTable", key, error),
        };
        let total = blob_total(&[text]);
        unsafe { *out_required = total as i32 };
        if total > dst.len() {
            set_err(
                "code ContextTable: output byte buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let mut at = 0usize;
        let (off, len) = match put_blob(dst, &mut at, text) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeContext {
                key,
                off,
                len,
                found: 1,
            };
            *out_used = at as i32;
        }
        GN_OK
    })
}
