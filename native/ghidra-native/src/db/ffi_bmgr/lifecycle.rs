use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 lifecycle
 * ------------------------------------------------------------------ */

/// Open a buffer manager.  `source_path_utf8 == NULL` creates an empty manager
/// with `requested_buffer_size` (BufferMgr.java:213-217); otherwise the source
/// file's own buffer size wins (BufferMgr.java:211) and
/// `requested_buffer_size` is ignored.
#[no_mangle]
pub extern "C" fn gn_bmgr_open(
    source_path_utf8: *const c_char,
    requested_buffer_size: i32,
    approx_cache_size: i64,
    max_undos: i32,
    out: *mut u64,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        let path = match cpath_opt(source_path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        let path_ref = path.as_deref().map(Path::new);
        match Bm::open(
            path_ref,
            requested_buffer_size,
            approx_cache_size,
            max_undos,
        ) {
            Ok(bm) => {
                unsafe { *out = insert_bm(bm) };
                GN_OK
            }
            Err(e) => map_bm(e),
        }
    })
}

/// Close the manager (`BufferMgr.dispose()` — the cache file is deleted).
/// The handle stays valid and reports `GN_E_CLOSED`, like `gn_bfile_close`.
#[no_mangle]
pub extern "C" fn gn_bmgr_close(bm: u64) -> i32 {
    ffi_body!({
        // Mark the slot closed under the table lock, then dispose under the
        // per-handle lock: an in-flight call finishes first, and every later
        // call sees GN_E_CLOSED without ever touching the disposed manager.
        let cell = {
            let mut table = write_handles();
            match table.slots.get_mut(slot_index(bm) as usize) {
                Some(slot) if slot.gen == handle_gen(bm) => {
                    if slot.closed {
                        // Already closed: report GN_E_CLOSED below.
                        None
                    } else if slot.bm.is_some() {
                        slot.closed = true;
                        slot.bm.clone()
                    } else {
                        // Disposed tombstone.
                        return bad_handle();
                    }
                }
                _ => return bad_handle(),
            }
        };
        match cell {
            Some(cell) => {
                // The teardown always completes; a page the caller still holds
                // as a zero-copy view is reported as GN_E_ILLEGAL_STATE instead
                // of leaving a dangling `MemorySegment` behind.
                match lock_bm(&cell).try_dispose() {
                    Ok(()) => GN_OK,
                    Err(e) => map_bm(e),
                }
            }
            None => closed(),
        }
    })
}

/// Dispose the manager and release the handle.  Idempotent (unknown handles are
/// already gone), like `gn_bfile_dispose`.
#[no_mangle]
pub extern "C" fn gn_bmgr_dispose(bm: u64) -> i32 {
    ffi_body!({
        // Take the slot out of the table first: later calls with this handle see
        // GN_E_BAD_HANDLE, while an in-flight call keeps its cloned `Arc` — and
        // therefore the `Bm` — alive until it returns.  The (now empty) slot
        // stays as a tombstone so the index is never reused.
        let cell = {
            let mut table = write_handles();
            match table.slots.get_mut(slot_index(bm) as usize) {
                Some(slot) if slot.gen == handle_gen(bm) => slot.bm.take(),
                _ => None,
            }
        };
        if let Some(cell) = cell {
            // Wait for the last in-flight call, dispose, then drop the manager
            // exactly once when this `Arc` (the slot's last reference) goes away.
            // A view the caller never returned is reported like in
            // `gn_bmgr_close`: the slot is already gone, so the handle cannot be
            // reused, and the code tells the caller its `MemorySegment` died.
            match lock_bm(&cell).try_dispose() {
                Ok(()) => GN_OK,
                Err(e) => map_bm(e),
            }
        } else {
            GN_OK
        }
    })
}
