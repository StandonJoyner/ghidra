use super::*;
use crate::db::ffi_bfile::{GnBuf, GnMonitor};
use crate::db::ffi_bmgr::{
    gn_bmgr_dispose, gn_bmgr_get_allocated_count, gn_bmgr_get_buffer, gn_bmgr_get_buffer_size,
    gn_bmgr_get_free_count, gn_bmgr_get_free_indexes, gn_bmgr_is_corrupted,
    gn_bmgr_modified_since_snapshot, gn_bmgr_open, gn_bmgr_release_buffer,
};
use crate::{GN_E_ILLEGAL_ARG, GN_OK};
use std::ffi::{c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

thread_local! {
    static LOOKUP_GATE: std::cell::RefCell<Option<Arc<(Mutex<u8>, Condvar)>>> =
        const { std::cell::RefCell::new(None) };
}

type LookupGate = (Mutex<u8>, Condvar);

pub(super) fn pause_at_recovery_lookup() {
    LOOKUP_GATE.with(|slot| {
        if let Some(gate) = slot.borrow().as_ref() {
            let (lock, cv) = &**gate;
            let mut state = lock.lock().unwrap();
            *state = 1;
            cv.notify_all();
            while *state != 2 {
                state = cv.wait(state).unwrap();
            }
        }
    });
}

fn lookup_gate() -> Arc<LookupGate> {
    let gate = Arc::new((Mutex::new(0), Condvar::new()));
    LOOKUP_GATE.with(|slot| *slot.borrow_mut() = Some(Arc::clone(&gate)));
    gate
}

fn await_lookup(gate: &LookupGate) {
    let (lock, cv) = gate;
    let mut state = lock.lock().unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while *state == 0 {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            left > Duration::ZERO,
            "worker did not reach recovery lookup"
        );
        let (next, _) = cv.wait_timeout(state, left).unwrap();
        state = next;
    }
    assert_eq!(*state, 1);
}

fn release_lookup(gate: &LookupGate) {
    let (lock, cv) = gate;
    *lock.lock().unwrap() = 2;
    cv.notify_all();
    LOOKUP_GATE.with(|slot| *slot.borrow_mut() = None);
}

const SOURCE_ID: i64 = 0x1122_3344_5566_7788;
const BS: usize = 1019;
static NEXT: AtomicU64 = AtomicU64::new(0);

struct TempFile(std::path::PathBuf);

impl TempFile {
    fn new(tag: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "gn_recovery_ffi_{}_{}_{}_{}.grf",
            tag,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }

    fn c_string(&self) -> CString {
        CString::new(self.0.to_string_lossy().as_bytes()).unwrap()
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn last_error() -> String {
    unsafe { CStr::from_ptr(crate::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn write_snapshot(file: &TempFile) -> u64 {
    let mut handle = 0;
    assert_eq!(
        gn_recovery_create_write(
            &mut handle,
            file.c_string().as_ptr(),
            SOURCE_ID,
            6,
            BS as i32,
        ),
        GN_OK,
        "{}",
        last_error()
    );
    assert_ne!(handle, 0);
    let payload = vec![0x55; BS];
    assert_eq!(
        gn_recovery_put_buffer(handle, 5, payload.as_ptr(), BS as u32),
        GN_OK
    );
    let payload = vec![0x11; BS];
    assert_eq!(
        gn_recovery_put_buffer(handle, 1, payload.as_ptr(), BS as u32),
        GN_OK
    );
    let free = [0, 3];
    assert_eq!(
        gn_recovery_set_free_index_list(handle, free.as_ptr(), free.len() as u32),
        GN_OK
    );
    assert_eq!(gn_recovery_set_index_count(handle, 6), GN_OK);
    let alpha = CString::new("alpha").unwrap();
    let zeta = CString::new("zeta").unwrap();
    assert_eq!(gn_recovery_set_user_param(handle, alpha.as_ptr(), 7), GN_OK);
    assert_eq!(gn_recovery_set_user_param(handle, zeta.as_ptr(), 9), GN_OK);
    assert_eq!(
        gn_recovery_set_parameter_order(handle, b"zeta\0alpha\0".as_ptr().cast(), 2),
        GN_OK
    );
    handle
}

fn create_snapshot(file: &TempFile) -> u64 {
    let handle = write_snapshot(file);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    handle
}

#[test]
fn invalidate_export_replaces_valid_snapshot_with_durable_invalid_file() {
    let file = TempFile::new("invalidate-export");
    let handle = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    assert_eq!(
        gn_recovery_invalidate(file.c_string().as_ptr(), SOURCE_ID, 3, BS as i32),
        GN_OK
    );
    let mut invalid = 0;
    assert_eq!(
        gn_recovery_open_read(&mut invalid, file.c_string().as_ptr()),
        GN_OK
    );
    let mut valid = 1;
    assert_eq!(
        gn_recovery_is_valid_for(invalid, SOURCE_ID, &mut valid),
        GN_OK
    );
    assert_eq!(valid, 0);
    let mut count = -1;
    assert_eq!(gn_recovery_get_index_count(invalid, &mut count), GN_OK);
    assert_eq!(count, 3);
    assert_eq!(gn_recovery_close(invalid, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(invalid), GN_OK);
}

fn open_bm(buffer_size: i32) -> u64 {
    let mut handle = 0;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), buffer_size, 64 * 1024, 10, &mut handle,),
        GN_OK
    );
    handle
}

fn prepare_populated_bm(bm: u64) {
    for expected in 0..6 {
        let mut data = vec![0xa0 + expected as u8; BS];
        let mut buf = GnBuf {
            id: 0,
            empty: 0,
            dirty: 1,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: BS as u32,
        };
        let mut id = -1;
        assert_eq!(
            crate::db::ffi_bmgr::gn_bmgr_create_buffer(bm, &mut buf, &mut id),
            GN_OK
        );
        assert_eq!(id, expected);
        data.fill(0xa0 + expected as u8);
        assert_eq!(gn_bmgr_release_buffer(bm, id, &buf, 1, 0), GN_OK);
    }
    let mut checkpointed = 0;
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_checkpoint(bm, &mut checkpointed),
        GN_OK
    );
    assert_eq!(checkpointed, 1);
}

fn bm_observable_state(bm: u64) -> String {
    let mut allocated = -1;
    let mut free_count = -1;
    let mut mods = -1;
    let mut changed = 255u8;
    let mut modified = 255u8;
    let mut undo = -1;
    let mut redo = -1;
    let mut checkpointed = 255u8;
    let mut free_len = 0;
    assert_eq!(gn_bmgr_get_allocated_count(bm, &mut allocated), GN_OK);
    assert_eq!(gn_bmgr_get_free_count(bm, &mut free_count), GN_OK);
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_get_mod_count(bm, &mut mods),
        GN_OK
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_is_changed(bm, &mut changed),
        GN_OK
    );
    assert_eq!(gn_bmgr_modified_since_snapshot(bm, &mut modified), GN_OK);
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_get_undo_count(bm, &mut undo),
        GN_OK
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_get_redo_count(bm, &mut redo),
        GN_OK
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_at_checkpoint(bm, &mut checkpointed),
        GN_OK
    );
    assert_eq!(
        gn_bmgr_get_free_indexes(bm, std::ptr::null_mut(), 0, &mut free_len),
        GN_OK
    );
    let mut free = vec![0i32; free_len as usize];
    assert_eq!(
        gn_bmgr_get_free_indexes(bm, free.as_mut_ptr(), free_len, &mut free_len),
        GN_OK
    );
    let mut buffers = Vec::new();
    for id in 0..8 {
        let mut data = vec![0u8; BS];
        let mut out_id = -1;
        let mut empty = 1;
        let mut dirty = 0;
        let mut buf = GnBuf {
            id,
            empty: 0,
            dirty: 0,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: BS as u32,
        };
        let rc = gn_bmgr_get_buffer(bm, id, &mut buf, &mut out_id, &mut empty, &mut dirty);
        if rc == GN_OK {
            assert_eq!(gn_bmgr_release_buffer(bm, out_id, &buf, 0, 0), GN_OK);
        }
        buffers.push((id, rc, data));
    }
    format!("allocated={allocated} free_count={free_count} free={free:?} mods={mods} changed={changed} modified={modified} undo={undo} redo={redo} checkpointed={checkpointed} buffers={buffers:?}")
}

fn assert_bm_buffer(bm: u64, id: i32, expected: u8) {
    let mut data = vec![0u8; BS];
    let mut out_id = -1;
    let mut empty = 1;
    let mut dirty = 0;
    let mut buf = GnBuf {
        id,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(
        gn_bmgr_get_buffer(bm, id, &mut buf, &mut out_id, &mut empty, &mut dirty),
        GN_OK
    );
    assert_eq!(data, vec![expected; BS]);
    assert_eq!(gn_bmgr_release_buffer(bm, out_id, &buf, 0, 0), GN_OK);
}

mod part1;
mod part2;

unsafe extern "C" fn cancel_immediately(_ctx: *mut c_void) -> i32 {
    1
}

unsafe extern "C" fn cancel_on_second_check(ctx: *mut c_void) -> i32 {
    let checks = &*(ctx as *const AtomicUsize);
    i32::from(checks.fetch_add(1, Ordering::SeqCst) >= 1)
}
