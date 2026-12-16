use super::*;

/* ==================== G1: record-key allocator ==================== */
// Java keeps one high-water mark per table - "the max key ever used", held in
// `Table.maximumKey` (`db/Table.java:46`) and persisted as master-table column 7
// (`db/TableRecord.java:35,47,77,236-246`). Three rules define it:
//
//  * `getKey()` is a pure read: `maximum == Long.MIN_VALUE ? 0 : maximum + 1`
//    (`db/Table.java:862-869`). It reserves nothing, so two calls return the same
//    key and an insert that never reaches the tree leaves the mark alone.
//  * A successful put raises it when the stored key is greater (`db/Table.java`
//    `:1372-1375`, `:1415-1417`), whether it inserted or replaced; nothing ever
//    lowers it. Field-key tables have no numeric mark at all - `putFieldKeyRecord`
//    (`:1330`) does not touch one, the shell composes those keys from column
//    values - so `key_state`/`alloc_key` refuse them instead of inventing a
//    second allocator.
//  * A delete never lowers it (`db/Table.java:1484-1531`, `:1545-1566`); only
//    `deleteAll` resets it to `Long.MIN_VALUE` (`:778`, `:1588`) - `clear_keys`
//    below is that reset: it rewrites a bound table's column 7 to `i64::MIN`
//    through the same journaled `persist_max_key` path a put uses, while
//    `delete_key` deliberately leaves the counter alone.
//
// The counter lives in the engine because it *is* persisted state: Java reloads
// it from the master record whenever that record changes
// (`db/TableRecord.setRecord:118-124` -> `Table.tableRecordChanged:292-308`).
//
// The flat engine shadows `db::table` when the crate is built for its own unit
// tests (`cfg(test)` / `test-table-engine`), so the persistent copies below are
// unreachable in that build only - like the `session_*` writers beside them, they
// are marked for that one build instead of silenced everywhere.

/// The key Java's `getKey()` returns for this mark (`db/Table.java:864`): 0 when
/// no key was ever used, else one past the mark. Java's `+ 1` wraps at
/// `Long.MAX_VALUE`, and so does this.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn next_key_after(max_key: i64) -> i64 {
    if max_key == i64::MIN {
        0
    } else {
        max_key.wrapping_add(1)
    }
}

/// Current high-water mark and the key `getKey()` would hand out.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn key_state(table: u64) -> Result<(i64, i64), i32> {
    with_engine_mut(table, |engine| {
        refresh_max_key(engine)?;
        Ok((engine.max_key, next_key_after(engine.max_key)))
    })
}

/// G5 (A09, DA175): the schema version stored in the bound master record's
/// column 1 (`db/TableRecord.java:29`). Only this stored value is reported; the
/// engine never compares it with the version passed to open and never rewrites
/// the record. A table that has not been bound to a master record has no stored
/// version to report: `GN_E_ILLEGAL_STATE`.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn schema_version(table: u64) -> Result<i32, i32> {
    with_engine_mut(table, |engine| {
        engine.stored_schema_version.ok_or_else(|| {
            set_err("table has no bound master record", GN_E_ILLEGAL_STATE);
            GN_E_ILLEGAL_STATE
        })
    })
}

/// `Table.getKey()` (`db/Table.java:862-869`): the next key, without changing any
/// state. Reserving is the caller's job - a Java `DBRecord` insert raises the
/// mark only once the record actually reaches the tree.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn alloc_key(table: u64) -> Result<i64, i32> {
    with_engine_mut(table, |engine| {
        refresh_max_key(engine)?;
        let key = next_key_after(engine.max_key);
        // G6 (A13): `Table.getKey` traces the key it is about to return
        // (`db/Table.java:862-868`), so every successful call — a peek, even a
        // repeated one — records its own event.
        let table_num = table_number(engine);
        let bm = Arc::clone(&engine.bm);
        crate::db::events::emit(&bm, crate::db::events::GN_EV_GET_KEY, table_num, key, 0);
        Ok(key)
    })
}

/// G6 (A13): the table a record event is attributed to — the key of the master
/// record this handle is bound to. An unbound table has no master record, so
/// its events carry `0`, the value manager-level events use.
pub(crate) fn table_number(engine: &Engine) -> i64 {
    engine.master.map(|(_, table_num)| table_num).unwrap_or(0)
}

/// Reset this table's high-water mark to `i64::MIN` (LS-2 #10, DA181): the
/// kernel half of Java's `Table.deleteAll`, which resets `maximumKey` to
/// `Long.MIN_VALUE` so the next `getKey()` is 0 (`db/Table.java:782-808`).
///
/// A bound table rewrites master column 7 to `i64::MIN` through
/// `persist_max_key` - the same single write point (and the same Bmgr
/// transaction/journal) a raising put uses - so the reset is persisted state
/// an abort rolls back and a rebind reloads. An unbound table clears only
/// the engine cache. No event is emitted: `deleteAll` does not trace a key.
/// The mark is lowered only after the persist succeeds (or there is nothing
/// to persist), so a failed clear leaves the counter answering `getKey()`
/// exactly as before. Callers clear only after the rows are gone: the engine
/// does not verify the table is empty - that order is the shell's, mirroring
/// Java where the reset follows the row deletions.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn clear_keys(table: u64) -> Result<(), i32> {
    with_engine_mut(table, |engine| {
        if let Some((master_root, table_num)) = engine.master {
            persist_max_key(engine, master_root, table_num, i64::MIN)?;
        }
        engine.max_key = i64::MIN;
        engine.max_key_dirty = false;
        Ok(())
    })
}

/// Bind this table to its master-table record (`db/TableRecord.java:28-49`) and
/// load column 7. `table_num` is that record's key and `master_root` the master
/// table's root buffer id - both facts the shell already holds.
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn bind_master(table: u64, master_root: i32, table_num: i64) -> Result<(), i32> {
    with_engine_mut(table, |engine| {
        if master_root < 0 {
            return Err(illegal("master root buffer id must not be negative"));
        }
        let body = read_master_body(engine, master_root, table_num)?;
        // G5 (A09, DA175): column 1 is the schema version the rows were written
        // under (`db/TableRecord.java:29`). The engine only records the stored
        // value and reports it through `schema_version`; comparing it with the
        // adapter's version and deciding about an upgrade (`data/
        // CompositeDBAdapterV1.java:58-68`, `OpenMode.UPGRADE`) stays with the
        // shell, so a bind never fails on a version difference.
        let stored = decode_schema_version(&body).ok_or_else(|| {
            illegal("master record body is not a v1 table record (no schema version column)")
        })?;
        engine.stored_schema_version = Some(stored);
        let max_key = decode_max_key(&body).ok_or_else(|| {
            illegal("master record body is not a v1 table record (no max key column)")
        })?;
        engine.max_key = max_key;
        engine.master = Some((master_root, table_num));
        Ok(())
    })
}

/// G3: re-read the persisted mark after the page plane moved (undo/redo).
/// Java reloads column 7 whenever the master record changes
/// (`Table.tableRecordChanged`, `db/Table.java:292-308`), so a key handed out
/// inside an aborted transaction becomes available again.
pub(crate) fn refresh_max_key(engine: &mut Engine) -> Result<(), i32> {
    if !engine.max_key_dirty {
        return Ok(());
    }
    let Some((master_root, table_num)) = engine.master else {
        engine.max_key_dirty = false;
        return Ok(());
    };
    let body = read_master_body(engine, master_root, table_num)?;
    // Same rule as `bind_master`: a master body that fails to decode must not
    // silently reset the mark to i64::MIN, which would hand out committed keys.
    let max_key = decode_max_key(&body).ok_or_else(|| {
        illegal("master record body is not a v1 table record (no max key column)")
    })?;
    engine.max_key = max_key;
    engine.max_key_dirty = false;
    Ok(())
}

/// Raise the mark after a successful put, persists it when the table is bound
/// (`db/Table.java:1372-1375`: `if (maximumKey < recKey) { maximumKey = recKey;
/// tableRecord.setMaxKey(maximumKey); }`).
///
/// A failed persist keeps the raised mark: handing the same key out twice would
/// break the invariant the mark exists for, so the error is reported without
/// rolling the counter back. Java does not face that case - its master-record
/// write is part of the same undo transaction as the put.
pub(crate) fn note_key_used(engine: &mut Engine, key: i64) -> Result<(), i32> {
    refresh_max_key(engine)?;
    if key <= engine.max_key {
        return Ok(());
    }
    engine.max_key = key;
    match engine.master {
        Some((master_root, table_num)) => persist_max_key(engine, master_root, table_num, key),
        None => Ok(()),
    }
}

/// A second engine view over the same manager, aimed at the master table: long
/// keys, the nine-column master schema, no fixed record length (two of its
/// columns are strings). The image store is shared with `engine` because both
/// views write through the same manager and validate every image before use.
pub(crate) fn master_engine(engine: &Engine, master_root: i32) -> Engine {
    Engine {
        bm: Arc::clone(&engine.bm),
        images: Arc::clone(&engine.images),
        scoped_cache: engine.scoped_cache,
        bmgr: engine.bmgr,
        root: master_root,
        commit_failed: false,
        key_type: LONG_KEY_TYPE,
        fixed_length: None,
        schema_version: 0,
        field_types: MASTER_FIELDS.to_vec(),
        view_epoch: 0,
        root_image: None,
        max_key: i64::MIN,
        master: None,
        max_key_dirty: false,
        stored_schema_version: None,
    }
}

#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn read_master_body(engine: &Engine, master_root: i32, table_num: i64) -> Result<Vec<u8>, i32> {
    let mut master = master_engine(engine, master_root);
    lookup_body(&mut master, table_num)
        .and_then(|body| body.ok_or_else(|| illegal("no master record for this table number")))
}

/// Rewrite the master record's max-key column in place: same key, same length,
/// through the ordinary long-key write path, so the journal, image store and root
/// bookkeeping are the ones every other write uses.
pub(crate) fn persist_max_key(
    engine: &Engine,
    master_root: i32,
    table_num: i64,
    max_key: i64,
) -> Result<(), i32> {
    let mut master = master_engine(engine, master_root);
    let mut body = lookup_body(&mut master, table_num)?
        .ok_or_else(|| illegal("no master record for this table number"))?;
    if !patch_max_key(&mut body, max_key) {
        return Err(illegal(
            "master record body is not a v1 table record (no max key column)",
        ));
    }
    let (root, _inserted) = put_body_observed_in(&mut master, table_num, &body, &mut |_| Ok(()))?;
    if root != master_root {
        // Replacing an existing key never moves a tree's root; if this one did,
        // the binding would point at a stale master root.
        return Err(internal("master record rewrite moved the master root"));
    }
    Ok(())
}

/// Offset of the `MaxKey` column inside an encoded master-record body, or `None`
/// when the body does not carry the nine columns this engine knows.
///
/// The storage order is the master schema's, all big-endian:
/// `name (be32 length + bytes)`, `version:be32`, `root:be32`, `keyType:u8`,
/// `fieldTypes (be32 length + bytes)`, `fieldNames (be32 length + bytes)`,
/// `indexed:be32`, `maxKey:be64`, `recordCount:be32` - the same order
/// `db/native_reader.rs::Database::master` decodes for columns 0-6
/// (`db/TableRecord.java:39-49`).
pub(crate) fn max_key_offset(body: &[u8]) -> Option<usize> {
    let at = sized_end(body, 0)?; // name
    let at = sized_end(body, at + 4 + 4 + 1)?; // version, root, key type; then field types
    let at = sized_end(body, at)?; // field names
    let at = at + 4; // indexed column
    let end = at.checked_add(8 + 4)?; // max key, then record count
    (end <= body.len()).then_some(at)
}

/// End offset of a sized column (4-byte big-endian length + that many bytes;
/// `StringField`/`BinaryField`, `db/TableRecord.java:39-49`) starting at `at`.
pub(crate) fn sized_end(body: &[u8], at: usize) -> Option<usize> {
    let len_bytes: [u8; 4] = body.get(at..at + 4)?.try_into().ok()?;
    let len = i32::from_be_bytes(len_bytes);
    if len < 0 || (len as usize) > body.len() {
        return None;
    }
    Some(at + 4 + len as usize)
}

/// Column 1: the schema version the rows were written under
/// (`db/TableRecord.java:29`, `VERSION_COLUMN=1`; read back by `parseSchema`,
/// `:172-178`).
#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn decode_schema_version(body: &[u8]) -> Option<i32> {
    let at = sized_end(body, 0)?; // after the name column
    Some(i32::from_be_bytes(body.get(at..at + 4)?.try_into().ok()?))
}

#[cfg_attr(any(test, feature = "test-table-engine"), allow(dead_code))]
pub(crate) fn decode_max_key(body: &[u8]) -> Option<i64> {
    let at = max_key_offset(body)?;
    Some(i64::from_be_bytes(body[at..at + 8].try_into().ok()?))
}

/// Write `max_key` into column 7; the body length is unchanged.
pub(crate) fn patch_max_key(body: &mut [u8], max_key: i64) -> bool {
    match max_key_offset(body) {
        Some(at) => {
            body[at..at + 8].copy_from_slice(&max_key.to_be_bytes());
            true
        }
        None => false,
    }
}
