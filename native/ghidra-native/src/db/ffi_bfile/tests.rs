use super::*;
use std::ffi::CString;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};

const BS: i32 = 1024;

/// A unique, non-existent temp path for one test.
fn temp_path(tag: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "gn_ffi_bfile_{}_{}_{}.gbf",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = std::fs::remove_file(&p);
    p
}

fn cpath_of(p: &Path) -> CString {
    CString::new(p.to_str().unwrap()).unwrap()
}

fn create_file(p: &Path) -> u64 {
    let cp = cpath_of(p);
    let mut h: u64 = 0;
    assert_eq!(gn_bfile_create(cp.as_ptr(), BS, &mut h), GN_OK);
    assert_ne!(h, 0);
    h
}

fn open_file(p: &Path, ro: bool) -> u64 {
    let cp = cpath_of(p);
    let mut h: u64 = 0;
    assert_eq!(gn_bfile_open(cp.as_ptr(), ro as u8, &mut h), GN_OK);
    h
}

/// Create a file with an explicit buffer size (`block_size = buffer_size + 5`;
/// the helpers above use [`BS`]).
fn create_file_sized(p: &Path, buffer_size: i32) -> u64 {
    let cp = cpath_of(p);
    let mut h: u64 = 0;
    assert_eq!(gn_bfile_create(cp.as_ptr(), buffer_size, &mut h), GN_OK);
    assert_ne!(h, 0);
    h
}

unsafe fn last_error() -> String {
    CStr::from_ptr(crate::gn_last_error())
        .to_str()
        .unwrap_or("")
        .to_owned()
}

#[test]
fn create_put_get_dispose() {
    let path = temp_path("putget");
    let h = create_file(&path);

    let mut d0 = vec![0xABu8; BS as usize];
    let b0 = GnBuf {
        id: 7,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: d0.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_put(h, 0, &b0), GN_OK);

    let mut d1 = vec![0xCDu8; BS as usize];
    let b1 = GnBuf {
        id: 9,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: d1.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_put(h, 1, &b1), GN_OK);

    let mut out0 = vec![0u8; BS as usize];
    let mut r0 = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: out0.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_get(h, 0, &mut r0), GN_OK);
    assert_eq!(r0.id, 7);
    assert_eq!(r0.empty, 0);
    assert_eq!(r0.dirty, 0);
    assert!(out0.iter().all(|&b| b == 0xAB));

    let mut out1 = vec![0u8; BS as usize];
    let mut r1 = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: out1.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_get(h, 1, &mut r1), GN_OK);
    assert_eq!(r1.id, 9);
    assert!(out1.iter().all(|&b| b == 0xCD));

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn bad_handle_codes() {
    let mut size = 0i32;
    assert_eq!(gn_bfile_get_buffer_size(0, &mut size), GN_E_BAD_HANDLE);
    assert_eq!(size, 0);

    let path = temp_path("badhandle");
    let h = create_file(&path);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    // Second dispose is idempotent (§1.3).
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    // Use after dispose.
    assert_eq!(gn_bfile_get_buffer_size(h, &mut size), GN_E_BAD_HANDLE);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn null_out_pointer() {
    let path = temp_path("nullout");
    let h = create_file(&path);
    assert_eq!(
        gn_bfile_get_buffer_size(h, ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    let msg = unsafe { last_error() };
    assert_eq!(msg, "null out pointer");
    assert_eq!(crate::gn_last_error_kind(), GN_E_ILLEGAL_ARG);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn free_indexes_two_segment() {
    let path = temp_path("freelist");
    let h = create_file(&path);

    let idx = [2i32, 5, 9];
    assert_eq!(
        gn_bfile_set_free_indexes(h, idx.as_ptr(), idx.len() as u32),
        GN_OK
    );

    // Phase 1: NULL buf -> only the length.
    let mut len: u32 = 0;
    assert_eq!(
        gn_bfile_get_free_indexes(h, ptr::null_mut(), 0, &mut len),
        GN_OK
    );
    assert_eq!(len, 3);

    // Phase 2: real buffer.
    let mut buf = [0i32; 3];
    let mut len2: u32 = 0;
    assert_eq!(
        gn_bfile_get_free_indexes(h, buf.as_mut_ptr(), 3, &mut len2),
        GN_OK
    );
    assert_eq!(len2, 3);
    assert_eq!(buf, [2, 5, 9]);

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn param_order_via_ffi() {
    let path = temp_path("params");
    let h = create_file(&path);

    for (name, value) in [("alpha", 1i32), ("beta", 2), ("gamma", 3)] {
        let c = CString::new(name).unwrap();
        assert_eq!(gn_bfile_set_param(h, c.as_ptr(), value), GN_OK);
    }
    // Hashtable semantics: a repeated name replaces the value in place and
    // does not add a second entry or move the position.
    assert_eq!(
        gn_bfile_set_param(h, CString::new("alpha").unwrap().as_ptr(), 99),
        GN_OK
    );

    // Facade-supplied order: gamma, alpha, beta (packed NUL-separated).
    let packed = b"gamma\0alpha\0beta\0";
    assert_eq!(
        gn_bfile_set_param_order(h, packed.as_ptr() as *const c_char, 3),
        GN_OK
    );
    assert_eq!(gn_bfile_close(h), GN_OK);

    let h2 = open_file(&path, false);
    let mut bytes: u32 = 0;
    let mut count: u32 = 0;
    assert_eq!(
        gn_bfile_get_param_names(h2, ptr::null_mut(), 0, &mut bytes, &mut count),
        GN_OK
    );
    assert_eq!(count, 3);
    assert_eq!(
        bytes,
        ("gamma".len() + 1 + "alpha".len() + 1 + "beta".len() + 1) as u32
    );

    let mut buf = vec![0 as c_char; bytes as usize];
    let mut bytes2: u32 = 0;
    let mut count2: u32 = 0;
    assert_eq!(
        gn_bfile_get_param_names(h2, buf.as_mut_ptr(), bytes, &mut bytes2, &mut count2),
        GN_OK
    );
    assert_eq!((bytes2, count2), (bytes, 3));
    let raws: Vec<&[u8]> = unsafe {
        std::slice::from_raw_parts(buf.as_ptr() as *const u8, bytes as usize)
            .split(|&b| b == 0)
            .filter(|s| !s.is_empty())
            .collect()
    };
    assert_eq!(raws, vec![b"gamma".as_slice(), b"alpha", b"beta"]);
    assert_eq!(
        gn_bfile_get_param(h2, CString::new("beta").unwrap().as_ptr(), &mut 0i32),
        GN_OK
    );
    let mut alpha = 0i32;
    assert_eq!(
        gn_bfile_get_param(h2, CString::new("alpha").unwrap().as_ptr(), &mut alpha),
        GN_OK
    );
    assert_eq!(alpha, 99);

    assert_eq!(gn_bfile_dispose(h2), GN_OK);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn close_then_get_returns_closed() {
    let path = temp_path("closed");
    let h = create_file(&path);
    assert_eq!(gn_bfile_close(h), GN_OK);

    let mut out = vec![0u8; BS as usize];
    let mut b = GnBuf {
        id: 0,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: out.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_get(h, 0, &mut b), GN_E_CLOSED);
    // The handle is still disposable after close.
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn peek_poke_static() {
    let path = temp_path("pokee");
    let h = create_file(&path);
    let mut d = vec![0x11u8; BS as usize];
    let b = GnBuf {
        id: 1,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: d.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_put(h, 0, &b), GN_OK);
    assert_eq!(gn_bfile_close(h), GN_OK);

    let cp = cpath_of(&path);
    let mut pd = vec![0x22u8; BS as usize];
    let pbuf = GnBuf {
        id: 42,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: pd.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_poke(cp.as_ptr(), 0, &pbuf), GN_OK);

    let mut out = vec![0u8; BS as usize];
    let mut rb = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: out.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_peek(cp.as_ptr(), 0, &mut rb), GN_OK);
    assert_eq!(rb.id, 42);
    assert_eq!(rb.dirty, 0);
    assert!(out.iter().all(|&x| x == 0x22));

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn set_file_id_roundtrip() {
    let path = temp_path("fileid");
    let h = create_file(&path);
    let wanted: i64 = 0x1122_3344_5566_7788;

    assert_eq!(gn_bfile_set_file_id(h, wanted), GN_OK);
    let mut id = 0i64;
    assert_eq!(gn_bfile_get_file_id(h, &mut id), GN_OK);
    assert_eq!(id, wanted);
    assert_eq!(gn_bfile_close(h), GN_OK);

    let h2 = open_file(&path, false);
    let mut id2 = 0i64;
    assert_eq!(gn_bfile_get_file_id(h2, &mut id2), GN_OK);
    assert_eq!(id2, wanted);

    // set_buffer_count mirrors the package-private Java setter.
    assert_eq!(gn_bfile_set_buffer_count(h2, -1), GN_E_ILLEGAL_ARG);
    assert_eq!(gn_bfile_set_buffer_count(h2, 3), GN_OK);
    let mut n = 0i32;
    assert_eq!(gn_bfile_get_index_count(h2, &mut n), GN_OK);
    assert_eq!(n, 3);

    assert_eq!(gn_bfile_dispose(h2), GN_OK);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn set_read_only_explicit_state() {
    let path = temp_path("setro");
    let h = create_file(&path);

    // Requested read-only: changed, and is_read_only reflects the request.
    let mut changed = 0u8;
    assert_eq!(gn_bfile_set_read_only(h, 1, &mut changed), GN_OK);
    assert_eq!(changed, 1);
    let mut ro = 0u8;
    assert_eq!(gn_bfile_is_read_only(h, &mut ro), GN_OK);
    assert_eq!(ro, 1);
    // Same request again: no change.
    changed = 1;
    assert_eq!(gn_bfile_set_read_only(h, 1, &mut changed), GN_OK);
    assert_eq!(changed, 0);

    // Back to writable; out_changed may be NULL.
    assert_eq!(gn_bfile_set_read_only(h, 0, ptr::null_mut()), GN_OK);
    assert_eq!(gn_bfile_is_read_only(h, &mut ro), GN_OK);
    assert_eq!(ro, 0);
    changed = 1;
    assert_eq!(gn_bfile_set_read_only(h, 0, &mut changed), GN_OK);
    assert_eq!(changed, 0);

    // The reopening really restored write access.
    let mut d = vec![0x77u8; BS as usize];
    let b = GnBuf {
        id: 1,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: d.as_mut_ptr(),
        data_len: BS as u32,
    };
    assert_eq!(gn_bfile_put(h, 0, &b), GN_OK);

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn set_path_then_set_read_only_via_ffi() {
    let old = temp_path("setpathffi");
    let new = temp_path("setpathffi-new");
    let _ = std::fs::remove_file(&old);
    let _ = std::fs::remove_file(&new);
    let h = create_file(&old);
    assert!(old.exists());
    std::fs::rename(&old, &new).unwrap();

    let cp = cpath_of(&new);
    assert_eq!(gn_bfile_set_path(h, cp.as_ptr()), GN_OK);
    let mut changed = 0u8;
    assert_eq!(gn_bfile_set_read_only(h, 1, &mut changed), GN_OK);
    assert_eq!(changed, 1);
    let mut ro = 0u8;
    assert_eq!(gn_bfile_is_read_only(h, &mut ro), GN_OK);
    assert_eq!(ro, 1);

    // delete() after the rename must target the new name, not ENOENT.
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&new);
    assert!(!new.exists());
}

#[test]
fn set_path_error_codes_via_ffi() {
    let path = temp_path("setpatherr");
    let _ = std::fs::remove_file(&path);
    let h = create_file(&path);

    // A NULL path is an illegal argument, not a crash.
    assert_eq!(gn_bfile_set_path(h, ptr::null()), GN_E_ILLEGAL_ARG);
    assert_eq!(crate::gn_last_error_kind(), GN_E_ILLEGAL_ARG);

    // A path that does not exist is rejected (GN_E_IO) instead of being
    // adopted, so a typo can never retarget the handle silently.
    let missing = temp_path("setpatherr-missing");
    let _ = std::fs::remove_file(&missing);
    let cp = cpath_of(&missing);
    assert_eq!(gn_bfile_set_path(h, cp.as_ptr()), GN_E_IO);
    assert_eq!(crate::gn_last_error_kind(), GN_E_IO);

    // After close the handle exists but has no file.
    assert_eq!(gn_bfile_close(h), GN_OK);
    let cp2 = cpath_of(&path);
    assert_eq!(gn_bfile_set_path(h, cp2.as_ptr()), GN_E_CLOSED);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn put_free_block_appends() {
    let path = temp_path("putfree");
    let h = create_file_sized(&path, 512 - 5);
    let bs = 512 - 5;

    let mut d = vec![0x5Au8; bs];
    let b = GnBuf {
        id: 3,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: d.as_mut_ptr(),
        data_len: bs as u32,
    };
    assert_eq!(gn_bfile_put(h, 0, &b), GN_OK);
    // Index == bufferCount (1) appends a free block at the end, but the
    // free index list is owned by the caller and must stay untouched.
    assert_eq!(gn_bfile_put_free_block(h, 1, -1), GN_OK);
    let mut free_len: u32 = 0;
    assert_eq!(
        gn_bfile_get_free_indexes(h, ptr::null_mut(), 0, &mut free_len),
        GN_OK
    );
    assert_eq!(free_len, 0);

    let mut count = 0i32;
    assert_eq!(gn_bfile_get_index_count(h, &mut count), GN_OK);
    assert_eq!(count, 2);
    assert_eq!(gn_bfile_close(h), GN_OK);

    let h2 = open_file(&path, false);
    let mut len: u32 = 0;
    assert_eq!(
        gn_bfile_get_free_indexes(h2, ptr::null_mut(), 0, &mut len),
        GN_OK
    );
    assert_eq!(len, 0);

    assert_eq!(gn_bfile_dispose(h2), GN_OK);
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn truncate_drops_blocks() {
    let path = temp_path("truncate");
    let h = create_file_sized(&path, 512 - 5);
    let bs = 512 - 5;

    for i in 0..4 {
        let mut d = vec![i as u8; bs];
        let b = GnBuf {
            id: i,
            empty: 0,
            dirty: 0,
            _pad: [0; 2],
            data: d.as_mut_ptr(),
            data_len: bs as u32,
        };
        assert_eq!(gn_bfile_put(h, i, &b), GN_OK);
    }
    assert_eq!(gn_bfile_truncate(h, 1), GN_OK);

    let mut count = 0i32;
    assert_eq!(gn_bfile_get_index_count(h, &mut count), GN_OK);
    assert_eq!(count, 1);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), (1 + 1) * 512);

    let mut out = vec![0u8; bs];
    let mut r = GnBuf {
        id: 0,
        empty: 0,
        dirty: 1,
        _pad: [0; 2],
        data: out.as_mut_ptr(),
        data_len: bs as u32,
    };
    assert_eq!(gn_bfile_get(h, 1, &mut r), GN_E_EOF);

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn put_free_block_index_too_large() {
    let path = temp_path("putfreebig");
    let h = create_file_sized(&path, 512 - 5);

    assert_eq!(gn_bfile_put_free_block(h, 5, -1), GN_E_EOF);
    assert_eq!(
        unsafe { last_error() },
        "Free buffer index too large (5 > 0)"
    );

    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

/* -------------------------------------------------------------- *
 * Concurrency regressions (`l0-abi-draft.md:227`)
 * -------------------------------------------------------------- */

/// Regression for the frozen ABI rule "同一个句柄允许跨线程调用 … Rust 内部
/// 对每个句柄加一把 Mutex" (`docs/programdb/design/l0-abi-draft.md:227`).
///
/// The old `take_file`/`put_file` protocol moved the `BufferFile` out of the
/// handle table for the duration of every call, so a second overlapping call
/// on the same handle failed with `GN_E_ILLEGAL_STATE` (-7, "handle is in
/// use").  Calls must now queue on the per-handle mutex and all return
/// `GN_OK`.
#[test]
fn concurrent_calls_on_same_handle_queue() {
    const THREADS: usize = 4;
    const ITERS: usize = 100;
    let path = temp_path("concurrent");
    let h = create_file(&path);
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
                let rc = gn_bfile_get_buffer_size(h, &mut bs);
                if rc != GN_OK || bs != BS {
                    rejections.lock().unwrap().push(format!(
                        "thread {t} iter {i}: get_buffer_size rc={rc} out={bs} msg={:?}",
                        unsafe { last_error() }
                    ));
                }
                let mut count: i32 = -1;
                let rc = gn_bfile_get_index_count(h, &mut count);
                if rc != GN_OK || count != 0 {
                    rejections.lock().unwrap().push(format!(
                        "thread {t} iter {i}: get_index_count rc={rc} out={count} msg={:?}",
                        unsafe { last_error() }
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
        !rejections.iter().any(|r| r.contains("rc=-7 ")),
        "no call may report GN_E_ILLEGAL_STATE: {:?}",
        rejections
    );
    assert!(
        rejections.is_empty(),
        "every concurrent call on one handle must succeed, got {} failure(s): {:?}",
        rejections.len(),
        &rejections[..rejections.len().min(5)]
    );
    assert_eq!(gn_bfile_dispose(h), GN_OK);
    let _ = std::fs::remove_file(&path);
}

/// `gn_bfile_dispose` while other threads are inside calls: the in-flight
/// calls keep the `BufferFile` alive through their cloned `Arc` (no
/// use-after-free, no panic), concurrent callers still queue instead of
/// rejecting each other (the old protocol answered `GN_E_ILLEGAL_STATE`),
/// and every later call reports `GN_E_BAD_HANDLE`.
#[test]
fn dispose_while_call_in_flight_is_safe() {
    let path = temp_path("disposeinflight");
    let h = create_file(&path);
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
        let mut count: i32 = 0;
        while !stop.load(Ordering::Relaxed) {
            let rc = gn_bfile_get_buffer_size(h, &mut bs);
            // GN_OK while the handle lives; GN_E_BAD_HANDLE / GN_E_CLOSED
            // once the dispose won.  Anything else is a defect: a panic
            // reports GN_E_INTERNAL, and the old moved-out-of-slot protocol
            // reported GN_E_ILLEGAL_STATE (-7) here.
            if rc != GN_OK && rc != GN_E_BAD_HANDLE && rc != GN_E_CLOSED {
                unexpected.lock().unwrap().push(format!(
                    "in-flight get_buffer_size rc={rc} msg={:?}",
                    unsafe { last_error() }
                ));
            }
            let rc = gn_bfile_get_index_count(h, &mut count);
            if rc != GN_OK && rc != GN_E_BAD_HANDLE && rc != GN_E_CLOSED {
                unexpected.lock().unwrap().push(format!(
                    "in-flight get_index_count rc={rc} msg={:?}",
                    unsafe { last_error() }
                ));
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

    // Let the workers get well into the call loop, then pull the handle out
    // from under them.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while completed.load(Ordering::Relaxed) < 10_000 && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(gn_bfile_dispose(h), GN_OK);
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
    assert_eq!(gn_bfile_get_buffer_size(h, &mut bs), GN_E_BAD_HANDLE);
    assert_eq!(gn_bfile_dispose(h), GN_OK, "dispose stays idempotent");
    let _ = std::fs::remove_file(&path);
}
