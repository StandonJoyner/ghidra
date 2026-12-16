use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 diagnostics
 * ------------------------------------------------------------------ */

#[no_mangle]
pub extern "C" fn gn_bmgr_get_cache_stats(
    bm: u64,
    hits: *mut i64,
    misses: *mut i64,
    low_water: *mut i32,
    cache_size: *mut i32,
    buffers_on_hand: *mut i32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(hits) {
            return c;
        }
        if let Err(c) = require_out(misses) {
            return c;
        }
        if let Err(c) = require_out(low_water) {
            return c;
        }
        if let Err(c) = require_out(cache_size) {
            return c;
        }
        if let Err(c) = require_out(buffers_on_hand) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.cache_stats())) {
            Ok(s) => {
                unsafe {
                    *hits = s.hits;
                    *misses = s.misses;
                    *low_water = s.low_water;
                    *cache_size = s.cache_size;
                    *buffers_on_hand = s.buffers_on_hand;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// `getStatusInfo()` with the same two-phase string negotiation as
/// `gn_bfile_get_param_names`: `out_len` always receives the required byte count
/// (UTF-8 text plus the terminating NUL); a NULL `buf` or a `cap` that is too
/// small is the length-probe call and returns `GN_OK`.
#[no_mangle]
pub extern "C" fn gn_bmgr_get_status_info(
    bm: u64,
    buf: *mut c_char,
    cap: u32,
    out_len: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_len) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.status_info())) {
            Ok(text) => {
                let total = text.len() + 1;
                unsafe { *out_len = total as u32 };
                if buf.is_null() || (cap as usize) < total {
                    return GN_OK; // ask-for-the-length call
                }
                unsafe {
                    std::ptr::copy_nonoverlapping(text.as_ptr(), buf as *mut u8, text.len());
                    *buf.add(text.len()) = 0;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bmgr_reset_cache_stats(bm: u64) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.reset_cache_stats();
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// `BufferMgr.cleanupOldCacheFiles()`: delete stale `ghidra*.cache` files in the
/// temp directory.  No handle, no state.
#[no_mangle]
pub extern "C" fn gn_bmgr_cleanup_old_cache_files() -> i32 {
    ffi_body!({
        let _ = cleanup_old_cache_files();
        GN_OK
    })
}
