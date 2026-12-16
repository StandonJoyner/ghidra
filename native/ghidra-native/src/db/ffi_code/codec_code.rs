use super::*;

#[no_mangle]
pub extern "C" fn gn_code_inst_encode(
    proto_id: i32,
    flags: u8,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let mut body = [0u8; 5];
        let n = match code::encode_instruction(proto_id, flags, &mut body) {
            Ok(n) => n,
            Err(error) => return malformed_body("Instructions", error),
        };
        if n > dst.len() {
            set_err(
                "code Instructions: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        dst[..n].copy_from_slice(&body[..n]);
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_data_encode(
    datatype_id: i64,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let mut body = [0u8; 8];
        let n = match code::encode_data(datatype_id, &mut body) {
            Ok(n) => n,
            Err(error) => return malformed_body("Data", error),
        };
        if n > dst.len() {
            set_err(
                "code Data: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        dst[..n].copy_from_slice(&body[..n]);
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_comment_encode(
    eol: *const u8,
    eol_len: i32,
    pre: *const u8,
    pre_len: i32,
    post: *const u8,
    post_len: i32,
    plate: *const u8,
    plate_len: i32,
    repeatable: *const u8,
    repeatable_len: i32,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let fields = code::CommentBody {
            eol: match blob_arg(eol, eol_len, "null EOL bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            pre: match blob_arg(pre, pre_len, "null Pre bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            post: match blob_arg(post, post_len, "null Post bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            plate: match blob_arg(plate, plate_len, "null Plate bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            repeatable: match blob_arg(repeatable, repeatable_len, "null Repeatable bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
        };
        let need = match code::comment_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Comments", error),
        };
        if need > dst.len() {
            set_err(
                "code Comments: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_comment(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Comments", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_inst_decode(
    body: *const u8,
    body_len: i32,
    out_proto_id: *mut i32,
    out_flags: *mut u8,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let proto = match require_out(out_proto_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let flags = match require_out(out_flags) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let (proto_id, flag) = match code::decode_instruction(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Instructions", error),
        };
        unsafe {
            *proto = proto_id;
            *flags = flag;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_data_decode(
    body: *const u8,
    body_len: i32,
    out_datatype_id: *mut i64,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let out = match require_out(out_datatype_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let datatype = match code::decode_data(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Data", error),
        };
        unsafe { *out = datatype };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_comment_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnCodeCommentFields,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let fields = match code::decode_comment(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Comments", error),
        };
        let (eol_off, eol_len) = match blob_slice(src, fields.eol) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (pre_off, pre_len) = match blob_slice(src, fields.pre) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (post_off, post_len) = match blob_slice(src, fields.post) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (plate_off, plate_len) = match blob_slice(src, fields.plate) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (repeat_off, repeat_len) = match blob_slice(src, fields.repeatable) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeCommentFields {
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
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_proto_encode(
    bytes: *const u8,
    bytes_len: i32,
    address: i64,
    in_delay_slot: u8,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let blob = match blob_arg(bytes, bytes_len, "null prototype bytes") {
            Ok(value) => value,
            Err(code) => return code,
        };
        let need = match code::prototype_body_len(blob) {
            Ok(n) => n,
            Err(error) => return malformed_body("Prototypes", error),
        };
        if need > dst.len() {
            set_err(
                "code Prototypes: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_prototype(blob, address, in_delay_slot != 0, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Prototypes", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_proto_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnCodeProtoFields,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let (bytes, address, in_delay_slot) = match code::decode_prototype(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Prototypes", error),
        };
        let (bytes_off, bytes_len) = match blob_slice(src, bytes) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeProtoFields {
                bytes_off,
                bytes_len,
                address,
                in_delay_slot: u8::from(in_delay_slot),
                pad: [0; 7],
            };
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_context_encode(
    text: *const u8,
    text_len: i32,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let blob = match blob_arg(text, text_len, "null context bytes") {
            Ok(value) => value,
            Err(code) => return code,
        };
        let need = match code::context_body_len(blob) {
            Ok(n) => n,
            Err(error) => return malformed_body("ContextTable", error),
        };
        if need > dst.len() {
            set_err(
                "code ContextTable: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_context(blob, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("ContextTable", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_context_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnCodeContextFields,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let text = match code::decode_context(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("ContextTable", error),
        };
        let (off, len) = match blob_slice(src, text) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeContextFields { off, len, pad: 0 };
        }
        GN_OK
    })
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_code_history_encode(
    address: i64,
    comment_type: u8,
    pos1: i32,
    pos2: i32,
    data: *const u8,
    data_len: i32,
    user: *const u8,
    user_len: i32,
    date: i64,
    out: *mut u8,
    out_cap: i32,
    out_used: *mut i32,
) -> i32 {
    ffi_body!({
        let dst = match out_slice(out, out_cap) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let used = match require_out(out_used) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let fields = code::HistoryBody {
            address,
            comment_type,
            pos1,
            pos2,
            data: match blob_arg(data, data_len, "null history data bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            user: match blob_arg(user, user_len, "null history user bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            date,
        };
        let need = match code::history_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("CommentHistory", error),
        };
        if need > dst.len() {
            set_err(
                "code CommentHistory: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_history(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("CommentHistory", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_code_history_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnCodeHistoryFields,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let fields = match code::decode_history(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("CommentHistory", error),
        };
        let (data_off, data_len) = match blob_slice(src, fields.data) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (user_off, user_len) = match blob_slice(src, fields.user) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnCodeHistoryFields {
                address: fields.address,
                comment_type: fields.comment_type,
                pad: [0; 3],
                pos1: fields.pos1,
                pos2: fields.pos2,
                data_off,
                data_len,
                user_off,
                user_len,
                date: fields.date,
            };
        }
        GN_OK
    })
}
