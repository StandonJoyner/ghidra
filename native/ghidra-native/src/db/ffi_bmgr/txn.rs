use super::*;

/* ------------------------------------------------------------------ *
 * G2 (A04): engine-owned transaction boundary
 * ------------------------------------------------------------------ */

/// Begin (or re-enter) a transaction; `*out_depth` is the depth after the call.
///
/// The nesting count is the engine's own (`Bm::txn_begin`), sunk from the
/// caller-level count A04 asks for; Java `DBHandle.startTransaction`
/// (`DBHandle.java:480-494`) itself is single-level.
#[no_mangle]
pub extern "C" fn gn_txn_begin(bm: u64, out_depth: *mut i64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_depth) {
            return c;
        }
        match with_bm(bm, |m| {
            let depth = m.txn_begin();
            // G6 (A13): only the outermost begin opens a transaction number and
            // records the boundary, like `TraceSink.txnBegin`
            // (`TraceSink.java:121-124`). A nested begin is not a boundary.
            if depth == 1 {
                m.record_txn_boundary(crate::db::events::GN_EV_TXN_BEGIN);
            }
            Ok(depth)
        }) {
            Ok(v) => {
                unsafe { *out_depth = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Close one transaction level; `*out_committed` is 1 only when the outermost
/// level committed a checkpoint. No open transaction is `GN_E_ILLEGAL_STATE`
/// (`DBHandle.java:417-424`).
#[no_mangle]
pub extern "C" fn gn_txn_commit(bm: u64, out_committed: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_committed) {
            return c;
        }
        match with_bm(bm, |m| {
            let committed = m.txn_commit().map_err(map_bm)?;
            // G6 (A13): the end is recorded when the outermost level really
            // committed a checkpoint, after the call that moved the pages
            // (`TraceSink.java:130-131`). An inner level, or an outermost level
            // with nothing pending, closes no boundary.
            if committed && m.txn_depth() == 0 {
                m.record_txn_boundary(crate::db::events::GN_EV_TXN_END);
            }
            Ok(committed)
        }) {
            Ok(v) => {
                unsafe { *out_committed = v as u8 };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Close one transaction level; the outermost level undoes the pages it wrote.
#[no_mangle]
pub extern "C" fn gn_txn_abort(bm: u64, out_undone: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_undone) {
            return c;
        }
        match with_bm(bm, |m| {
            let undone = m.txn_abort().map_err(map_bm)?;
            // G6 (A13): the rollback is recorded whenever the outermost level
            // closed, whether or not there was anything to undo — Java's
            // `endTransaction` traces on the rollback path too
            // (`DBHandle.java:507-519`). The events the aborted writes already
            // produced are not retracted (design §2.3).
            if m.txn_depth() == 0 {
                m.record_txn_boundary(crate::db::events::GN_EV_ROLLBACK);
            }
            Ok(undone)
        }) {
            Ok(v) => {
                if v {
                    // The outermost abort undid the pages: same root re-check
                    // as a direct `gn_bmgr_undo`.
                    crate::db::table::reset_tables_on_bmgr(bm);
                }
                unsafe { *out_undone = v as u8 };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_txn_depth(bm: u64, out: *mut i64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.txn_depth())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_txn_is_active(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.txn_is_active() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Java `DBHandle.isChanged` (`DBHandle.java:790-795`).
#[no_mangle]
pub extern "C" fn gn_txn_is_changed(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.txn_is_changed() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Java `DBHandle.canUndo` (`DBHandle.java:653-655`).
#[no_mangle]
pub extern "C" fn gn_txn_can_undo(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.txn_can_undo() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_modified_since_snapshot(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.modified_since_snapshot() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_reset_modified_since_snapshot(bm: u64) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| m.reset_modified_since_snapshot().map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}
