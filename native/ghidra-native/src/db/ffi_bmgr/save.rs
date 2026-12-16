use super::*;

/* ------------------------------------------------------------------ *
 * §6.1 save plane (stubbed for S1 — see the module docs)
 * ------------------------------------------------------------------ */

#[no_mangle]
pub extern "C" fn gn_bmgr_can_save(bm: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| Ok(m.can_save() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// `save(...)`: write the current generation into the target buffer file.
///
/// `out_path_utf8` is the file the host obtained from
/// `ManagedBufferFile.getSaveFile()`; the kernel opens/writes/closes it.  The
/// host keeps the `associate` / rebaseline step (`doSetSourceFile`) because
/// Java runs it after `saveCompleted` and after `outFile.setReadOnly()`.
#[no_mangle]
pub extern "C" fn gn_bmgr_save(
    bm: u64,
    out_path_utf8: *const c_char,
    mon: *const GnMonitor,
) -> i32 {
    ffi_body!({
        let out_path = match cpath_opt(out_path_utf8) {
            Ok(Some(p)) => p,
            Ok(None) => return illegal("null out path"),
            Err(code) => return code,
        };
        let cancel = || unsafe { monitor_cancelled(mon) };
        match with_bm(bm, |m| {
            m.save(Path::new(&out_path), &cancel).map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// `saveAs(...)`: same as [`gn_bmgr_save`] but the target must be empty.  The
/// `associate` flag is applied by the host (`BufferMgr.saveAs` → `doSetSourceFile`).
#[no_mangle]
pub extern "C" fn gn_bmgr_save_as(
    bm: u64,
    out_path_utf8: *const c_char,
    mon: *const GnMonitor,
) -> i32 {
    ffi_body!({
        let out_path = match cpath_opt(out_path_utf8) {
            Ok(Some(p)) => p,
            Ok(None) => return illegal("null out path"),
            Err(code) => return code,
        };
        let cancel = || unsafe { monitor_cancelled(mon) };
        match with_bm(bm, |m| {
            m.save_as(Path::new(&out_path), &cancel).map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// The ascending free-index list of the current generation (`doSave`'s
/// `outFile.setFreeIndexes(indexProvider.getFreeIndexes())`).
///
/// Length-probe semantics like `gn_bfile_get_param_names`: with `out == NULL`
/// (or `cap` too small) nothing is written, `*out_len` receives the required
/// count and `GN_OK` is returned.
#[no_mangle]
pub extern "C" fn gn_bmgr_get_free_indexes(
    bm: u64,
    out: *mut i32,
    cap: u32,
    out_len: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_len) {
            return c;
        }
        let free = match with_bm(bm, |m| Ok(m.get_free_indexes())) {
            Ok(v) => v,
            Err(c) => return c,
        };
        unsafe { *out_len = free.len() as u32 };
        if out.is_null() || (cap as usize) < free.len() {
            return GN_OK; // ask-for-the-length call
        }
        for (i, index) in free.iter().enumerate() {
            unsafe { *out.add(i) = *index };
        }
        GN_OK
    })
}
