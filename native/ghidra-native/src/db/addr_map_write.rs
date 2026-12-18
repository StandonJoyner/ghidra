//! LS-4 A13 (DA179) W1: `ADDRESS MAP` V1 row writes.
//!
//! This module is the kernel half of `AddressMapDBAdapterV1.setEntries` and
//! `.addBaseAddress` (`AddressMapDBAdapterV1.java:120-164`). It owns exactly
//! three things:
//!
//! * the row body codec for the V1 three-column schema `Space Name` (String),
//!   `Segment` (Int), `Deleted` (Boolean) - the same byte layout `db.Record`
//!   writes, so a row produced here is byte-identical to the Java row;
//! * the batch/dense key rule of `setEntries` (`0..count-1`, table must be
//!   empty) and the explicit-key append rule of `addBaseAddress` (`key >= 0`,
//!   key absent);
//! * rollback: a failed batch deletes the rows it wrote in reverse, so the
//!   upgrade path never leaves a half table.
//!
//! Root persistence (A12/A03): this writer bypasses `Table.putRecord`, so no
//! Java caller consumes `gn_table_put`'s `out_root`. The writes therefore go
//! through [`table::put_body_persisting_root`] / [`table::delete_key_persisting_root`],
//! which rewrite the bound master record's root column in the same transaction;
//! otherwise undo would reset the engine root to `-1` and redo/reopen could not
//! find the tree.
//!
//! What stays in Java: the `Deleted_<name>[_<segment>]` naming rule, the
//! `segment != 0` suffix and `deleted -> segment = 0` normalisation, the
//! `Address` construction, the base-address array bookkeeping and every
//! address-arithmetic helper (`encodeRelative` / `encodeAbsolute` /
//! `getBaseAddressIndex` / `getKeyRanges`). A key is never derived from
//! `gn_table_get_shape.record_count`: the append key is supplied by the
//! caller, and the count is only the "table is empty" test of `setEntries`.
//!
//! Append-only (DA192 precedent): the header gains two new symbols and one new
//! struct; no existing export, struct layout or error code changes and
//! `GN_ABI_VERSION` is not bumped. Errors reuse `GN_E_ILLEGAL_ARG` (-4),
//! `GN_E_ILLEGAL_STATE` (-7), the table engine's `GN_E_BAD_HANDLE` (-100) and
//! `GN_E_INTERNAL` (-101).

#![allow(unused_unsafe)]

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use super::ffi_table::{gn_table_get_shape, gn_table_has, GnTableShape};
use super::table;
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

/// `AddressMapDBAdapterV1.setEntries` refuses a non-empty table with
/// `IllegalStateException`; `addBaseAddress` computes the key as
/// `addresses.length`, so an existing key is the same illegal state.
const GN_E_ILLEGAL_STATE: i32 = -7;

/// The `StringField` length is a signed big-endian `int`; the kernel keeps the
/// Java-side practical ceiling the design names (16-bit name).
const MAX_SPACE_NAME_LEN: i32 = 65535;

/// Upper bound on one batch so a corrupt count cannot turn into an unbounded
/// loop (the same guard shape as `MAX_SUBS` in `mem_struct.rs`).
const MAX_ENTRIES: i32 = 1 << 20;

/// One `ADDRESS MAP` V1 row as the C ABI carries it (`gn_addr_map_row_v1`).
///
/// `deleted` is a `uint8_t` on the wire because a C `bool` is not part of the
/// frozen ABI; only 0 and 1 are accepted.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct GnAddrMapRowV1 {
    /// UTF-8 bytes, not NUL-terminated.
    pub space_name_utf8: *const u8,
    /// Byte length of [`Self::space_name_utf8`]; must be in `1..=65535`.
    pub space_name_len: i32,
    /// Java `IntField` segment.
    pub segment: i32,
    /// Java `BooleanField`: 0 = false, 1 = true.
    pub deleted: u8,
}

/// A validated row, borrowed from the caller's buffers.
#[derive(Clone, Copy)]
struct RowInput<'a> {
    space_name: &'a [u8],
    segment: i32,
    deleted: bool,
}

/// The four table operations this unit needs. The production implementation
/// wraps a `gn_handle`; the unit tests drive a process-local mock so the
/// rollback order and the "no half table" rule are pinned without a linker.
trait RowTable {
    fn record_count(&self) -> Result<i64, i32>;
    fn has(&self, key: i64) -> Result<bool, i32>;
    /// Insert or replace; `true` when the key was absent.
    fn put(&self, key: i64, body: &[u8]) -> Result<bool, i32>;
    fn delete(&self, key: i64) -> Result<(), i32>;
}

/// The production [`RowTable`] over the engine's table handle.
struct HandleTable(u64);

impl RowTable for HandleTable {
    fn record_count(&self) -> Result<i64, i32> {
        let mut shape = GnTableShape {
            buffer_count: 0,
            size: 0,
            interior_node_count: 0,
            record_node_count: 0,
            chained_buffer_count: 0,
            record_count: 0,
        };
        let rc = gn_table_get_shape(self.0, &mut shape);
        if rc != GN_OK {
            return Err(rc);
        }
        Ok(shape.record_count)
    }

    fn has(&self, key: i64) -> Result<bool, i32> {
        let mut found = 0u8;
        let rc = gn_table_has(self.0, key, &mut found);
        if rc != GN_OK {
            return Err(rc);
        }
        Ok(found != 0)
    }

    fn put(&self, key: i64, body: &[u8]) -> Result<bool, i32> {
        // `gn_table_put` reports `out_root` for its Java caller to write into
        // the master record. This writer has no such caller (A13), so use the
        // kernel-side put that persists the root itself (A03 pattern); otherwise
        // undo frees the leaf and redo/reopen cannot find the tree.
        let (_root, inserted) = table::put_body_persisting_root(self.0, key, body)?;
        Ok(inserted)
    }

    fn delete(&self, key: i64) -> Result<(), i32> {
        // Rollback deletes must persist their root too (`-1` when the last row
        // goes away), for the same undo/redo reason as `put`.
        let (_root, deleted) = table::delete_key_persisting_root(self.0, key)?;
        if !deleted {
            return Err(GN_E_INTERNAL);
        }
        Ok(())
    }
}

fn illegal(message: &str) -> i32 {
    set_err(message, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

fn illegal_state(message: &str) -> i32 {
    set_err(message, GN_E_ILLEGAL_STATE);
    GN_E_ILLEGAL_STATE
}

fn internal(message: &str) -> i32 {
    set_err(message, GN_E_INTERNAL);
    GN_E_INTERNAL
}

/// `StringField` writes `[BE4 len][UTF-8]`, `IntField` a `BE4`, `BooleanField`
/// one byte. A row is those three fields in schema order, with no header.
fn encode_row(row: &RowInput<'_>) -> Vec<u8> {
    let mut body = Vec::with_capacity(4 + row.space_name.len() + 4 + 1);
    body.extend_from_slice(&(row.space_name.len() as i32).to_be_bytes());
    body.extend_from_slice(row.space_name);
    body.extend_from_slice(&row.segment.to_be_bytes());
    body.push(u8::from(row.deleted));
    body
}

fn validate_row(row: &RowInput<'_>) -> Result<(), i32> {
    if row.space_name.is_empty() {
        return Err(illegal("empty Space Name"));
    }
    if row.space_name.len() > MAX_SPACE_NAME_LEN as usize {
        return Err(illegal("Space Name exceeds 65535 bytes"));
    }
    Ok(())
}

fn parse_deleted(raw: u8) -> Result<bool, i32> {
    match raw {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(illegal("deleted must be 0 or 1")),
    }
}

/// Undo the rows a failed batch wrote, newest first.
fn rollback<T: RowTable>(table: &T, written: &[i64]) -> Result<(), i32> {
    for key in written.iter().rev() {
        if table.delete(*key).is_err() {
            return Err(internal(
                "Address Map rollback failed; a partly written table remains",
            ));
        }
    }
    Ok(())
}

/// `setEntries`: empty table, dense keys `0..count-1`, atomic.
///
/// Every row is validated and its body encoded before the first write, so a
/// bad name or an already-present key costs nothing. A write failure deletes
/// the rows this call wrote in reverse and reports the original code.
fn put_entries_with<T: RowTable>(table: &T, rows: &[RowInput<'_>]) -> Result<i32, i32> {
    if table.record_count()? != 0 {
        return Err(illegal_state("the Address Map table is not empty"));
    }
    let mut bodies = Vec::with_capacity(rows.len());
    for row in rows {
        validate_row(row)?;
        bodies.push(encode_row(row));
    }
    for index in 0..rows.len() {
        if table.has(index as i64)? {
            return Err(illegal_state("the Address Map key is already present"));
        }
    }
    let mut written: Vec<i64> = Vec::with_capacity(rows.len());
    for (index, body) in bodies.iter().enumerate() {
        let key = index as i64;
        match table.put(key, body) {
            Ok(true) => written.push(key),
            Ok(false) => {
                // The key appeared after the presence check. The replaced row
                // is not this call's, so only the earlier rows are rolled back.
                rollback(table, &written)?;
                return Err(illegal_state("the Address Map key is already present"));
            }
            Err(code) => {
                rollback(table, &written)?;
                return Err(code);
            }
        }
    }
    Ok(written.len() as i32)
}

/// `addBaseAddress`: explicit key, append-only.
///
/// The caller (Java) supplies `key = addresses.length`; the kernel validates
/// it and never derives it from the table shape, whose record count is a
/// committed-state view and may lag inside a transaction.
fn append_with<T: RowTable>(table: &T, key: i64, row: &RowInput<'_>) -> Result<(), i32> {
    if key < 0 {
        return Err(illegal("negative Address Map key"));
    }
    validate_row(row)?;
    if table.has(key)? {
        return Err(illegal_state("the Address Map key is already present"));
    }
    let body = encode_row(row);
    if !table.put(key, &body)? {
        return Err(illegal_state("the Address Map key is already present"));
    }
    Ok(())
}

macro_rules! ffi_body {
    ($body:block) => {
        match catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(value) => value,
            Err(_) => internal("panic"),
        }
    };
}

fn require_out<T>(pointer: *mut T, what: &str) -> Result<*mut T, i32> {
    if pointer.is_null() {
        Err(illegal(what))
    } else {
        Ok(pointer)
    }
}

/// Copy one ABI row into a borrowed [`RowInput`], validating every field that
/// does not need the table.
fn read_row<'a>(row: &'a GnAddrMapRowV1) -> Result<RowInput<'a>, i32> {
    if row.space_name_len < 0 {
        return Err(illegal("negative Space Name length"));
    }
    if row.space_name_len == 0 {
        return Err(illegal("empty Space Name"));
    }
    if row.space_name_len > MAX_SPACE_NAME_LEN {
        return Err(illegal("Space Name exceeds 65535 bytes"));
    }
    if row.space_name_utf8.is_null() {
        return Err(illegal("null Space Name pointer"));
    }
    // Safety: the caller guarantees `space_name_len` readable bytes.
    let space_name =
        unsafe { slice::from_raw_parts(row.space_name_utf8, row.space_name_len as usize) };
    let deleted = parse_deleted(row.deleted)?;
    Ok(RowInput {
        space_name,
        segment: row.segment,
        deleted,
    })
}

/// `gn_addr_map_put_entries`: write a dense `0..count-1` batch into an empty
/// `ADDRESS MAP` table. On any failure the rows written by this call are
/// deleted in reverse and `*out_written` is 0.
#[no_mangle]
pub extern "C" fn gn_addr_map_put_entries(
    table: u64,
    rows: *const GnAddrMapRowV1,
    count: i32,
    out_written: *mut i32,
) -> i32 {
    ffi_body!({
        if let Err(code) = require_out(out_written, "null out_written pointer") {
            return code;
        }
        // Safety: checked above.
        unsafe { *out_written = 0 };
        if count < 0 {
            return illegal("negative address map row count");
        }
        if count > MAX_ENTRIES {
            return illegal("too many address map rows");
        }
        if count > 0 && rows.is_null() {
            return illegal("null address map row array");
        }
        let mut inputs = Vec::with_capacity(count as usize);
        for index in 0..count as usize {
            // Safety: checked non-null above; the caller passes `count` rows.
            let row = unsafe { &*rows.add(index) };
            match read_row(row) {
                Ok(input) => inputs.push(input),
                Err(code) => return code,
            }
        }
        match put_entries_with(&HandleTable(table), &inputs) {
            Ok(written) => {
                // Safety: checked above.
                unsafe { *out_written = written };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// `gn_addr_map_append_entry`: append one row under the caller's key.
/// `*out_inserted` is 1 on success; an existing key is `GN_E_ILLEGAL_STATE`.
#[no_mangle]
pub extern "C" fn gn_addr_map_append_entry(
    table: u64,
    row: *const GnAddrMapRowV1,
    key: i64,
    out_key: *mut i64,
    out_inserted: *mut u8,
) -> i32 {
    ffi_body!({
        if let Err(code) = require_out(out_key, "null out_key pointer") {
            return code;
        }
        if let Err(code) = require_out(out_inserted, "null out_inserted pointer") {
            return code;
        }
        // Safety: checked above.
        unsafe {
            *out_key = 0;
            *out_inserted = 0;
        }
        if key < 0 {
            return illegal("negative Address Map key");
        }
        if row.is_null() {
            return illegal("null address map row");
        }
        // Safety: checked non-null above.
        let row = unsafe { &*row };
        let input = match read_row(row) {
            Ok(input) => input,
            Err(code) => return code,
        };
        match append_with(&HandleTable(table), key, &input) {
            Ok(()) => {
                // Safety: checked above.
                unsafe {
                    *out_key = key;
                    *out_inserted = 1;
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use super::*;

    /// Process-local [`RowTable`] with an injectable write failure.
    struct MockTable {
        rows: Mutex<BTreeMap<i64, Vec<u8>>>,
        reported_count: Option<i64>,
        fail_put_at: Option<i64>,
        fail_put_code: i32,
        fail_delete_at: Option<i64>,
        deletes: Mutex<Vec<i64>>,
    }

    impl MockTable {
        fn new() -> Self {
            MockTable {
                rows: Mutex::new(BTreeMap::new()),
                reported_count: None,
                fail_put_at: None,
                fail_put_code: -1,
                fail_delete_at: None,
                deletes: Mutex::new(Vec::new()),
            }
        }

        fn with_keys(keys: &[i64]) -> Self {
            let table = MockTable::new();
            for key in keys {
                table.rows.lock().unwrap().insert(*key, b"seed".to_vec());
            }
            table
        }

        fn keys(&self) -> Vec<i64> {
            self.rows.lock().unwrap().keys().copied().collect()
        }

        fn delete_order(&self) -> Vec<i64> {
            self.deletes.lock().unwrap().clone()
        }
    }

    impl RowTable for MockTable {
        fn record_count(&self) -> Result<i64, i32> {
            Ok(self
                .reported_count
                .unwrap_or_else(|| self.rows.lock().unwrap().len() as i64))
        }

        fn has(&self, key: i64) -> Result<bool, i32> {
            Ok(self.rows.lock().unwrap().contains_key(&key))
        }

        fn put(&self, key: i64, body: &[u8]) -> Result<bool, i32> {
            if self.fail_put_at == Some(key) {
                return Err(self.fail_put_code);
            }
            let previous = self.rows.lock().unwrap().insert(key, body.to_vec());
            Ok(previous.is_none())
        }

        fn delete(&self, key: i64) -> Result<(), i32> {
            self.deletes.lock().unwrap().push(key);
            if self.fail_delete_at == Some(key) {
                return Err(GN_E_INTERNAL);
            }
            self.rows.lock().unwrap().remove(&key);
            Ok(())
        }
    }

    fn row<'a>(name: &'a [u8], segment: i32, deleted: bool) -> RowInput<'a> {
        RowInput {
            space_name: name,
            segment,
            deleted,
        }
    }

    #[test]
    fn ls4_a13_addr_row_encoding_matches_java_fields() {
        let body = encode_row(&row(b"ram", 1, true));
        assert_eq!(body, vec![0, 0, 0, 3, b'r', b'a', b'm', 0, 0, 0, 1, 1]);
        let body = encode_row(&row(b"Deleted_ov_2", 0, false));
        assert_eq!(&body[..4], &[0, 0, 0, 12]);
        assert_eq!(&body[4..16], b"Deleted_ov_2");
        assert_eq!(&body[16..], &[0, 0, 0, 0, 0]);
    }

    #[test]
    fn ls4_a13_addr_put_entries_writes_a_dense_batch() {
        let table = MockTable::new();
        let rows = [
            row(b"ram", 0, false),
            row(b"ov", 2, false),
            row(b"gone", 0, true),
        ];
        assert_eq!(put_entries_with(&table, &rows), Ok(3));
        assert_eq!(table.keys(), vec![0, 1, 2]);
        assert_eq!(
            table.rows.lock().unwrap().get(&1).unwrap(),
            &encode_row(&row(b"ov", 2, false))
        );
    }

    #[test]
    fn ls4_a13_addr_put_entries_accepts_an_empty_batch() {
        let table = MockTable::new();
        assert_eq!(put_entries_with(&table, &[]), Ok(0));
        assert!(table.keys().is_empty());
    }

    #[test]
    fn ls4_a13_addr_put_entries_rejects_a_non_empty_table() {
        let table = MockTable::with_keys(&[0]);
        let rows = [row(b"ram", 0, false)];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_ILLEGAL_STATE));
        assert_eq!(table.keys(), vec![0], "nothing is written or deleted");
        assert!(table.delete_order().is_empty());
    }

    #[test]
    fn ls4_a13_addr_put_entries_rejects_an_existing_key_before_writing() {
        // The committed record count still says empty (it lags inside a
        // transaction) while key 1 is already present: the per-key presence
        // check refuses the batch before the first write.
        let mut table = MockTable::new();
        table.rows.lock().unwrap().insert(1, b"seed".to_vec());
        table.reported_count = Some(0);
        let rows = [row(b"ram", 0, false), row(b"ov", 0, false)];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_ILLEGAL_STATE));
        assert_eq!(table.keys(), vec![1], "no row of this call was written");
        assert!(table.delete_order().is_empty());
    }

    #[test]
    fn ls4_a13_addr_put_entries_rejects_a_put_collision_and_rolls_back() {
        // The presence probe sees no row, but the key appears before the put.
        // The replaced row is not this call's, so only earlier rows are undone.
        let mut table = MockTable::new();
        table.fail_put_at = Some(1);
        table.fail_put_code = GN_E_ILLEGAL_STATE;
        let rows = [
            row(b"ram", 0, false),
            row(b"ov", 0, false),
            row(b"x", 0, false),
        ];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_ILLEGAL_STATE));
        assert_eq!(table.keys(), Vec::<i64>::new());
        assert_eq!(table.delete_order(), vec![0]);
    }

    #[test]
    fn ls4_a13_addr_put_entries_rolls_back_in_reverse_and_leaves_no_half_table() {
        let mut table = MockTable::new();
        table.fail_put_at = Some(2);
        table.fail_put_code = -1;
        let rows = [
            row(b"ram", 0, false),
            row(b"ov", 0, false),
            row(b"gone", 0, true),
            row(b"late", 0, false),
        ];
        assert_eq!(put_entries_with(&table, &rows), Err(-1));
        assert_eq!(table.keys(), Vec::<i64>::new(), "no half table remains");
        assert_eq!(table.delete_order(), vec![1, 0], "rolled back newest first");
    }

    #[test]
    fn ls4_a13_addr_put_entries_rejects_a_bad_row_before_writing() {
        let table = MockTable::new();
        let rows = [row(b"ram", 0, false), row(b"", 0, false)];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_ILLEGAL_ARG));
        assert!(table.keys().is_empty());
        assert!(table.delete_order().is_empty());

        let table = MockTable::new();
        let long = vec![b'a'; MAX_SPACE_NAME_LEN as usize + 1];
        let rows = [row(&long, 0, false)];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_ILLEGAL_ARG));
        assert!(table.keys().is_empty());
    }

    #[test]
    fn ls4_a13_addr_put_entries_reports_a_failed_rollback() {
        let mut table = MockTable::new();
        table.fail_put_at = Some(2);
        table.fail_delete_at = Some(0);
        let rows = [
            row(b"ram", 0, false),
            row(b"ov", 0, false),
            row(b"gone", 0, true),
        ];
        assert_eq!(put_entries_with(&table, &rows), Err(GN_E_INTERNAL));
        assert_eq!(table.delete_order(), vec![1, 0]);
    }

    #[test]
    fn ls4_a13_addr_append_accepts_a_new_explicit_key() {
        let table = MockTable::new();
        assert_eq!(append_with(&table, 7, &row(b"ram", 3, false)), Ok(()));
        assert_eq!(table.keys(), vec![7]);
        assert_eq!(
            table.rows.lock().unwrap().get(&7).unwrap(),
            &encode_row(&row(b"ram", 3, false))
        );
    }

    #[test]
    fn ls4_a13_addr_append_rejects_negative_and_existing_keys() {
        let table = MockTable::with_keys(&[0, 1]);
        assert_eq!(
            append_with(&table, -1, &row(b"ram", 0, false)),
            Err(GN_E_ILLEGAL_ARG)
        );
        assert_eq!(
            append_with(&table, 1, &row(b"ram", 0, false)),
            Err(GN_E_ILLEGAL_STATE)
        );
        assert_eq!(table.keys(), vec![0, 1], "nothing is written");
    }

    #[test]
    fn ls4_a13_addr_deleted_accepts_only_zero_and_one() {
        assert_eq!(parse_deleted(0), Ok(false));
        assert_eq!(parse_deleted(1), Ok(true));
        assert_eq!(parse_deleted(2), Err(GN_E_ILLEGAL_ARG));
        assert_eq!(parse_deleted(255), Err(GN_E_ILLEGAL_ARG));
    }

    #[test]
    fn ls4_a13_addr_ffi_rejects_bad_arguments() {
        let row = GnAddrMapRowV1 {
            space_name_utf8: b"ram".as_ptr(),
            space_name_len: 3,
            segment: 0,
            deleted: 0,
        };
        let mut written = -1i32;
        assert_eq!(
            gn_addr_map_put_entries(0, std::ptr::null(), -1, &mut written),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(written, 0);
        assert_eq!(
            gn_addr_map_put_entries(0, std::ptr::null(), 1, &mut written),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(
            gn_addr_map_put_entries(0, &row, 1, std::ptr::null_mut()),
            GN_E_ILLEGAL_ARG
        );
        let bad = GnAddrMapRowV1 { deleted: 2, ..row };
        assert_eq!(
            gn_addr_map_put_entries(0, &bad, 1, &mut written),
            GN_E_ILLEGAL_ARG,
            "deleted=2 is refused before the table is touched"
        );
        let empty = GnAddrMapRowV1 {
            space_name_len: 0,
            ..row
        };
        assert_eq!(
            gn_addr_map_put_entries(0, &empty, 1, &mut written),
            GN_E_ILLEGAL_ARG
        );

        let mut key = 0i64;
        let mut inserted = 1u8;
        assert_eq!(
            gn_addr_map_append_entry(0, std::ptr::null(), 0, &mut key, &mut inserted),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!((key, inserted), (0, 0));
        assert_eq!(
            gn_addr_map_append_entry(0, &row, -1, &mut key, &mut inserted),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(
            gn_addr_map_append_entry(0, &row, 0, std::ptr::null_mut(), &mut inserted),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(
            gn_addr_map_append_entry(0, &row, 0, &mut key, std::ptr::null_mut()),
            GN_E_ILLEGAL_ARG
        );
    }

    #[test]
    fn ls4_a13_addr_ffi_reports_a_bad_table_handle() {
        let row = GnAddrMapRowV1 {
            space_name_utf8: b"ram".as_ptr(),
            space_name_len: 3,
            segment: 0,
            deleted: 0,
        };
        let mut written = -1i32;
        assert_eq!(
            gn_addr_map_put_entries(u64::MAX, &row, 1, &mut written),
            -100
        );
        assert_eq!(written, 0);
        let mut key = 0i64;
        let mut inserted = 0u8;
        assert_eq!(
            gn_addr_map_append_entry(u64::MAX, &row, 4, &mut key, &mut inserted),
            -100
        );
    }
}
