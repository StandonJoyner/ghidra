//! `gn_code_*` C ABI — read-only LS-2 `code` projections (M1).
//!
//! The five code tables are read through the existing `gn_table_*` handles.
//! Bodies are decoded in Rust from the same flat `DBRecord.write` byte string,
//! so Java never builds a `DBRecord` for a projection read. Cursor handles are
//! family `0x03` (DA89); table handles remain the existing `gn_table_*` values.

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnCodeInst {
    pub key: i64,
    pub proto_id: i32,
    pub flags: u8,
    pub found: u8,
    pub pad: [u8; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnCodeData {
    pub key: i64,
    pub datatype_id: i64,
    pub found: u8,
    pub pad: [u8; 7],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnCodeComment {
    pub key: i64,
    pub found: i32,
    pub eol_off: i32,
    pub eol_len: i32,
    pub pre_off: i32,
    pub pre_len: i32,
    pub post_off: i32,
    pub post_len: i32,
    pub plate_off: i32,
    pub plate_len: i32,
    pub repeat_off: i32,
    pub repeat_len: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnCodeProto {
    pub proto_id: i64,
    pub address: i64,
    pub bytes_off: i32,
    pub bytes_len: i32,
    pub in_delay_slot: u8,
    pub found: u8,
    pub pad: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnCodeContext {
    pub key: i64,
    pub off: i32,
    pub len: i32,
    pub found: i32,
}

/// LS-2 code-M3: five `(offset, len)` pairs of a decoded `Comments` body.
/// `len == -1` means a null column; offsets are relative to the body start.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnCodeCommentFields {
    pub eol_off: i32,
    pub eol_len: i32,
    pub pre_off: i32,
    pub pre_len: i32,
    pub post_off: i32,
    pub post_len: i32,
    pub plate_off: i32,
    pub plate_len: i32,
    pub repeat_off: i32,
    pub repeat_len: i32,
}

use std::panic::{catch_unwind, AssertUnwindSafe};

/// LS-2 code-M3-4: decoded `Prototypes` body; `bytes_len == -1` is a null blob.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnCodeProtoFields {
    pub bytes_off: i32,
    pub bytes_len: i32,
    pub address: i64,
    pub in_delay_slot: u8,
    pub pad: [u8; 7],
}

/// LS-2b M2: decoded `Comment History` body; a blob `len == -1` is null.
/// repr(C) layout (48 B): address@0, comment_type@8, pos1@12, pos2@16,
/// data pair@20/24, user pair@28/32, pad@36..39, date@40 (8-aligned).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnCodeHistoryFields {
    pub address: i64,
    pub comment_type: u8,
    pub pad: [u8; 3],
    pub pos1: i32,
    pub pos2: i32,
    pub data_off: i32,
    pub data_len: i32,
    pub user_off: i32,
    pub user_len: i32,
    pub date: i64,
}

/// LS-2 code-M3-4: decoded `ContextTable` body; `len == -1` is null.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnCodeContextFields {
    pub off: i32,
    pub len: i32,
    pub pad: i32,
}

/// LS-5a M2: decoded `Category` body; `name_len == -1` is a null column.
/// repr(C) layout (16 B): name pair@0/4, parent@8 (8-aligned).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtCategoryFields {
    pub name_off: i32,
    pub name_len: i32,
    pub parent: i64,
}

/// LS-5a M2: decoded `ArchiveIDs` body; a blob `len == -1` is null.
/// repr(C) layout (40 B): domain pair@0/4, name pair@8/12, type_b@16,
/// pad0@17..23, last_sync@24 (8-aligned), dirty@32, pad1@33..39.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtArchiveFields {
    pub domain_off: i32,
    pub domain_len: i32,
    pub name_off: i32,
    pub name_len: i32,
    pub type_b: u8,
    pub pad0: [u8; 7],
    pub last_sync: i64,
    pub dirty: u8,
    pub pad1: [u8; 7],
}

/// LS-5a M2 second leg: decoded `Composite Data Types` body (13 columns);
/// a blob `len == -1` is null. repr(C) layout (88 B): name pair@0/4,
/// comment pair@8/12, is_union@16, pad0@17..23, category_id@24,
/// length@32, alignment@36, num_components@40, pad1@44..47,
/// source_archive_id@48, source_data_type_id@56, source_sync_time@64,
/// last_change_time@72, pack@80, min_align@84. Field order mirrors the
/// body column order; pinned by `dt_composite_fields_layout_is_pinned`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtCompositeFields {
    pub name_off: i32,
    pub name_len: i32,
    pub comment_off: i32,
    pub comment_len: i32,
    pub is_union: u8,
    pub pad0: [u8; 7],
    pub category_id: i64,
    pub length: i32,
    pub alignment: i32,
    pub num_components: i32,
    pub pad1: [u8; 4],
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
    pub pack: i32,
    pub min_align: i32,
}

/// LS-5a M2 second leg: decoded `Component Data Types` body (7 columns);
/// a blob `len == -1` is null. repr(C) layout (48 B): parent@0,
/// offset@8, pad0@12..15, data_type_id@16, field_name pair@24/28,
/// comment pair@32/36, component_size@40, ordinal@44. Field order
/// mirrors the body column order; pinned by
/// `dt_component_fields_layout_is_pinned`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtComponentFields {
    pub parent: i64,
    pub offset: i32,
    pub pad0: [u8; 4],
    pub data_type_id: i64,
    pub field_name_off: i32,
    pub field_name_len: i32,
    pub comment_off: i32,
    pub comment_len: i32,
    pub component_size: i32,
    pub ordinal: i32,
}

/// LS-5b M2: decoded `Typedefs` body (8 columns: LONG | SHORT | STRING |
/// LONG | LONG | LONG | LONG | LONG); `name_len == -1` is a null column.
/// repr(C) layout (64 B): data_type_id@0, flags@8 (i16), pad@10..11,
/// name pair@12/16, category_id@24, source_archive_id@32,
/// universal_data_type_id@40, source_sync_time@48, last_change_time@56.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafTypedefFields {
    pub data_type_id: i64,
    pub flags: i16,
    pub pad0: [u8; 2],
    pub name_off: i32,
    pub name_len: i32,
    pub category_id: i64,
    pub source_archive_id: i64,
    pub universal_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

/// LS-5b M2: decoded `Pointers` body (3 columns: LONG | LONG | BYTE).
/// repr(C) layout (24 B): data_type_id@0, category_id@8, length@16,
/// pad1@17..23.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafPointerFields {
    pub data_type_id: i64,
    pub category_id: i64,
    pub length: u8,
    pub pad0: [u8; 7],
}

/// LS-5b M2: decoded `Arrays` body (4 columns: LONG | INT | INT | LONG).
/// repr(C) layout (32 B): data_type_id@0, dimension@8, length@12,
/// pad0@16..23, category_id@24 (i64, 8-aligned).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafArrayFields {
    pub data_type_id: i64,
    pub dimension: i32,
    pub length: i32,
    pub pad0: [u8; 8],
    pub category_id: i64,
}

/// LS-5b M2: decoded `Enumeration Data Types` body (8 columns: STRING |
/// STRING | LONG | BYTE | LONG | LONG | LONG | LONG); a blob
/// `len == -1` is null. repr(C) layout (72 B): name pair@0/4, comment
/// pair@8/12, category_id@16 (aligned down from 16: i64 needs 8-align,
/// lands @16), size@24, pad0@25..31, source_archive_id@32,
/// source_data_type_id@40, source_sync_time@48, last_change_time@56.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafEnumFields {
    pub name_off: i32,
    pub name_len: i32,
    pub comment_off: i32,
    pub comment_len: i32,
    pub category_id: i64,
    pub size: u8,
    pub pad0: [u8; 7],
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

/// LS-5b M2: decoded `Enumeration Data Type Values` body (4 columns:
/// STRING | LONG | LONG | STRING); a blob `len == -1` is null.
/// repr(C) layout (40 B): name pair@0/4, value@8, enum_id@16,
/// comment pair@24/28, pad0@32..39.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafEnumValueFields {
    pub name_off: i32,
    pub name_len: i32,
    pub value: i64,
    pub enum_id: i64,
    pub comment_off: i32,
    pub comment_len: i32,
    pub pad0: [u8; 8],
}

/// LS-5b M2: decoded `Built-in datatypes` body (3 columns: STRING |
/// STRING | LONG); a blob `len == -1` is null. repr(C) layout (24 B):
/// name pair@0/4, class_name pair@8/12, category_id@16.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GnDtLeafBuiltinFields {
    pub name_off: i32,
    pub name_len: i32,
    pub class_name_off: i32,
    pub class_name_len: i32,
    pub category_id: i64,
}

use super::code;
use super::ffi_mem;
use super::table::{self, Bounds, Direction};
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

const GN_E_FAILURE: i32 = -1;
const GN_E_BUFFER_TOO_SMALL: i32 = -9;
/// Mission-local append-only code (`ghidra_native_db.h`): the `bm` memory
/// projection generation no longer matches `expected_gen` in a merge page.
const GN_E_STALE_SNAPSHOT: i32 = -10;

macro_rules! ffi_body {
    ($body:block) => {
        match catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(value) => value,
            Err(_) => {
                set_err("panic", GN_E_INTERNAL);
                GN_E_INTERNAL
            }
        }
    };
}

fn illegal(message: &str) -> i32 {
    set_err(message, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

fn malformed(table_name: &str, key: i64, what: &'static str) -> i32 {
    set_err(
        &format!("code {table_name} key {key}: malformed body ({what})"),
        GN_E_FAILURE,
    );
    GN_E_FAILURE
}

fn malformed_at(table_name: &str, key: i64, error: code::ProjectError) -> i32 {
    match error {
        code::ProjectError::Malformed(what) => malformed(table_name, key, what),
        // Cursor pages only ever decode; an encode-side error here means the
        // internal invariant broke. Answer -9 rather than a false "corrupt
        // body" so the anomaly stays visible in logs.
        code::ProjectError::MalformedOut(what) => {
            set_err(
                &format!("code {table_name} key {key}: unexpected encode error ({what})"),
                GN_E_BUFFER_TOO_SMALL,
            );
            GN_E_BUFFER_TOO_SMALL
        }
    }
}

/// Guard a length that crosses the FFI boundary as `i32`: anything above
/// `i32::MAX` is refused (`GN_E_ILLEGAL_ARG`) instead of silently truncating.
fn check_i32_len(len: usize) -> Result<i32, i32> {
    i32::try_from(len).map_err(|_| illegal("length exceeds i32 range"))
}

fn require_out<T>(pointer: *mut T) -> Result<*mut T, i32> {
    if pointer.is_null() {
        Err(illegal("null out pointer"))
    } else {
        Ok(pointer)
    }
}

fn parse_direction(direction: u8) -> Result<Direction, i32> {
    match direction {
        0 => Ok(Direction::Forward),
        1 => Ok(Direction::Reverse),
        _ => Err(illegal("direction must be 0 (forward) or 1 (reverse)")),
    }
}

fn empty_inst(key: i64) -> GnCodeInst {
    GnCodeInst {
        key,
        proto_id: 0,
        flags: 0,
        found: 0,
        pad: [0; 2],
    }
}

fn empty_data(key: i64) -> GnCodeData {
    GnCodeData {
        key,
        datatype_id: 0,
        found: 0,
        pad: [0; 7],
    }
}

fn empty_comment(key: i64) -> GnCodeComment {
    GnCodeComment {
        key,
        found: 0,
        eol_off: 0,
        eol_len: 0,
        pre_off: 0,
        pre_len: 0,
        post_off: 0,
        post_len: 0,
        plate_off: 0,
        plate_len: 0,
        repeat_off: 0,
        repeat_len: 0,
    }
}

fn empty_proto(key: i64) -> GnCodeProto {
    GnCodeProto {
        proto_id: key,
        address: 0,
        bytes_off: 0,
        bytes_len: 0,
        in_delay_slot: 0,
        found: 0,
        pad: [0; 4],
    }
}

fn empty_context(key: i64) -> GnCodeContext {
    GnCodeContext {
        key,
        off: 0,
        len: 0,
        found: 0,
    }
}

/// One positioned read, at most one record, no cursor slot.
fn read_one(
    table: u64,
    min: i64,
    max: i64,
    start: i64,
    inclusive: u8,
    direction: u8,
) -> Result<Option<(i64, Vec<u8>)>, i32> {
    if inclusive > 1 {
        return Err(illegal("inclusive must be 0 or 1"));
    }
    let dir = parse_direction(direction)?;
    if let Err(code) = table::ensure_linked() {
        return Err(code);
    }
    let bounds = Bounds {
        min_key: min,
        max_key: max,
        start_key: start,
        start_inclusive: inclusive != 0,
    };
    let page = table::read_at(table, bounds, dir, 64 * 1024, 1)?;
    let entries = code::decode_page_entries(&page.bytes, page.count)
        .map_err(|error| malformed_at("projection", start, error))?;
    Ok(entries.into_iter().next().map(|e| (e.key, e.body.to_vec())))
}

fn blob_total(blobs: &[Option<&[u8]>]) -> usize {
    blobs.iter().flatten().map(|b| b.len()).sum()
}

/// Copy one optional blob into `dst`; returns `(off, len)`, null -> `(0, -1)`.
fn put_blob(dst: &mut [u8], at: &mut usize, src: Option<&[u8]>) -> Result<(i32, i32), i32> {
    match src {
        None => Ok((0, -1)),
        Some(bytes) => {
            if *at + bytes.len() > dst.len() {
                return Err(GN_E_BUFFER_TOO_SMALL);
            }
            let off = check_i32_len(*at)?;
            let len = check_i32_len(bytes.len())?;
            dst[*at..*at + bytes.len()].copy_from_slice(bytes);
            *at += bytes.len();
            Ok((off, len))
        }
    }
}

fn out_slice<'a>(out: *mut u8, cap: i32) -> Result<&'a mut [u8], i32> {
    if cap < 0 {
        return Err(illegal("negative byte capacity"));
    }
    if out.is_null() && cap > 0 {
        return Err(illegal("null byte buffer"));
    }
    if cap == 0 {
        return Ok(&mut []);
    }
    Ok(unsafe { std::slice::from_raw_parts_mut(out, cap as usize) })
}

mod read;
pub use read::*;

mod cursor;
pub use cursor::*;

mod codec_common;
pub(crate) use codec_common::*;

mod codec_code;
pub use codec_code::*;

mod codec_datatype;
pub use codec_datatype::*;

mod merge;
pub use merge::*;

#[cfg(test)]
mod tests;
