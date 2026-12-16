//! `gn_table_*` C ABI — long-key table facade over a native table engine.
//!
//! The ABI is frozen in `docs/programdb/design/l1-table-dbrecord-design.md` §7
//! and mirrored by `include/ghidra_native_db.h`. Every body runs inside
//! `catch_unwind`; a panic becomes `GN_E_INTERNAL`, never an unwind into the
//! JVM. Handles are opaque `u64` slot+generation values, failure details go to
//! the thread-local `gn_last_error()`, and every buffer is caller-allocated and
//! caller-owned: no Rust-owned allocation ever escapes an export.
//!
//! The production storage behind the ABI is the persistent B+ tree engine in
//! [`super::btree::engine`]. The process-local `BTreeMap` is used only under
//! `cfg(test)` / the `test-table-engine` feature for ABI/FFM contract tests.

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::ffi_bfile::{monitor_cancelled, GnMonitor};
use super::table::{self, Bounds, Direction, KeyBound, Page, Stats, GN_E_BUFFER_TOO_SMALL};
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

const GN_E_CANCELLED: i32 = -6;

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

fn require_out<T>(pointer: *mut T) -> Result<*mut T, i32> {
    if pointer.is_null() {
        Err(illegal("null out pointer"))
    } else {
        Ok(pointer)
    }
}

/// Value of `gn_table_statistics` (§7.2); mirrors `db.TableStatistics`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GnTableStatistics {
    pub buffer_count: i32,
    pub size: i32,
    pub interior_node_count: i32,
    pub record_node_count: i32,
    pub chained_buffer_count: i32,
}

/// Value of `gn_table_get_shape` (`LS-4` 缺口②): the same five node counters plus
/// the row count Java needs as a cache-invalidation signal.
///
/// `record_count` is `i64` because `db.Table.getRecordCount()` is a `long`; the
/// field sits after five `i32`s, so it lands at offset 24 with the 8-byte
/// alignment the other side must reproduce.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GnTableShape {
    pub buffer_count: i32,
    pub size: i32,
    pub interior_node_count: i32,
    pub record_node_count: i32,
    pub chained_buffer_count: i32,
    pub record_count: i64,
}

fn parse_direction(direction: u8) -> Result<Direction, i32> {
    match direction {
        0 => Ok(Direction::Forward),
        1 => Ok(Direction::Reverse),
        _ => Err(illegal("direction must be 0 (forward) or 1 (reverse)")),
    }
}

/// Body length of one field type, or `None` for a variable-length field.
///
/// Field type numbers come from `db.Field` (BYTE 0, SHORT 1, INT 2, LONG 3,
/// STRING 4, BINARY 5, BOOLEAN 6, FIXED_10 7).
fn field_length(field_type: u8) -> Option<i32> {
    match field_type {
        0 | 6 => Some(1),
        1 => Some(2),
        2 => Some(4),
        3 => Some(8),
        4 | 5 => None,
        7 => Some(10),
        _ => None,
    }
}

/// Parse an encoded field type list and return the fixed body length.
///
/// Mirrors `Schema.initializeFields`/`Schema.parseSparseColumnIndexes`
/// (`Ghidra/Framework/DB/src/main/java/db/Schema.java:281-336`): types `0..=7`,
/// then at most one `-1` extension group holding the sparse column list.
/// `Ok(None)` means the schema is variable length (a string/binary field or a
/// non-empty sparse list), so no body length can be checked up front.
pub(crate) fn parse_schema(key_type: u8, field_types: &[u8]) -> Result<Option<i32>, i32> {
    const EXTENSION_INDICATOR: u8 = 0xff;
    const SPARSE_FIELD_LIST_EXTENSION: u8 = 1;

    // Field-key tables carry no record codec here: their bodies are reachable
    // only through the raw-key iterator, so nothing about them can be
    // length-checked at open time. An unknown key type still fails here, before
    // a handle exists.
    if !table::check_key_type(key_type)? {
        return Ok(None);
    }

    let mut fixed_length: i32 = 0;
    let mut variable = false;
    let mut field_count: usize = 0;
    let mut at = 0usize;
    while at < field_types.len() {
        let field_type = field_types[at];
        at += 1;
        if field_type == EXTENSION_INDICATOR {
            break;
        }
        match field_length(field_type) {
            Some(length) => fixed_length = fixed_length.saturating_add(length),
            None => {
                if field_type > 7 {
                    return Err(illegal("unsupported field type"));
                }
                variable = true;
            }
        }
        field_count += 1;
    }

    if at < field_types.len() {
        let extension = field_types[at];
        at += 1;
        if extension != SPARSE_FIELD_LIST_EXTENSION {
            return Err(illegal("unsupported field extension"));
        }
        let mut columns: Vec<u8> = Vec::new();
        while at < field_types.len() && field_types[at] != EXTENSION_INDICATOR {
            let column = field_types[at];
            at += 1;
            if column > 127 || column as usize >= field_count {
                return Err(illegal("sparse column index out of range"));
            }
            if columns.contains(&column) {
                return Err(illegal("duplicate sparse column index"));
            }
            columns.push(column);
        }
        // `Schema` consumes exactly one extension group; anything still left is
        // a malformed encoding.
        if at != field_types.len() {
            return Err(illegal("unsupported trailing schema extension"));
        }
        variable |= !columns.is_empty();
    }

    Ok(if variable { None } else { Some(fixed_length) })
}

/// Copy a page into caller memory and report the two-phase result.
///
/// `page.required` is only set when not a single entry fits. That case is
/// answered before any copy, so the caller's plane is untouched and the retry
/// sees exactly the same entry.
fn write_page(
    out_page: *mut u8,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    page: &Page,
) -> i32 {
    if let Some(required) = page.required {
        // Nothing was written: report the size retry and keep the position.
        unsafe {
            *out_bytes = required;
            *out_count = 0;
            *out_has_more = 1;
        }
        set_err("page output buffer is too small", GN_E_BUFFER_TOO_SMALL);
        return GN_E_BUFFER_TOO_SMALL;
    }
    unsafe {
        *out_bytes = page.bytes.len() as i32;
        *out_count = page.count;
        *out_has_more = u8::from(page.has_more);
    }
    // The engine only fills `bytes` when the whole page fits the caller's
    // capacity, so this copy never truncates an entry.
    if !page.bytes.is_empty() {
        unsafe { std::ptr::copy_nonoverlapping(page.bytes.as_ptr(), out_page, page.bytes.len()) };
    }
    GN_OK
}

mod lifecycle;
pub use lifecycle::*;

mod crud;
pub use crud::*;

mod iter;
pub use iter::*;

mod meta;
pub use meta::*;

mod raw_iter;
pub use raw_iter::*;

#[cfg(test)]
mod tests;
