use super::*;
use std::ffi::{c_void, CString};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Barrier;
use std::time::{SystemTime, UNIX_EPOCH};

fn last_error() -> String {
    unsafe { CStr::from_ptr(crate::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn open_bm(buffer_size: i32, max_undos: i32) -> u64 {
    let mut h: u64 = 0;
    let rc = gn_bmgr_open(std::ptr::null(), buffer_size, 64 * 1024, max_undos, &mut h);
    assert_eq!(rc, GN_OK, "open failed: {}", last_error());
    assert_ne!(h, 0);
    h
}

fn buffer_size_of(h: u64) -> usize {
    let mut bs: i32 = 0;
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_OK);
    bs.max(0) as usize
}

#[test]
fn ffi_create_release_checkpoint_undo_roundtrip() {
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    assert_eq!(bs, 1019);

    let mut data = vec![0u8; bs];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    let mut id: i32 = -1;
    assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
    assert_eq!(id, 0);
    assert_eq!(buf.dirty, 1);

    let mut ok: u8 = 0;
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 0, "a locked buffer must not checkpoint");

    // Release inside a tiny helper so the borrow of `data` ends.
    data[0] = 0x42;
    let release = GnBuf {
        id,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    assert_eq!(gn_bmgr_release_buffer(h, id, &release, 1, 0), GN_OK);
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 1);

    let mut allocated: i32 = -1;
    assert_eq!(gn_bmgr_get_allocated_count(h, &mut allocated), GN_OK);
    assert_eq!(allocated, 1);

    let mut undo_ok: u8 = 0;
    assert_eq!(gn_bmgr_undo(h, 1, &mut undo_ok), GN_OK);
    assert_eq!(undo_ok, 1);
    assert_eq!(gn_bmgr_get_allocated_count(h, &mut allocated), GN_OK);
    assert_eq!(allocated, 0);

    let mut redo_ok: u8 = 0;
    assert_eq!(gn_bmgr_redo(h, &mut redo_ok), GN_OK);
    assert_eq!(redo_ok, 1);

    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    assert_eq!(gn_bmgr_dispose(h), GN_OK, "dispose must be idempotent");
}

/// Create one buffer and release it dirty, leaving a change to checkpoint.
fn seed_dirty(h: u64) {
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    let mut id: i32 = -1;
    assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
    assert_eq!(gn_bmgr_release_buffer(h, id, &buf, 1, 0), GN_OK);
}

/// Seed one dirty buffer then checkpoint, so `undo`/`redo` have a transaction.
fn seed_and_checkpoint(h: u64) {
    seed_dirty(h);
    let mut ok: u8 = 0;
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 1);
}

#[test]
fn ffi_index_count_and_snapshot_flag_reset_cover_logical_extent() {
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut ids = Vec::new();
    for i in 0..3u8 {
        let mut buf = GnBuf {
            id: 0,
            empty: 0,
            dirty: 1,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: bs as u32,
        };
        let mut id = -1;
        assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
        data[0] = i;
        assert_eq!(gn_bmgr_release_buffer(h, id, &buf, 1, 0), GN_OK);
        ids.push(id);
    }
    assert_eq!(gn_bmgr_delete_buffer(h, ids[1]), GN_OK);

    let mut count = -1;
    assert_eq!(gn_bmgr_get_index_count(h, &mut count), GN_OK);
    assert_eq!(count, 3, "logical extent retains the non-tail free index");
    let mut modified = 0;
    assert_eq!(gn_bmgr_modified_since_snapshot(h, &mut modified), GN_OK);
    assert_eq!(modified, 1);
    assert_eq!(gn_bmgr_reset_modified_since_snapshot(h), GN_OK);
    assert_eq!(gn_bmgr_modified_since_snapshot(h, &mut modified), GN_OK);
    assert_eq!(modified, 0);

    assert_eq!(
        gn_bmgr_get_index_count(h, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(gn_bmgr_close(h), GN_OK);
    assert_eq!(gn_bmgr_get_index_count(h, &mut count), GN_E_CLOSED);
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

#[test]
fn ffi_bad_and_closed_handles_report_the_abi_codes() {
    let mut bs: i32 = 0;
    assert_eq!(
        gn_bmgr_get_buffer_size(0xdead_beef, &mut bs),
        GN_E_BAD_HANDLE
    );
    assert_eq!(last_error(), "bad handle");

    let h = open_bm(1024, 4);
    assert_eq!(gn_bmgr_close(h), GN_OK);
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_E_CLOSED);
    assert_eq!(last_error(), "buffer manager is closed");
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

#[test]
fn ffi_dispose_with_a_live_view_reports_illegal_state() {
    let h = open_bm(1024, 10);
    let mut id: i32 = -1;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut len: i32 = 0;
    assert_eq!(
        gn_bmgr_create_buffer_view(h, &mut id, &mut ptr, &mut len),
        GN_OK
    );
    assert!(!ptr.is_null());
    assert_eq!(len as usize, buffer_size_of(h));

    // The view the caller never returned is reported, rather than leaving a
    // `MemorySegment` pointing into a freed cache page.
    assert_eq!(gn_bmgr_dispose(h), GN_E_ILLEGAL_STATE);
    assert_eq!(last_error(), format!("Buffer in use: {}", id));
    // The slot is gone either way, so a repeated dispose finds nothing.
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

#[test]
fn ffi_status_info_is_two_phase() {
    let h = open_bm(1024, 10);
    let mut len: u32 = 0;
    assert_eq!(
        gn_bmgr_get_status_info(h, std::ptr::null_mut(), 0, &mut len),
        GN_OK
    );
    assert!(len > 1);
    let mut text = vec![0u8; len as usize];
    assert_eq!(
        gn_bmgr_get_status_info(h, text.as_mut_ptr() as *mut c_char, len, &mut len),
        GN_OK
    );
    let s = String::from_utf8_lossy(&text[..text.len() - 1]).into_owned();
    assert!(s.starts_with("Checkpoints: "), "got {s:?}");
    assert!(s.contains("Buffer size: 1019"));
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

#[test]
fn ffi_save_without_source_is_rejected_and_can_save_is_false() {
    let h = open_bm(1024, 10);
    let mut can: u8 = 9;
    assert_eq!(gn_bmgr_can_save(h, &mut can), GN_OK);
    assert_eq!(can, 0, "no source file => canSave() is false");
    let out = temp_path("nosrc");
    let out_c = CString::new(out.to_string_lossy().into_owned()).expect("path");
    assert_eq!(gn_bmgr_save(h, out_c.as_ptr(), std::ptr::null()), GN_E_IO);
    assert_eq!(last_error(), "Save not allowed");
    // saveAs does not need a source (JavaBufferMgr.saveAs:1927-1953).
    assert_eq!(gn_bmgr_save_as(h, out_c.as_ptr(), std::ptr::null()), GN_OK);
    assert!(out.is_file(), "saveAs must create the target file");
    let mut len: u32 = 0;
    assert_eq!(
        gn_bmgr_get_free_indexes(h, std::ptr::null_mut(), 0, &mut len),
        GN_OK
    );
    assert_eq!(len, 0);
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn ffi_save_as_roundtrip_through_path_and_free_indexes() {
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut id: i32 = -1;
    let mut ids = Vec::new();
    for i in 0..3u8 {
        let mut buf = GnBuf {
            id: 0,
            empty: 0,
            dirty: 1,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: bs as u32,
        };
        // create_buffer is in/out: it fills the plane, so set the payload
        // afterwards and release it as dirty.
        assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
        data[0] = i;
        assert_eq!(gn_bmgr_release_buffer(h, id, &buf, 1, 0), GN_OK);
        ids.push(id);
    }
    // Free a non-last id: freeing the last id truncates the index space.
    assert_eq!(gn_bmgr_delete_buffer(h, ids[1]), GN_OK);

    let out = temp_path("as_path");
    let out_c = CString::new(out.to_string_lossy().into_owned()).expect("path");
    assert_eq!(gn_bmgr_save_as(h, out_c.as_ptr(), std::ptr::null()), GN_OK);

    let mut len: u32 = u32::MAX;
    assert_eq!(
        gn_bmgr_get_free_indexes(h, std::ptr::null_mut(), 0, &mut len),
        GN_OK,
        "NULL buffer is the ask-for-the-length call"
    );
    assert_eq!(len, 1);
    let mut free = vec![0i32; len as usize];
    assert_eq!(
        gn_bmgr_get_free_indexes(h, free.as_mut_ptr(), len, &mut len),
        GN_OK
    );
    assert_eq!(free, vec![1]);

    let mut f = crate::db::bfile::BufferFile::open(&out, true).expect("reopen");
    assert_eq!(f.index_count(), 3);
    assert_eq!(f.get_free_indexes().to_vec(), vec![1]);
    let mut got = vec![0u8; bs];
    f.get_buffer(0, &mut got).expect("get 0");
    assert_eq!(got[0], 0);
    f.get_buffer(2, &mut got).expect("get 2");
    assert_eq!(got[0], 2);
    drop(f);

    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn ffi_save_reports_cancellation() {
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    let mut id: i32 = -1;
    assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
    assert_eq!(gn_bmgr_release_buffer(h, id, &buf, 1, 0), GN_OK);
    assert_eq!(last_error(), "");

    unsafe extern "C" fn cancelled(_ctx: *mut c_void) -> i32 {
        1
    }
    let mon = GnMonitor {
        is_cancelled: Some(cancelled),
        ctx: std::ptr::null_mut(),
    };
    let out = temp_path("cancel");
    let out_c = CString::new(out.to_string_lossy().into_owned()).expect("path");
    let rc = gn_bmgr_save_as(h, out_c.as_ptr(), &mon);
    let _ = mon;
    assert_eq!(rc, GN_E_CANCELLED, "msg={}", last_error());
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&out);
}

fn temp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "gn_ffi_bmgr_save_{}_{}_{}.gbf",
        tag,
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ))
}

#[test]
fn ffi_corrupted_manager_refuses_buffers_but_reports_can_save() {
    let h = open_bm(1024, 10);
    assert_eq!(gn_bmgr_set_corrupted_state(h), GN_OK);
    let mut corrupt: u8 = 0;
    assert_eq!(gn_bmgr_is_corrupted(h, &mut corrupt), GN_OK);
    assert_eq!(corrupt, 1);
    let mut can: u8 = 9;
    assert_eq!(gn_bmgr_can_save(h, &mut can), GN_OK);
    assert_eq!(can, 0);
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    let mut id: i32 = -1;
    assert_eq!(
        gn_bmgr_create_buffer(h, &mut buf, &mut id),
        GN_E_IO,
        "corrupted manager must refuse"
    );
    assert_eq!(last_error(), "Corrupted BufferMgr state");
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    let _ = SystemTime::now().duration_since(UNIX_EPOCH);
}

/// ABI-level regression for the fresh-manager `isChanged()` defect: the
/// facade reads the initial state right after gn_bmgr_open and must see an
/// unchanged manager sitting at the baseline checkpoint.
#[test]
fn ffi_fresh_manager_is_not_changed() {
    let h = open_bm(1024, 10);

    let mut changed: u8 = 9;
    assert_eq!(gn_bmgr_is_changed(h, &mut changed), GN_OK);
    assert_eq!(changed, 0, "fresh manager must not report a change");

    let mut at_cp: u8 = 9;
    assert_eq!(gn_bmgr_at_checkpoint(h, &mut at_cp), GN_OK);
    assert_eq!(at_cp, 1);

    let mut mod_count: i64 = -1;
    assert_eq!(gn_bmgr_get_mod_count(h, &mut mod_count), GN_OK);
    assert_eq!(mod_count, 0);

    let mut can: u8 = 9;
    assert_eq!(gn_bmgr_can_save(h, &mut can), GN_OK);
    assert_eq!(can, 0, "no source file yet, so saving is not allowed");

    // The initial status text shows the 0-based baseline id.
    let mut len: u32 = 0;
    assert_eq!(
        gn_bmgr_get_status_info(h, std::ptr::null_mut(), 0, &mut len),
        GN_OK
    );
    let mut text = vec![0i8; len as usize];
    assert_eq!(
        gn_bmgr_get_status_info(h, text.as_mut_ptr(), len, &mut len),
        GN_OK
    );
    let s = unsafe { CStr::from_ptr(text.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    assert!(s.starts_with("Checkpoints: 0"), "got {s:?}");

    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

/// ABI-level regression for the freed-then-reallocated undo/redo sequence
/// that native-mode `BufferMgrTest.testRedo` hit (BufferMgrTest.java:581).
/// Java's undo/redo free the index unconditionally
/// (JavaBufferMgr.java:1355-1358 and :1433-1439), so the ABI must return
/// GN_OK for a correct sequence instead of a reconciliation error.
#[test]
fn ffi_reallocated_buffer_undo_redo_returns_ok() {
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    let mut data = vec![0u8; bs];
    let mut id: i32 = -1;

    {
        let mut buf = GnBuf {
            id: 0,
            empty: 0,
            dirty: 0,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: bs as u32,
        };
        assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut id), GN_OK);
    }
    assert_eq!(id, 0);
    data[0] = 1;
    let rel = GnBuf {
        id,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    assert_eq!(gn_bmgr_release_buffer(h, id, &rel, 1, 0), GN_OK);

    let mut ok: u8 = 0;
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 1);

    // Free buffer 0 and hand the freed index out again in a later checkpoint.
    assert_eq!(gn_bmgr_delete_buffer(h, id), GN_OK);
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 1);

    let mut reused: i32 = -1;
    {
        let mut buf = GnBuf {
            id: 0,
            empty: 0,
            dirty: 0,
            _pad: [0; 2],
            data: data.as_mut_ptr(),
            data_len: bs as u32,
        };
        assert_eq!(gn_bmgr_create_buffer(h, &mut buf, &mut reused), GN_OK);
    }
    assert_eq!(reused, id, "the freed index must be reused");
    let rel2 = GnBuf {
        id: reused,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: bs as u32,
    };
    assert_eq!(gn_bmgr_release_buffer(h, reused, &rel2, 1, 0), GN_OK);
    assert_eq!(gn_bmgr_checkpoint(h, &mut ok), GN_OK);
    assert_eq!(ok, 1);

    // undo the re-allocation: Java frees the index, no guard.
    let mut undo_ok: u8 = 0;
    let rc = gn_bmgr_undo(h, 1, &mut undo_ok);
    assert_eq!(rc, GN_OK, "gn_bmgr_undo: {}", last_error());
    assert_eq!(undo_ok, 1);
    let mut free: i32 = -1;
    assert_eq!(gn_bmgr_get_free_count(h, &mut free), GN_OK);
    assert_eq!(free, 1);

    // redo it: the index is allocated again.
    let mut redo_ok: u8 = 0;
    let rc = gn_bmgr_redo(h, &mut redo_ok);
    assert_eq!(rc, GN_OK, "gn_bmgr_redo: {}", last_error());
    assert_eq!(redo_ok, 1);
    let mut allocated: i32 = -1;
    assert_eq!(gn_bmgr_get_allocated_count(h, &mut allocated), GN_OK);
    assert_eq!(allocated, 1);

    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

/* -------------------------------------------------------------- *
 * Concurrency regressions (`l0-abi-draft.md:227`)
 * -------------------------------------------------------------- */

/// Regression for the frozen ABI rule "同一个句柄允许跨线程调用 … Rust 内部
/// 对每个句柄加一把 Mutex" (`docs/programdb/design/l0-abi-draft.md:227`).
///
/// The old `take_bm`/`put_bm` protocol moved the `Bm` out of the handle table
/// for the duration of every call, so a second overlapping call on the same
/// handle failed with `GN_E_ILLEGAL_STATE` ("handle is in use").  Calls must
/// now queue on the per-handle mutex and all return `GN_OK`.
#[test]
fn concurrent_calls_on_same_handle_queue() {
    const THREADS: usize = 4;
    const ITERS: usize = 100;
    let h = open_bm(1024, 10);
    let gate = Arc::new(Barrier::new(THREADS));
    let rejections = Arc::new(Mutex::new(Vec::<String>::new()));

    let mut workers = Vec::new();
    for t in 0..THREADS {
        let gate = Arc::clone(&gate);
        let rejections = Arc::clone(&rejections);
        workers.push(std::thread::spawn(move || {
            for i in 0..ITERS {
                // Keep the four threads in lockstep so the calls overlap.
                gate.wait();
                let mut bs: i32 = 0;
                let rc = gn_bmgr_get_buffer_size(h, &mut bs);
                if rc != GN_OK {
                    rejections.lock().unwrap().push(format!(
                        "thread {t} iter {i}: get_buffer_size rc={rc} msg={:?}",
                        last_error()
                    ));
                }
                let mut len: u32 = 0;
                let rc = gn_bmgr_get_status_info(h, std::ptr::null_mut(), 0, &mut len);
                if rc != GN_OK {
                    rejections.lock().unwrap().push(format!(
                        "thread {t} iter {i}: get_status_info rc={rc} msg={:?}",
                        last_error()
                    ));
                }
                let (mut hits, mut misses) = (0i64, 0i64);
                let (mut low_water, mut cache_size, mut on_hand) = (0i32, 0i32, 0i32);
                let rc = gn_bmgr_get_cache_stats(
                    h,
                    &mut hits,
                    &mut misses,
                    &mut low_water,
                    &mut cache_size,
                    &mut on_hand,
                );
                if rc != GN_OK {
                    rejections.lock().unwrap().push(format!(
                        "thread {t} iter {i}: get_cache_stats rc={rc} msg={:?}",
                        last_error()
                    ));
                }
                gate.wait();
            }
        }));
    }
    for w in workers {
        w.join().expect("calls on a shared handle must not panic");
    }

    let rejections = rejections.lock().unwrap().clone();
    assert!(
        !rejections.iter().any(|r| r.contains("handle is in use")),
        "the moved-out-of-slot protocol must be unreachable: {:?}",
        rejections
    );
    assert!(
        !rejections
            .iter()
            .any(|r| r.contains(&format!("rc={GN_E_ILLEGAL_STATE} "))),
        "no call may report GN_E_ILLEGAL_STATE: {:?}",
        rejections
    );
    assert!(
        rejections.is_empty(),
        "every concurrent call on one handle must succeed, got {} failure(s): {:?}",
        rejections.len(),
        &rejections[..rejections.len().min(5)]
    );
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

/// `gn_bmgr_dispose` while other threads are inside calls: the in-flight
/// calls keep the `Bm` alive through their cloned `Arc` (no use-after-free,
/// no panic), concurrent callers still queue instead of rejecting each other
/// (the old protocol answered `GN_E_ILLEGAL_STATE`), and every later call
/// reports `GN_E_BAD_HANDLE`.
#[test]
fn dispose_while_call_in_flight_is_safe() {
    let h = open_bm(1024, 10);
    let stop = Arc::new(AtomicBool::new(false));
    let completed = Arc::new(AtomicUsize::new(0));
    let unexpected = Arc::new(Mutex::new(Vec::<String>::new()));

    fn hammer(
        h: u64,
        stop: &AtomicBool,
        completed: &AtomicUsize,
        unexpected: &Mutex<Vec<String>>,
    ) {
        let mut bs: i32 = 0;
        while !stop.load(Ordering::Relaxed) {
            let rc = gn_bmgr_get_buffer_size(h, &mut bs);
            // GN_OK while the handle lives; GN_E_BAD_HANDLE / GN_E_CLOSED
            // once the dispose won.  Anything else is a defect: a panic
            // reports GN_E_INTERNAL, and the old moved-out-of-slot protocol
            // reported GN_E_ILLEGAL_STATE here.
            if rc != GN_OK && rc != GN_E_BAD_HANDLE && rc != GN_E_CLOSED {
                unexpected
                    .lock()
                    .unwrap()
                    .push(format!("in-flight rc={rc} msg={:?}", last_error()));
            }
            completed.fetch_add(1, Ordering::Relaxed);
        }
    }

    // Two callers, so the dispose lands while one call is genuinely in
    // flight and the other caller is queued on the same handle.
    let mut workers = Vec::new();
    for _ in 0..2 {
        let stop = Arc::clone(&stop);
        let completed = Arc::clone(&completed);
        let unexpected = Arc::clone(&unexpected);
        workers.push(std::thread::spawn(move || {
            hammer(h, &stop, &completed, &unexpected)
        }));
    }

    // Let the worker get well into the call loop, then pull the handle out
    // from under it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while completed.load(Ordering::Relaxed) < 10_000 && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    stop.store(true, Ordering::Relaxed);
    for worker in workers {
        worker.join().expect("an in-flight call must not panic");
    }

    let unexpected = unexpected.lock().unwrap().clone();
    assert!(
        unexpected.is_empty(),
        "in-flight call failed: {unexpected:?}"
    );

    let mut bs: i32 = 0;
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    assert_eq!(gn_bmgr_dispose(h), GN_OK, "dispose stays idempotent");
}

/// Per-handle serialization keeps the manager's own state consistent: with
/// four threads creating and releasing buffers on one handle, every id is
/// handed out exactly once and the manager's allocated count equals the
/// number of successful creations.
#[test]
fn serialized_calls_see_consistent_state() {
    const THREADS: usize = 4;
    const ITERS: usize = 50;
    let h = open_bm(1024, 10);
    let bs = buffer_size_of(h);
    let ids = Arc::new(Mutex::new(Vec::<i32>::new()));
    let failures = Arc::new(Mutex::new(Vec::<String>::new()));

    let mut workers = Vec::new();
    for t in 0..THREADS {
        let ids = Arc::clone(&ids);
        let failures = Arc::clone(&failures);
        workers.push(std::thread::spawn(move || {
            let mut data = vec![0u8; bs];
            for i in 0..ITERS {
                let mut created = GnBuf {
                    id: 0,
                    empty: 0,
                    dirty: 0,
                    _pad: [0; 2],
                    data: data.as_mut_ptr(),
                    data_len: bs as u32,
                };
                let mut id: i32 = -1;
                let rc = gn_bmgr_create_buffer(h, &mut created, &mut id);
                if rc != GN_OK {
                    failures.lock().unwrap().push(format!(
                        "thread {t} iter {i}: create_buffer rc={rc} msg={:?}",
                        last_error()
                    ));
                    continue;
                }
                data[0] = t as u8;
                data[1] = i as u8;
                let payload = GnBuf {
                    id,
                    empty: 0,
                    dirty: 1,
                    _pad: [0; 2],
                    data: data.as_mut_ptr(),
                    data_len: bs as u32,
                };
                let rc = gn_bmgr_release_buffer(h, id, &payload, 1, 0);
                if rc != GN_OK {
                    failures.lock().unwrap().push(format!(
                        "thread {t} iter {i}: release_buffer id={id} rc={rc} msg={:?}",
                        last_error()
                    ));
                    continue;
                }
                ids.lock().unwrap().push(id);
            }
        }));
    }
    for w in workers {
        w.join().expect("concurrent create/release must not panic");
    }

    let failures = failures.lock().unwrap().clone();
    assert!(
        failures.is_empty(),
        "concurrent create/release failed: {failures:?}"
    );

    let mut seen = ids.lock().unwrap().clone();
    assert_eq!(seen.len(), THREADS * ITERS);
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(
        seen.len(),
        THREADS * ITERS,
        "the same buffer id was handed out twice"
    );

    let mut allocated: i32 = -1;
    assert_eq!(gn_bmgr_get_allocated_count(h, &mut allocated), GN_OK);
    assert_eq!(
        allocated as usize,
        THREADS * ITERS,
        "allocated count must equal the successful creations"
    );
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

/// Same-handle serialization after the handle table became read-mostly: with
/// the manager mutex held (as a long call would hold it), a second call on
/// that handle must **block** until the first finishes and then return
/// `GN_OK` — it may neither fail (`GN_E_ILLEGAL_STATE` / "handle is in use",
/// the removed `take_bm`/`put_bm` behaviour) nor run concurrently.
#[test]
fn second_call_on_one_handle_waits_for_the_first() {
    let h = open_bm(1024, 10);

    // Hold the manager exactly like an in-flight call does.
    let cell = lookup_cell(h).expect("a live handle must resolve");
    let guard = lock_bm(&cell);

    let finished = Arc::new(AtomicBool::new(false));
    let queued = {
        let finished = Arc::clone(&finished);
        std::thread::spawn(move || {
            let mut bs: i32 = 0;
            let rc = gn_bmgr_get_buffer_size(h, &mut bs);
            let msg = last_error();
            finished.store(true, Ordering::SeqCst);
            (rc, msg)
        })
    };

    // Give the queued call ample time to (wrongly) return early.
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(
        !finished.load(Ordering::SeqCst),
        "a call on a busy handle must queue on its mutex, not race or fail"
    );

    drop(guard);
    let (rc, msg) = queued.join().expect("the queued call must not panic");
    assert_eq!(rc, GN_OK, "the queued call failed: {msg:?}");
    assert!(finished.load(Ordering::SeqCst));
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
}

/// The new lookup path must keep the exact ABI codes: a stale generation or
/// a disposed handle is `GN_E_BAD_HANDLE` (-100), a closed-but-known handle is
/// `GN_E_CLOSED` (-3), and the messages stay byte-identical to Java's.
#[test]
fn lookup_rejects_stale_and_closed_handles_with_their_abi_codes() {
    // Pin the numbers the Java side compares against.
    assert_eq!(GN_E_BAD_HANDLE, -100);
    assert_eq!(GN_E_CLOSED, -3);

    let h = open_bm(1024, 10);
    let (idx, gen) = (slot_index(h), handle_gen(h));
    // Same slot, generation + 1: never handed out.
    let stale = encode(idx, gen.wrapping_add(1));
    // Same generation, slot far past the end of the table.
    let unknown = encode(idx.wrapping_add(1000), gen);

    let mut bs: i32 = 0;
    assert_eq!(gn_bmgr_get_buffer_size(stale, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    assert!(matches!(lookup_cell(stale), Err(GN_E_BAD_HANDLE)));

    assert_eq!(gn_bmgr_get_buffer_size(unknown, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    assert!(matches!(lookup_cell(unknown), Err(GN_E_BAD_HANDLE)));

    // The live handle is unaffected by the rejected lookups.
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_OK);
    assert_eq!(bs, 1019);

    // Closed but still in the table: GN_E_CLOSED with Java's message.
    assert_eq!(gn_bmgr_close(h), GN_OK);
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_E_CLOSED);
    assert_eq!(last_error(), "buffer manager is closed");
    // A stale generation of the closed slot is still a bad handle, not closed.
    assert_eq!(gn_bmgr_get_buffer_size(stale, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    // Closing twice reports closed again (the slot is known).
    assert_eq!(gn_bmgr_close(h), GN_E_CLOSED);
    assert_eq!(last_error(), "buffer manager is closed");

    // Disposed: the slot becomes a tombstone and the handle is unknown again.
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    assert!(matches!(lookup_cell(h), Err(GN_E_BAD_HANDLE)));

    // Dispose stays idempotent, also for handles that were never inserted.
    assert_eq!(gn_bmgr_dispose(h), GN_OK);
    assert_eq!(gn_bmgr_dispose(unknown), GN_OK);
    assert_eq!(gn_bmgr_get_buffer_size(h, &mut bs), GN_E_BAD_HANDLE);
}
