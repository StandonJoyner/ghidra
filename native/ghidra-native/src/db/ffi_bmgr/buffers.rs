use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 buffer plane (two-phase, fixed buffer size)
 * ------------------------------------------------------------------ */

/// Read buffer `id` into the caller's `inout.data` plane.
///
/// `inout` is in/out: `data`/`data_len` address the caller-owned plane and must
/// be `gn_bmgr_get_buffer_size()` bytes; on success `id`, `empty` and `dirty`
/// describe the buffer.  The buffer stays locked until
/// `gn_bmgr_release_buffer`.
#[no_mangle]
pub extern "C" fn gn_bmgr_get_buffer(
    bm: u64,
    id: i32,
    inout: *mut GnBuf,
    out_id: *mut i32,
    out_empty: *mut u8,
    out_dirty: *mut u8,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_id) {
            return c;
        }
        if let Err(c) = require_out(out_empty) {
            return c;
        }
        if let Err(c) = require_out(out_dirty) {
            return c;
        }
        if inout.is_null() {
            return illegal("null out pointer");
        }
        let b = unsafe { &mut *inout };
        match with_bm(bm, |m| {
            let bs = m.buffer_size().max(0) as usize;
            if b.data.is_null() {
                return Err(illegal("null out pointer"));
            }
            if b.data_len as usize != bs {
                return Err(illegal("Bad buffer size"));
            }
            // One copy, straight from the cache plane into the caller's plane:
            // the manager keeps the cache plane for reuse, so no intermediate
            // `Vec` is built here.
            let dst = unsafe { std::slice::from_raw_parts_mut(b.data, bs) };
            m.copy_buffer_into(id, dst).map_err(map_bm)?;
            b.id = id;
            b.empty = 0;
            b.dirty = 0;
            unsafe {
                *out_id = id;
                *out_empty = 0;
                *out_dirty = 0;
            }
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Allocate a new (or recycled) buffer.  `inout.data` receives the current
/// bytes; the buffer is dirty until released (BufferMgr.java:1013-1016).
#[no_mangle]
pub extern "C" fn gn_bmgr_create_buffer(bm: u64, inout: *mut GnBuf, out_id: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_id) {
            return c;
        }
        if inout.is_null() {
            return illegal("null out pointer");
        }
        let b = unsafe { &mut *inout };
        match with_bm(bm, |m| {
            let bs = m.buffer_size().max(0) as usize;
            if b.data.is_null() {
                return Err(illegal("null out pointer"));
            }
            if b.data_len as usize != bs {
                return Err(illegal("Bad buffer size"));
            }
            let dst = unsafe { std::slice::from_raw_parts_mut(b.data, bs) };
            let id = m.create_buffer_into(dst).map_err(map_bm)?;
            b.id = id;
            b.empty = 0;
            b.dirty = 1;
            unsafe { *out_id = id };
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Give a locked buffer back.  `dirty` / `empty` come from the Java
/// `DataBuffer` (recon R2); the native side must not re-derive them.
#[no_mangle]
pub extern "C" fn gn_bmgr_release_buffer(
    bm: u64,
    id: i32,
    input: *const GnBuf,
    dirty: u8,
    empty: u8,
) -> i32 {
    ffi_body!({
        // `input` is a caller-owned *input* buffer, not an out parameter, so the
        // rejection names it as such instead of reusing the out-parameter text.
        if input.is_null() {
            return illegal("null input buffer");
        }
        let b = unsafe { &*input };
        match with_bm(bm, |m| {
            let bs = m.buffer_size().max(0) as usize;
            if b.data.is_null() {
                return Err(illegal("null input data"));
            }
            if b.data_len as usize != bs {
                return Err(illegal("Bad buffer size"));
            }
            // Hand the caller's plane over as a borrow: `Bm` copies it once into
            // the buffer manager's own plane (no intermediate `to_vec()` here).
            let data = unsafe { std::slice::from_raw_parts(b.data, bs) };
            m.release_buffer(id, data, dirty != 0, empty != 0)
                .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Pin buffer `id` as a zero-copy view.  On success `out_ptr` / `out_len`
/// describe the page bytes in the manager's own cache memory and `out_empty` the
/// page's empty flag.  The page stays locked — and out of the eviction scan —
/// until `gn_bmgr_unpin_buffer`.
#[no_mangle]
pub extern "C" fn gn_bmgr_pin_buffer(
    bm: u64,
    id: i32,
    out_ptr: *mut *mut u8,
    out_len: *mut i32,
    out_empty: *mut u8,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_ptr) {
            return c;
        }
        if let Err(c) = require_out(out_len) {
            return c;
        }
        if let Err(c) = require_out(out_empty) {
            return c;
        }
        match with_bm(bm, |m| m.pin_buffer_view(id).map_err(map_bm)) {
            Ok((ptr, len, empty)) => {
                unsafe {
                    *out_ptr = ptr;
                    *out_len = len as i32;
                    *out_empty = empty as u8;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Release a page pinned by `gn_bmgr_pin_buffer` / `gn_bmgr_create_buffer_view`.
/// `copied != 0` copies `input`'s bytes back into the page first (the caller had
/// to materialise the page as a Java array); `copied == 0` means the caller wrote
/// the page in place, so nothing is copied.
#[no_mangle]
pub extern "C" fn gn_bmgr_unpin_buffer(
    bm: u64,
    id: i32,
    copied: u8,
    input: *const GnBuf,
    dirty: u8,
    empty: u8,
) -> i32 {
    ffi_body!({
        // Same top-level witness check as `gn_bmgr_release_buffer`: the input
        // buffer is only required when the caller materialised the page.
        // `input` is an *input* buffer here too: only the page bytes cross back,
        // so a null one is reported as a missing input, not as an out pointer.
        if copied != 0 && input.is_null() {
            return illegal("null input buffer");
        }
        match with_bm(bm, |m| {
            let bs = m.buffer_size().max(0) as usize;
            let data = if copied != 0 {
                let b = unsafe { &*input };
                if b.data.is_null() {
                    return Err(illegal("null input data"));
                }
                if b.data_len as usize != bs {
                    return Err(illegal("Bad buffer size"));
                }
                Some(unsafe { std::slice::from_raw_parts(b.data, bs) })
            } else {
                None
            };
            m.unpin_buffer_view(id, data, dirty != 0, empty != 0)
                .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Allocate a new (or recycled) buffer and pin it as a zero-copy view.  The
/// buffer is dirty until released (BufferMgr.java:1013-1016).
#[no_mangle]
pub extern "C" fn gn_bmgr_create_buffer_view(
    bm: u64,
    out_id: *mut i32,
    out_ptr: *mut *mut u8,
    out_len: *mut i32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_id) {
            return c;
        }
        if let Err(c) = require_out(out_ptr) {
            return c;
        }
        if let Err(c) = require_out(out_len) {
            return c;
        }
        match with_bm(bm, |m| m.create_buffer_view().map_err(map_bm)) {
            Ok((id, ptr, len)) => {
                unsafe {
                    *out_id = id;
                    *out_ptr = ptr;
                    *out_len = len as i32;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Delete buffer `id` (`BufferMgr.deleteBuffer`: empty + dirty release).
#[no_mangle]
pub extern "C" fn gn_bmgr_delete_buffer(bm: u64, id: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| m.delete_buffer(id).map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}
