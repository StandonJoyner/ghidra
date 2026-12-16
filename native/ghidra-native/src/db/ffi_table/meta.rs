use super::*;

/// A10: the table's view generation (one number shared with
/// `gn_table_mod_count`). The shell compares it with the generation it cached
/// to decide whether a view must be rebuilt.
#[no_mangle]
pub extern "C" fn gn_table_generation(table: u64, out: *mut i64) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::table_generation(table) {
            Ok(value) => {
                unsafe { *out = value as i64 };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// A10: the generation this cursor (record or raw-key) anchored on.
#[no_mangle]
pub extern "C" fn gn_table_iter_generation(cursor: u64, out: *mut i64) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::cursor_generation(cursor) {
            Ok(value) => {
                unsafe { *out = value as i64 };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// A10: whether the table moved since this cursor opened. The answer is a
/// report, not a failure: a stale cursor still steps, and the caller re-anchors
/// it by its last key (Java `Table.java:2775-2824`).
#[no_mangle]
pub extern "C" fn gn_table_iter_is_stale(cursor: u64, out: *mut u8) -> i32 {
    ffi_body!({
        let out = match require_out(out) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::cursor_is_stale(cursor) {
            Ok(value) => {
                unsafe { *out = value as u8 };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Table node statistics (§7.2).
#[no_mangle]
pub extern "C" fn gn_table_get_statistics(table: u64, out_stats: *mut GnTableStatistics) -> i32 {
    ffi_body!({
        let out_stats = match require_out(out_stats) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_stats = GnTableStatistics::default() };
        match table::statistics(table) {
            Ok(Stats {
                buffer_count,
                size,
                interior_node_count,
                record_node_count,
                chained_buffer_count,
            }) => {
                unsafe {
                    *out_stats = GnTableStatistics {
                        buffer_count,
                        size,
                        interior_node_count,
                        record_node_count,
                        chained_buffer_count,
                    };
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Node statistics **plus the row count** (`LS-4` 缺口②, contract §10.1 item 4).
///
/// `gn_table_get_statistics` cannot serve as a cache-invalidation signal: its
/// `record_node_count` counts leaves, so adding or deleting a row inside one leaf
/// leaves every field unchanged. Java's `getBaseAddresses(forceRead = false)`
/// compares `Table.getRecordCount()`, which is rows, so that number needs its own
/// export. A new struct keeps the old one byte-identical (append-only ABI).
///
/// The answer is a full traversal of the leaves: the tree carries no row counter,
/// and a row inserted by any writer is visible to the next call because nothing
/// is cached between calls.
#[no_mangle]
pub extern "C" fn gn_table_get_shape(table: u64, out_shape: *mut GnTableShape) -> i32 {
    ffi_body!({
        let out_shape = match require_out(out_shape) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_shape = GnTableShape::default() };
        match table::shape(table) {
            Ok((
                Stats {
                    buffer_count,
                    size,
                    interior_node_count,
                    record_node_count,
                    chained_buffer_count,
                },
                record_count,
            )) => {
                unsafe {
                    *out_shape = GnTableShape {
                        buffer_count,
                        size,
                        interior_node_count,
                        record_node_count,
                        chained_buffer_count,
                        record_count,
                    };
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Record-key high-water mark of one table (`gn_table_key_state`).
///
/// `max_key` is Java's `Table.maximumKey` (`db/Table.java:46`), persisted as
/// master-record column 7: `INT64_MIN` means no key was ever used. `next_key` is
/// the key `Table.getKey()` (`db/Table.java:862-869`) would hand out now -
/// `max_key + 1`, or 0 when `max_key` is `INT64_MIN`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct GnKeyState {
    pub max_key: i64,
    pub next_key: i64,
}

/// Report a table's key high-water mark without reserving anything (G1).
///
/// Long-key tables only: a field-key table has no numeric key space to report
/// here (`GN_E_ILLEGAL_ARG`), because its keys are composed from column values by
/// the shell. An unbound table reports `(INT64_MIN, 0)`.
#[no_mangle]
pub extern "C" fn gn_table_key_state(table: u64, out_state: *mut GnKeyState) -> i32 {
    ffi_body!({
        let out_state = match require_out(out_state) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_state = GnKeyState::default() };
        match table::key_state(table) {
            Ok((max_key, next_key)) => {
                unsafe {
                    *out_state = GnKeyState { max_key, next_key };
                }
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Hand out the next record key, exactly like Java `Table.getKey()`: a pure read
/// that reserves nothing (G1).
///
/// Two calls in a row return the same key, and that is faithful: Java raises the
/// mark only when a record actually reaches the tree (`db/Table.java:1372-1375`),
/// so a caller that abandons the key leaves no gap behind. Long-key tables only;
/// a field-key table reports `GN_E_ILLEGAL_ARG`.
#[no_mangle]
pub extern "C" fn gn_table_alloc_key(table: u64, out_key: *mut i64) -> i32 {
    ffi_body!({
        let out_key = match require_out(out_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_key = 0 };
        match table::alloc_key(table) {
            Ok(key) => {
                unsafe { *out_key = key };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Reset a table's key high-water mark to `INT64_MIN` (LS-2 #10, DA181): the
/// kernel half of Java `Table.deleteAll` (`db/Table.java:782-808`), whose
/// reset leaves the next `getKey()` at 0.
///
/// The shell calls this after deleting the rows, never as part of a
/// single-row delete (which never lowers the mark). A bound table rewrites
/// master column 7 to `INT64_MIN` in the caller's current transaction -
/// the same single `persist_max_key` write point a raising put uses - so an
/// abort rolls the reset back and a rebind reloads it; an unbound table
/// clears only the engine cache. Long-key tables only: a field-key table
/// has no numeric key space and reports `GN_E_ILLEGAL_ARG`, like
/// `gn_table_key_state`/`gn_table_alloc_key`. No event is emitted.
#[no_mangle]
pub extern "C" fn gn_table_clear_keys(table: u64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::clear_keys(table) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Bind a table to its master-table record and load the persisted high-water mark
/// (G1).
///
/// `master_root` is the master table's root buffer id and `table_num` the key of
/// this table's record in it (Java `TableRecord`, `db/TableRecord.java:28-49`);
/// both are facts the shell already holds. The record body must carry column 7
/// (`maxKey`); a body that does not is `GN_E_ILLEGAL_ARG`. Once bound, every put
/// that raises the mark rewrites that column in place - same key, same record
/// length - through the ordinary long-key write path, so the journal, image store
/// and root bookkeeping are the ones any other write uses.
///
/// A missing master record, a non-negative-`master_root` violation or a
/// field-key table reports `GN_E_ILLEGAL_ARG`; rebinding is allowed and simply
/// reloads the column.
///
/// G5 (A09, DA175): the record's schema version (column 1) is loaded and kept as
/// the stored value, reported by `gn_table_schema_version`. Binding never
/// compares it with the `schema_version` passed to `gn_table_open` and never
/// rewrites the record; the comparison and any upgrade decision stay with the
/// adapter/shell (`data/CompositeDBAdapterV1.java:58-68`, `OpenMode.UPGRADE`).
#[no_mangle]
pub extern "C" fn gn_table_bind_master(table: u64, master_root: i32, table_num: i64) -> i32 {
    ffi_body!({
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        match table::bind_master(table, master_root, table_num) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Report the schema version stored in the bound master record's column 1 (G5,
/// A09, DA175).
///
/// This is a read-only value export: the kernel only reports what the record
/// holds. Comparing it with the adapter's version and deciding whether the data
/// is upgradable stays with the shell (`data/CompositeDBAdapterV1.java:58-68`),
/// so nothing here can fail a bind or rewrite the record. A table that has not
/// been bound to a master record reports `GN_E_ILLEGAL_STATE`, a NULL out
/// pointer is `GN_E_ILLEGAL_ARG`.
#[no_mangle]
pub extern "C" fn gn_table_schema_version(table: u64, out_version: *mut i32) -> i32 {
    ffi_body!({
        let out_version = match require_out(out_version) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        unsafe { *out_version = 0 };
        match table::schema_version(table) {
            Ok(version) => {
                unsafe { *out_version = version };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

/// Structural self-check (§7.3).
///
/// A cancelled monitor reports `GN_E_CANCELLED` and writes no verdict; a failed
/// check is `GN_OK` with `*out_consistent = 0`, matching Java `isConsistent`.
#[no_mangle]
pub extern "C" fn gn_table_is_consistent(
    table: u64,
    monitor: *const GnMonitor,
    out_consistent: *mut u8,
) -> i32 {
    ffi_body!({
        let out_consistent = match require_out(out_consistent) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let cancel = || unsafe { monitor_cancelled(monitor) };
        if cancel() {
            set_err("cancelled", GN_E_CANCELLED);
            return GN_E_CANCELLED;
        }
        #[cfg(any(test, feature = "test-table-engine"))]
        let result = table::is_consistent(table);
        #[cfg(not(any(test, feature = "test-table-engine")))]
        let result = crate::db::btree::engine::is_consistent_with_cancel(table, &cancel);
        match result {
            Ok(consistent) => {
                if cancel() {
                    set_err("cancelled", GN_E_CANCELLED);
                    return GN_E_CANCELLED;
                }
                unsafe { *out_consistent = u8::from(consistent) };
                GN_OK
            }
            Err(code) => code,
        }
    })
}
