use super::*;

/* ==================== LS-5a M2 datatype codec ==================== */

#[no_mangle]
pub extern "C" fn gn_dt_parent_encode(
    parent: i64,
    child: i64,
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
        let n = match code::encode_parent(parent, child, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("ParentChild", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_parent_decode(
    body: *const u8,
    body_len: i32,
    out_parent: *mut i64,
    out_child: *mut i64,
) -> i32 {
    ffi_body!({
        let src = match body_arg(body, body_len) {
            Ok(slice) => slice,
            Err(code) => return code,
        };
        let parent_out = match require_out(out_parent) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let child_out = match require_out(out_child) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let (parent, child) = match code::decode_parent(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("ParentChild", error),
        };
        unsafe {
            *parent_out = parent;
            *child_out = child;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_category_encode(
    name: *const u8,
    name_len: i32,
    parent: i64,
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
        let fields = code::CategoryBody {
            name: match blob_arg(name, name_len, "null category name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            parent,
        };
        let need = match code::category_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Category", error),
        };
        if need > dst.len() {
            set_err(
                "code Category: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_category(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Category", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_category_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtCategoryFields,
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
        let fields = match code::decode_category(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Category", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtCategoryFields {
                name_off,
                name_len,
                parent: fields.parent,
            };
        }
        GN_OK
    })
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_dt_archive_encode(
    domain: *const u8,
    domain_len: i32,
    name: *const u8,
    name_len: i32,
    type_b: u8,
    last_sync: i64,
    dirty: u8,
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
        let fields = code::ArchiveBody {
            domain: match blob_arg(domain, domain_len, "null archive domain bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            name: match blob_arg(name, name_len, "null archive name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            type_b,
            last_sync,
            dirty: dirty != 0,
        };
        let need = match code::archive_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("ArchiveIDs", error),
        };
        if need > dst.len() {
            set_err(
                "code ArchiveIDs: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_archive(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("ArchiveIDs", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_archive_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtArchiveFields,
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
        let fields = match code::decode_archive(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("ArchiveIDs", error),
        };
        let (domain_off, domain_len) = match blob_slice(src, fields.domain) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtArchiveFields {
                domain_off,
                domain_len,
                name_off,
                name_len,
                type_b: fields.type_b,
                pad0: [0; 7],
                last_sync: fields.last_sync,
                dirty: u8::from(fields.dirty),
                pad1: [0; 7],
            };
        }
        GN_OK
    })
}

/// LS-5a M2 second leg: encode one `Composite Data Types` body (13
/// columns, schema version 6, CompositeDBAdapterV5V6). Null STRINGs pass
/// a null segment with length -1; an empty STRING passes length 0.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_dt_composite_encode(
    name: *const u8,
    name_len: i32,
    comment: *const u8,
    comment_len: i32,
    is_union: u8,
    category_id: i64,
    length: i32,
    alignment: i32,
    num_components: i32,
    source_archive_id: i64,
    source_data_type_id: i64,
    source_sync_time: i64,
    last_change_time: i64,
    pack: i32,
    min_align: i32,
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
        let fields = code::CompositeBody {
            name: match blob_arg(name, name_len, "null composite name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            comment: match blob_arg(comment, comment_len, "null composite comment bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            is_union: is_union != 0,
            category_id,
            length,
            alignment,
            num_components,
            source_archive_id,
            source_data_type_id,
            source_sync_time,
            last_change_time,
            pack,
            min_align,
        };
        let need = match code::composite_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Composite Data Types", error),
        };
        if need > dst.len() {
            set_err(
                "code Composite Data Types: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_composite(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Composite Data Types", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_composite_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtCompositeFields,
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
        let fields = match code::decode_composite(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Composite Data Types", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (comment_off, comment_len) = match blob_slice(src, fields.comment) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtCompositeFields {
                name_off,
                name_len,
                comment_off,
                comment_len,
                is_union: u8::from(fields.is_union),
                pad0: [0; 7],
                category_id: fields.category_id,
                length: fields.length,
                alignment: fields.alignment,
                num_components: fields.num_components,
                pad1: [0; 4],
                source_archive_id: fields.source_archive_id,
                source_data_type_id: fields.source_data_type_id,
                source_sync_time: fields.source_sync_time,
                last_change_time: fields.last_change_time,
                pack: fields.pack,
                min_align: fields.min_align,
            };
        }
        GN_OK
    })
}

/// LS-5a M2 second leg: encode one `Component Data Types` body (7
/// columns, schema version 0, ComponentDBAdapterV0). Null STRINGs pass
/// a null segment with length -1; an empty STRING passes length 0.
#[no_mangle]
pub extern "C" fn gn_dt_component_encode(
    parent: i64,
    offset: i32,
    data_type_id: i64,
    field_name: *const u8,
    field_name_len: i32,
    comment: *const u8,
    comment_len: i32,
    component_size: i32,
    ordinal: i32,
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
        let fields = code::ComponentBody {
            parent,
            offset,
            data_type_id,
            field_name: match blob_arg(
                field_name,
                field_name_len,
                "null component field name bytes",
            ) {
                Ok(value) => value,
                Err(code) => return code,
            },
            comment: match blob_arg(comment, comment_len, "null component comment bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            size: component_size,
            ordinal,
        };
        let need = match code::component_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Component Data Types", error),
        };
        if need > dst.len() {
            set_err(
                "code Component Data Types: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_component(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Component Data Types", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_component_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtComponentFields,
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
        let fields = match code::decode_component(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Component Data Types", error),
        };
        let (field_name_off, field_name_len) = match blob_slice(src, fields.field_name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (comment_off, comment_len) = match blob_slice(src, fields.comment) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtComponentFields {
                parent: fields.parent,
                offset: fields.offset,
                pad0: [0; 4],
                data_type_id: fields.data_type_id,
                field_name_off,
                field_name_len,
                comment_off,
                comment_len,
                component_size: fields.size,
                ordinal: fields.ordinal,
            };
        }
        GN_OK
    })
}

/* ==================== LS-5b M2 datatype leaf codec ==================== */

/// LS-5b M2: encode one `Typedefs` body (8 columns, schema version 2,
/// TypedefDBAdapterV2). A null Name passes a null segment with length -1;
/// an empty Name passes length 0. Flags is a signed SHORT (2 bytes).
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_dt_leaf_typedef_encode(
    data_type_id: i64,
    flags: i16,
    name: *const u8,
    name_len: i32,
    category_id: i64,
    source_archive_id: i64,
    universal_data_type_id: i64,
    source_sync_time: i64,
    last_change_time: i64,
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
        let fields = code::LeafTypedefBody {
            data_type_id,
            flags,
            name: match blob_arg(name, name_len, "null typedef name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            category_id,
            source_archive_id,
            universal_data_type_id,
            source_sync_time,
            last_change_time,
        };
        let need = match code::leaf_typedef_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Typedefs", error),
        };
        if need > dst.len() {
            set_err(
                "code Typedefs: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_typedef(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Typedefs", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_typedef_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafTypedefFields,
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
        let fields = match code::decode_leaf_typedef(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Typedefs", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtLeafTypedefFields {
                data_type_id: fields.data_type_id,
                flags: fields.flags,
                pad0: [0; 2],
                name_off,
                name_len,
                category_id: fields.category_id,
                source_archive_id: fields.source_archive_id,
                universal_data_type_id: fields.universal_data_type_id,
                source_sync_time: fields.source_sync_time,
                last_change_time: fields.last_change_time,
            };
        }
        GN_OK
    })
}

/// LS-5b M2: encode one `Pointers` body (3 columns, schema version 2,
/// PointerDBAdapterV2). Length is a signed BYTE.
#[no_mangle]
pub extern "C" fn gn_dt_leaf_pointer_encode(
    data_type_id: i64,
    category_id: i64,
    length: u8,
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
        let fields = code::LeafPointerBody {
            data_type_id,
            category_id,
            length,
        };
        let need = match code::leaf_pointer_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Pointers", error),
        };
        if need > dst.len() {
            set_err(
                "code Pointers: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_pointer(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Pointers", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_pointer_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafPointerFields,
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
        let fields = match code::decode_leaf_pointer(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Pointers", error),
        };
        unsafe {
            *out = GnDtLeafPointerFields {
                data_type_id: fields.data_type_id,
                category_id: fields.category_id,
                length: fields.length,
                pad0: [0; 7],
            };
        }
        GN_OK
    })
}

/// LS-5b M2: encode one `Arrays` body (4 columns, schema version 1,
/// ArrayDBAdapterV1): Data Type ID, Dimension, Length, Cat ID.
#[no_mangle]
pub extern "C" fn gn_dt_leaf_array_encode(
    data_type_id: i64,
    dimension: i32,
    length: i32,
    category_id: i64,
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
        let fields = code::LeafArrayBody {
            data_type_id,
            dimension,
            length,
            category_id,
        };
        let need = match code::leaf_array_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Arrays", error),
        };
        if need > dst.len() {
            set_err(
                "code Arrays: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_array(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Arrays", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_array_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafArrayFields,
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
        let fields = match code::decode_leaf_array(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Arrays", error),
        };
        unsafe {
            *out = GnDtLeafArrayFields {
                data_type_id: fields.data_type_id,
                dimension: fields.dimension,
                length: fields.length,
                pad0: [0; 8],
                category_id: fields.category_id,
            };
        }
        GN_OK
    })
}

/// LS-5b M2: encode one `Enumeration Data Types` body (8 columns, schema
/// version 1, EnumDBAdapterV1). Null STRINGs pass a null segment with
/// length -1; an empty STRING passes length 0. Size is a signed BYTE.
#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_dt_leaf_enum_encode(
    name: *const u8,
    name_len: i32,
    comment: *const u8,
    comment_len: i32,
    category_id: i64,
    size: u8,
    source_archive_id: i64,
    source_data_type_id: i64,
    source_sync_time: i64,
    last_change_time: i64,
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
        let fields = code::LeafEnumBody {
            name: match blob_arg(name, name_len, "null enum name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            comment: match blob_arg(comment, comment_len, "null enum comment bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            category_id,
            size,
            source_archive_id,
            source_data_type_id,
            source_sync_time,
            last_change_time,
        };
        let need = match code::leaf_enum_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Enumeration Data Types", error),
        };
        if need > dst.len() {
            set_err(
                "code Enumeration Data Types: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_enum(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Enumeration Data Types", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_enum_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafEnumFields,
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
        let fields = match code::decode_leaf_enum(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Enumeration Data Types", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (comment_off, comment_len) = match blob_slice(src, fields.comment) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtLeafEnumFields {
                name_off,
                name_len,
                comment_off,
                comment_len,
                category_id: fields.category_id,
                size: fields.size,
                pad0: [0; 7],
                source_archive_id: fields.source_archive_id,
                source_data_type_id: fields.source_data_type_id,
                source_sync_time: fields.source_sync_time,
                last_change_time: fields.last_change_time,
            };
        }
        GN_OK
    })
}

/// LS-5b M2: encode one `Enumeration Data Type Values` body (4 columns,
/// schema version 1, EnumValueDBAdapterV1): Name, Value, Enum ID,
/// Comment. Null STRINGs pass a null segment with length -1.
#[no_mangle]
pub extern "C" fn gn_dt_leaf_enum_value_encode(
    name: *const u8,
    name_len: i32,
    value: i64,
    enum_id: i64,
    comment: *const u8,
    comment_len: i32,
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
        let fields = code::LeafEnumValueBody {
            name: match blob_arg(name, name_len, "null enum value name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            value,
            enum_id,
            comment: match blob_arg(comment, comment_len, "null enum value comment bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
        };
        let need = match code::leaf_enum_value_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Enumeration Data Type Values", error),
        };
        if need > dst.len() {
            set_err(
                "code Enumeration Data Type Values: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_enum_value(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Enumeration Data Type Values", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_enum_value_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafEnumValueFields,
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
        let fields = match code::decode_leaf_enum_value(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Enumeration Data Type Values", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (comment_off, comment_len) = match blob_slice(src, fields.comment) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtLeafEnumValueFields {
                name_off,
                name_len,
                value: fields.value,
                enum_id: fields.enum_id,
                comment_off,
                comment_len,
                pad0: [0; 8],
            };
        }
        GN_OK
    })
}

/// LS-5b M2: encode one `Built-in datatypes` body (3 columns, schema
/// version 0, BuiltinDBAdapterV0): Name, Class Name, Category ID. Null
/// STRINGs pass a null segment with length -1.
#[no_mangle]
pub extern "C" fn gn_dt_leaf_builtin_encode(
    name: *const u8,
    name_len: i32,
    class_name: *const u8,
    class_name_len: i32,
    category_id: i64,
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
        let fields = code::LeafBuiltinBody {
            name: match blob_arg(name, name_len, "null builtin name bytes") {
                Ok(value) => value,
                Err(code) => return code,
            },
            class_name: match blob_arg(class_name, class_name_len, "null builtin class name bytes")
            {
                Ok(value) => value,
                Err(code) => return code,
            },
            category_id,
        };
        let need = match code::leaf_builtin_body_len(&fields) {
            Ok(n) => n,
            Err(error) => return malformed_body("Built-in datatypes", error),
        };
        if need > dst.len() {
            set_err(
                "code Built-in datatypes: output buffer is too small",
                GN_E_BUFFER_TOO_SMALL,
            );
            return GN_E_BUFFER_TOO_SMALL;
        }
        let n = match code::encode_leaf_builtin(&fields, dst) {
            Ok(n) => n,
            Err(error) => return malformed_body("Built-in datatypes", error),
        };
        unsafe { *used = n as i32 };
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_dt_leaf_builtin_decode(
    body: *const u8,
    body_len: i32,
    out: *mut GnDtLeafBuiltinFields,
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
        let fields = match code::decode_leaf_builtin(src) {
            Ok(value) => value,
            Err(error) => return malformed_body("Built-in datatypes", error),
        };
        let (name_off, name_len) = match blob_slice(src, fields.name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        let (class_name_off, class_name_len) = match blob_slice(src, fields.class_name) {
            Ok(value) => value,
            Err(code) => return code,
        };
        unsafe {
            *out = GnDtLeafBuiltinFields {
                name_off,
                name_len,
                class_name_off,
                class_name_len,
                category_id: fields.category_id,
            };
        }
        GN_OK
    })
}
