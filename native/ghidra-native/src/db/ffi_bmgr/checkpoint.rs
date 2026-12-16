use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 checkpoint plane
 * ------------------------------------------------------------------ */

#[no_mangle]
pub extern "C" fn gn_bmgr_at_checkpoint(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.at_checkpoint() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_checkpoint(bm: u64, out_ok: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_ok) {
            return c;
        }
        match with_bm(bm, |m| m.checkpoint().map_err(map_bm)) {
            Ok(v) => {
                unsafe { *out_ok = v as u8 };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_undo(bm: u64, redoable: u8, out_ok: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_ok) {
            return c;
        }
        match with_bm(bm, |m| {
            let undone = m.undo(redoable != 0).map_err(map_bm)?;
            // Java `DBHandle.undo` refreshes the cached change state after the
            // manager moved (`DBHandle.java:664-678`).
            m.txn_cache_changed();
            Ok(undone)
        }) {
            Ok(v) => {
                // The page plane moved: every table on this manager re-checks
                // its root (`Table.resetNativeStorage`, `Table.java:292-308`).
                if v {
                    crate::db::table::reset_tables_on_bmgr(bm);
                }
                unsafe { *out_ok = v as u8 };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_redo(bm: u64, out_ok: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_ok) {
            return c;
        }
        match with_bm(bm, |m| {
            let redone = m.redo().map_err(map_bm)?;
            // Java `DBHandle.redo` refreshes the cached change state
            // (`DBHandle.java:710-724`).
            m.txn_cache_changed();
            Ok(redone)
        }) {
            Ok(v) => {
                if v {
                    crate::db::table::reset_tables_on_bmgr(bm);
                }
                unsafe { *out_ok = v as u8 };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_clear_checkpoints(bm: u64) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| m.clear_checkpoints().map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_set_max_undos(bm: u64, max_undos: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| m.set_max_undos(max_undos).map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_max_undos(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.max_undos())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_has_undo(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.has_undo() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_has_redo(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.has_redo() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_undo_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.undo_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_redo_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.redo_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_mod_count(bm: u64, out: *mut i64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.mod_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_is_changed(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.is_changed() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}
