use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 simple state
 * ------------------------------------------------------------------ */

#[no_mangle]
pub extern "C" fn gn_bmgr_get_buffer_size(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.buffer_size())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_lock_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.lock_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// L1′ step 3: enable transaction pinning with at most `limit` pages.
///
/// A pinned page stays locked in the cache and reports no page version, so an
/// already-imaged page is served without a version lookup. `limit == 0`
/// disables the mode and releases every pin. Pins are flushed automatically at
/// checkpoint/undo/redo/save boundaries, so `lock_count` returns to zero.
#[no_mangle]
pub extern "C" fn gn_bmgr_set_pin_limit(bm: u64, limit: i32) -> i32 {
    ffi_body!({
        let limit = usize::try_from(limit.max(0)).unwrap_or(0);
        match with_bm(bm, |m| m.set_pin_limit(limit).map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Release every transaction pin now (explicit DBHandle boundary hook).
#[no_mangle]
pub extern "C" fn gn_bmgr_unpin_all(bm: u64) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.unpin_all();
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Report the number of pinned pages and the pin-flush epoch.
#[no_mangle]
pub extern "C" fn gn_bmgr_get_pin_stats(bm: u64, out_pinned: *mut i32, out_epoch: *mut u64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_pinned) {
            return c;
        }
        if let Err(c) = require_out(out_epoch) {
            return c;
        }
        match with_bm(bm, |m| Ok((m.pinned_count(), m.pin_epoch()))) {
            Ok((pinned, epoch)) => {
                unsafe {
                    *out_pinned = pinned as i32;
                    *out_epoch = epoch;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_shared_handles(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.shared_handle_count() as i32)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_is_corrupted(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.is_corrupted() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_set_corrupted_state(bm: u64) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.set_corrupted_state();
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_index_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.index_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_allocated_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.allocated_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_get_free_count(bm: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.free_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}
