//! C ABI (`gn_bfile_*`) for the L0 buffer layer.
//!
//! Thin, panic-safe wrapper over [`BufferFile`].  Every export declared in
//! `include/ghidra_native_db.h` §1.3 / §1.3a lives here; the header is the
//! authority for signatures and semantics.
//!
//! ## Handle table
//!
//! `HANDLES` maps a slot index to `Slot { gen, file, closed }`.  A handle is an
//! opaque `u64` built as `(slot_index << 32) | generation`; `0` is never issued
//! (generations start at 1), so `GN_NULL_HANDLE` always reports
//! `GN_E_BAD_HANDLE`.  NOTE: the header's §0 comment says the opposite split
//! (low = index, high = generation); the split used here is the one frozen for
//! this slice by the caller of this module.  Both halves are opaque to C, so
//! only the Rust side is affected.
//!
//! ## Locking
//!
//! One handle may be called from several threads at once
//! (`docs/programdb/design/l0-abi-draft.md:227`): every slot stores an
//! `Arc<Mutex<BufferFile>>` and each call takes that per-handle lock, so
//! concurrent calls on one handle queue instead of failing.  Lock order is
//! fixed and never violated: global table mutex -> validate `gen` ->
//! `Arc::clone` -> release the table mutex -> per-handle mutex -> body.  The
//! table mutex is never held across a per-handle lock (nor re-taken while one is
//! held), so different handles do not serialize against each other and the two
//! locks cannot be taken in opposite orders.  See
//! `docs/programdb/design/l0-bfile-concurrency-rust.md`.
//!
//! ## Panic safety
//!
//! Every `extern "C"` body is wrapped in `catch_unwind`: a panic becomes
//! `GN_E_INTERNAL` (-101) with `gn_last_error() == "panic"`.

use std::collections::HashMap;
use std::ffi::CStr;
use std::os::raw::{c_char, c_void};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use crate::db::bfile::BufferFile;
use crate::db::gbf::GbfError;
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

/// Underlying I/O failure (`GbfError::Io`, `GbfError::Corrupt`).
const GN_E_IO: i32 = -1;
/// Read past the end / buffer index too large.
const GN_E_EOF: i32 = -2;
/// File was closed but the handle was not disposed.
const GN_E_CLOSED: i32 = -3;
/// Parameter name absent (§1.3 `get_param`).
const GN_E_NO_SUCH_ELEMENT: i32 = -5;
/// Cancelled through the `gn_monitor` callback.
const GN_E_CANCELLED: i32 = -6;
/// Unknown or already-disposed handle.
const GN_E_BAD_HANDLE: i32 = -100;

/// Run `$body` (an `i32`-returning block) under `catch_unwind`.
macro_rules! ffi_body {
    ($body:block) => {
        match catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(v) => v,
            Err(_) => {
                set_err("panic", GN_E_INTERNAL);
                GN_E_INTERNAL
            }
        }
    };
}

/// Record an illegal-argument error with `msg` and return `GN_E_ILLEGAL_ARG`.
fn illegal(msg: &str) -> i32 {
    set_err(msg, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

/// Translate a codec/IO error into the ABI error code, recording the exact
/// message first so `gn_last_error()` reports Java-parity text.
fn map_gbf(e: GbfError) -> i32 {
    let (code, msg) = match e {
        GbfError::Io(m) => (GN_E_IO, m),
        GbfError::Eof(m) => (GN_E_EOF, m),
        GbfError::IllegalArg(m) => (GN_E_ILLEGAL_ARG, m),
        // §0: there is deliberately no "corrupt" code — report GN_E_IO and
        // carry the Java message ("Corrupt file", "Unrecognized file format").
        GbfError::Corrupt(m) => (GN_E_IO, m),
        GbfError::Cancelled => (GN_E_CANCELLED, "cancelled".to_string()),
    };
    set_err(&msg, code);
    code
}

/// Read a required out-pointer witness; NULL -> `GN_E_ILLEGAL_ARG`.
fn require_out<T>(p: *mut T) -> Result<*mut T, i32> {
    if p.is_null() {
        Err(illegal("null out pointer"))
    } else {
        Ok(p)
    }
}

/// Decode a required UTF-8 C string path/name.
fn cpath(p: *const c_char) -> Result<String, i32> {
    if p.is_null() {
        return Err(illegal("null out pointer"));
    }
    // Safety: non-NULL, NUL-terminated, caller-owned (header §1.3).
    match unsafe { CStr::from_ptr(p) }.to_str() {
        Ok(s) => Ok(s.to_owned()),
        Err(_) => Err(illegal("Invalid UTF-8")),
    }
}

/* ------------------------------------------------------------------ *
 * Handle table
 * ------------------------------------------------------------------ */

/// One handle slot.
///
/// `file` is shared (`Arc`) with every in-flight call, so a call that is already
/// running keeps the `BufferFile` alive after `gn_bfile_dispose` removed the
/// slot; the `Mutex` inside is the per-handle call lock required by
/// `docs/programdb/design/l0-abi-draft.md:227` ("同一个句柄允许跨线程调用 …
/// Rust 内部对每个句柄加一把 Mutex").
struct Slot {
    gen: u32,
    file: Option<Arc<Mutex<BufferFile>>>,
    /// Set by `gn_bfile_close`: the file is closed but the slot stays so the
    /// handle keeps reporting `GN_E_CLOSED` until `gn_bfile_dispose`.
    closed: bool,
}

#[derive(Default)]
struct Table {
    next_index: u32,
    slots: HashMap<u32, Slot>,
}

static HANDLES: LazyLock<Mutex<Table>> = LazyLock::new(|| Mutex::new(Table::default()));

/// Lock the handle table, recovering from a poisoned mutex (a panic in one
/// call must not brick every other handle).
fn lock_handles() -> MutexGuard<'static, Table> {
    HANDLES.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lock one handle's buffer file, recovering from a poisoned mutex exactly like
/// [`lock_handles`], so a panicking call does not brick the handle.
fn lock_bf(cell: &Mutex<BufferFile>) -> MutexGuard<'_, BufferFile> {
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

/// `GN_E_CLOSED` with the message this module has always published for a closed
/// handle (the Java facade does not assert on the text).
fn closed() -> i32 {
    set_err("file is closed", GN_E_CLOSED);
    GN_E_CLOSED
}

/// `GN_E_BAD_HANDLE` with the exact Java-parity message.
fn bad_handle() -> i32 {
    set_err("bad handle", GN_E_BAD_HANDLE);
    GN_E_BAD_HANDLE
}

fn slot_index(h: u64) -> u32 {
    (h >> 32) as u32
}

fn handle_gen(h: u64) -> u32 {
    h as u32
}

fn encode(idx: u32, gen: u32) -> u64 {
    ((idx as u64) << 32) | gen as u64
}

/// Allocate a slot for `file` and return its handle.
fn insert_file(file: BufferFile) -> u64 {
    let mut table = lock_handles();
    let idx = table.next_index;
    table.next_index = table.next_index.wrapping_add(1);
    let gen = 1;
    table.slots.insert(
        idx,
        Slot {
            gen,
            file: Some(Arc::new(Mutex::new(file))),
            closed: false,
        },
    );
    encode(idx, gen)
}

/// Resolve `h` to its shared file cell.
///
/// Clones the `Arc` while the table lock is held and returns with the table lock
/// **released**, so the caller can take the per-handle lock without ever holding
/// both (see [`with_bf`]).
fn lookup_cell(h: u64) -> Result<Arc<Mutex<BufferFile>>, i32> {
    let table = lock_handles();
    match table.slots.get(&slot_index(h)) {
        Some(slot) if slot.gen == handle_gen(h) => match &slot.file {
            Some(cell) if !slot.closed => Ok(Arc::clone(cell)),
            _ => Err(closed()),
        },
        _ => Err(bad_handle()),
    }
}

/// Run `f` on the handle's file while holding only that handle's lock.
///
/// Lock order is fixed: the global table mutex is taken, the `Arc` is cloned, the
/// table mutex is dropped, and only then is the per-handle mutex taken.  The
/// table mutex is never held across a per-handle lock (nor re-taken while one is
/// held), so different handles do not serialize against each other and the two
/// locks cannot be taken in opposite orders.  Concurrent calls on the *same*
/// handle queue on its mutex, as `l0-abi-draft.md:227` requires.
fn with_bf<T>(h: u64, f: impl FnOnce(&mut BufferFile) -> Result<T, i32>) -> Result<T, i32> {
    let cell = lookup_cell(h)?;
    let mut file = lock_bf(&cell);
    f(&mut file)
}

/* ------------------------------------------------------------------ *
 * C structs
 * ------------------------------------------------------------------ */

/// Mirror of `gn_buf` (include/ghidra_native_db.h §1.2).  Layout:
/// id(0..4) empty(4) dirty(5) _pad(6..8) data(8..16) data_len(16..20).
#[repr(C)]
pub struct GnBuf {
    pub id: i32,
    pub empty: u8,
    pub dirty: u8,
    pub _pad: [u8; 2],
    pub data: *mut u8,
    pub data_len: u32,
}

/// Mirror of `gn_monitor` (§1.1).
#[repr(C)]
pub struct GnMonitor {
    pub is_cancelled: Option<unsafe extern "C" fn(*mut c_void) -> i32>,
    pub ctx: *mut c_void,
}

/// True when the monitor is present, has a callback, and reports cancellation.
///
/// # Safety
/// `mon`, when non-NULL, must point to a valid `gn_monitor` for this call.
pub(crate) unsafe fn monitor_cancelled(mon: *const GnMonitor) -> bool {
    if mon.is_null() {
        return false;
    }
    let m = &*mon;
    match m.is_cancelled {
        Some(f) => f(m.ctx) != 0,
        None => false,
    }
}

/* ------------------------------------------------------------------ *
 * Block I/O cores (shared by handle calls and peek/poke)
 * ------------------------------------------------------------------ */

/// Fill the caller's `gn_buf` from `index`.
///
/// # Safety
/// `inout` must be non-NULL and point to a writable `gn_buf` whose `data`
/// field is valid for `data_len` bytes when the block is non-empty.
unsafe fn buf_read(file: &mut BufferFile, index: i32, inout: *mut GnBuf) -> i32 {
    if inout.is_null() {
        return illegal("null out pointer");
    }
    let bs = file.buffer_size();
    // Always read into a native scratch buffer: the caller's `data` may be NULL
    // for an empty block, and an empty block is the "is this slot free?" probe.
    let mut scratch = vec![0u8; bs];
    match file.get_buffer(index, &mut scratch) {
        Ok(info) => {
            let b = &mut *inout;
            if info.empty {
                b.id = -1;
                b.empty = 1;
                b.dirty = 0;
                GN_OK
            } else if b.data.is_null() {
                illegal("null out pointer")
            } else if b.data_len as usize != bs {
                illegal("Bad buffer size")
            } else {
                std::ptr::copy_nonoverlapping(scratch.as_ptr(), b.data, bs);
                b.id = info.id;
                b.empty = 0;
                b.dirty = 0;
                GN_OK
            }
        }
        Err(e) => map_gbf(e),
    }
}

/// Write the caller's `gn_buf` at `index`.
///
/// # Safety
/// `input` must be non-NULL and point to a readable `gn_buf` whose `data`
/// field is valid for `data_len` bytes when the block is non-empty.
unsafe fn buf_write(file: &mut BufferFile, index: i32, input: *const GnBuf) -> i32 {
    if input.is_null() {
        return illegal("null out pointer");
    }
    let b = &*input;
    let bs = file.buffer_size();
    if b.empty != 0 {
        match file.put_buffer(index, b.id, true, None) {
            Ok(()) => GN_OK,
            Err(e) => map_gbf(e),
        }
    } else if b.data.is_null() {
        illegal("null out pointer")
    } else if b.data_len as usize != bs {
        illegal("Bad buffer size")
    } else {
        let data = std::slice::from_raw_parts(b.data as *const u8, bs);
        match file.put_buffer(index, b.id, false, Some(data)) {
            Ok(()) => GN_OK,
            Err(e) => map_gbf(e),
        }
    }
}

/* ------------------------------------------------------------------ *
 * §1.3 LocalBufferFile
 * ------------------------------------------------------------------ */

#[no_mangle]
pub extern "C" fn gn_bfile_create(
    path_utf8: *const c_char,
    buffer_size: i32,
    out: *mut u64,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        let path = match cpath(path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        match BufferFile::create(Path::new(&path), buffer_size) {
            Ok(file) => {
                unsafe { *out = insert_file(file) };
                GN_OK
            }
            Err(e) => map_gbf(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_open(path_utf8: *const c_char, read_only: u8, out: *mut u64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        let path = match cpath(path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        match BufferFile::open(Path::new(&path), read_only != 0) {
            Ok(file) => {
                unsafe { *out = insert_file(file) };
                GN_OK
            }
            Err(e) => map_gbf(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_close(f: u64) -> i32 {
    ffi_body!({
        // Mark the slot closed under the table lock, then close the file under
        // the per-handle lock: an in-flight call finishes first, and every later
        // call sees GN_E_CLOSED without touching a closed file.
        let cell = {
            let mut table = lock_handles();
            match table.slots.get_mut(&slot_index(f)) {
                Some(slot) if slot.gen == handle_gen(f) && !slot.closed => {
                    slot.closed = true;
                    slot.file.clone()
                }
                Some(slot) if slot.gen == handle_gen(f) => None,
                _ => return bad_handle(),
            }
        };
        match cell {
            Some(cell) => match lock_bf(&cell).close() {
                Ok(()) => GN_OK,
                Err(e) => map_gbf(e),
            },
            None => closed(),
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_dispose(f: u64) -> i32 {
    ffi_body!({
        // Take the slot out of the table first: later calls with this handle see
        // GN_E_BAD_HANDLE, while an in-flight call keeps its cloned `Arc` — and
        // therefore the `BufferFile` — alive until it returns.  Idempotent
        // (§1.3, §0 "Ownership"): an unknown handle is already gone.
        let cell = {
            let mut table = lock_handles();
            let idx = slot_index(f);
            let ours = matches!(table.slots.get(&idx), Some(slot) if slot.gen == handle_gen(f));
            if ours {
                table.slots.remove(&idx).and_then(|slot| slot.file)
            } else {
                None
            }
        };
        // Finish outside the table lock: when no call is in flight this is the
        // last reference, so the `BufferFile` is dropped here (never while the
        // table lock is held).
        drop(cell);
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_path(f: u64, path_utf8: *const c_char) -> i32 {
    ffi_body!({
        let path = match cpath(path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        match with_bf(f, |file| file.set_path(Path::new(&path)).map_err(map_gbf)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_delete(f: u64, out_ok: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_ok) {
            return c;
        }
        match with_bf(f, |file| file.delete().map(|b| b as u8).map_err(map_gbf)) {
            Ok(v) => {
                unsafe { *out_ok = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_is_read_only(f: u64, out: *mut u8) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bf(f, |file| Ok(file.is_read_only() as u8)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_read_only(f: u64, read_only: u8, out_changed: *mut u8) -> i32 {
    ffi_body!({
        match with_bf(f, |file| {
            file.set_read_only(read_only != 0).map_err(map_gbf)
        }) {
            Ok(changed) => {
                // §1.3: out_changed is optional.
                if !out_changed.is_null() {
                    unsafe { *out_changed = changed as u8 };
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_buffer_size(f: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bf(f, |file| Ok(file.buffer_size() as i32)) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_index_count(f: u64, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bf(f, |file| Ok(file.index_count())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_file_id(f: u64, out: *mut i64) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bf(f, |file| Ok(file.file_id())) {
            Ok(v) => {
                unsafe { *out = v };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_file_id(f: u64, file_id: i64) -> i32 {
    ffi_body!({
        match with_bf(f, |file| {
            file.set_file_id(file_id);
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_buffer_count(f: u64, count: i32) -> i32 {
    ffi_body!({
        match with_bf(f, |file| file.set_buffer_count(count).map_err(map_gbf)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get(f: u64, index: i32, inout: *mut GnBuf) -> i32 {
    ffi_body!({
        if inout.is_null() {
            return illegal("null out pointer");
        }
        match with_bf(f, |file| Ok(unsafe { buf_read(file, index, inout) })) {
            Ok(code) => code,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_put(f: u64, index: i32, input: *const GnBuf) -> i32 {
    ffi_body!({
        if input.is_null() {
            return illegal("null out pointer");
        }
        match with_bf(f, |file| Ok(unsafe { buf_write(file, index, input) })) {
            Ok(code) => code,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_free_indexes(
    f: u64,
    buf: *mut i32,
    cap: u32,
    out_len: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_len) {
            return c;
        }
        match with_bf(f, |file| Ok(file.get_free_indexes().to_vec())) {
            Ok(indexes) => {
                let len = indexes.len() as u32;
                unsafe { *out_len = len };
                // Two-phase (§1.3): NULL buf or too-small cap is the
                // "ask for the length" call and still succeeds.
                if buf.is_null() || cap < len {
                    return GN_OK;
                }
                if len > 0 {
                    unsafe { std::ptr::copy_nonoverlapping(indexes.as_ptr(), buf, len as usize) };
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_free_indexes(f: u64, idx: *const i32, len: u32) -> i32 {
    ffi_body!({
        if idx.is_null() && len > 0 {
            return illegal("null out pointer");
        }
        let values: Vec<i32> = if len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(idx, len as usize) }.to_vec()
        };
        match with_bf(f, |file| file.set_free_indexes(&values).map_err(map_gbf)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_put_free_block(f: u64, index: i32, next_index: i32) -> i32 {
    ffi_body!({
        match with_bf(f, |file| {
            file.put_free_block(index, next_index).map_err(map_gbf)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_truncate(f: u64, index_count: i32) -> i32 {
    ffi_body!({
        match with_bf(f, |file| file.truncate(index_count).map_err(map_gbf)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_param(f: u64, name_utf8: *const c_char, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        let name = match cpath(name_utf8) {
            Ok(n) => n,
            Err(c) => return c,
        };
        match with_bf(f, |file| Ok(file.get_param(&name))) {
            Ok(Some(v)) => {
                unsafe { *out = v };
                GN_OK
            }
            Ok(None) => {
                set_err("No such element", GN_E_NO_SUCH_ELEMENT);
                GN_E_NO_SUCH_ELEMENT
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_param(f: u64, name_utf8: *const c_char, value: i32) -> i32 {
    ffi_body!({
        let name = match cpath(name_utf8) {
            Ok(n) => n,
            Err(c) => return c,
        };
        match with_bf(f, |file| file.set_param(&name, value).map_err(map_gbf)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_clear_params(f: u64) -> i32 {
    ffi_body!({
        match with_bf(f, |file| {
            file.clear_params();
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_get_param_names(
    f: u64,
    buf: *mut c_char,
    cap: u32,
    out_bytes: *mut u32,
    out_count: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_bytes) {
            return c;
        }
        if let Err(c) = require_out(out_count) {
            return c;
        }
        match with_bf(f, |file| Ok(file.param_names())) {
            Ok(names) => {
                let total: usize = names.iter().map(|n| n.len() + 1).sum();
                unsafe {
                    *out_bytes = total as u32;
                    *out_count = names.len() as u32;
                }
                if buf.is_null() || (cap as usize) < total {
                    return GN_OK; // ask-for-the-length call
                }
                let mut off = 0usize;
                for name in &names {
                    let bytes = name.as_bytes();
                    unsafe {
                        std::ptr::copy_nonoverlapping(
                            bytes.as_ptr(),
                            buf.add(off) as *mut u8,
                            bytes.len(),
                        );
                        *buf.add(off + bytes.len()) = 0;
                    }
                    off += bytes.len() + 1;
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_set_param_order(f: u64, names: *const c_char, count: u32) -> i32 {
    ffi_body!({
        if names.is_null() && count > 0 {
            return illegal("null out pointer");
        }
        let mut ordered: Vec<String> = Vec::with_capacity(count as usize);
        let mut p = names;
        for _ in 0..count {
            // Safety: `names` is `count` consecutive NUL-terminated blobs (§1.3a).
            let raw = unsafe { CStr::from_ptr(p) };
            match raw.to_str() {
                Ok(s) => ordered.push(s.to_owned()),
                Err(_) => return illegal("Invalid UTF-8"),
            }
            p = unsafe { p.add(raw.to_bytes_with_nul().len()) };
        }
        match with_bf(f, |file| {
            file.set_param_order(ordered.clone());
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_clone(
    f: u64,
    dest_path_utf8: *const c_char,
    mon: *const GnMonitor,
) -> i32 {
    ffi_body!({
        let dest = match cpath(dest_path_utf8) {
            Ok(d) => d,
            Err(c) => return c,
        };
        // Cancellation is checked once before and once after the copy (§1.3).
        if unsafe { monitor_cancelled(mon) } {
            set_err("cancelled", GN_E_CANCELLED);
            return GN_E_CANCELLED;
        }
        let copied = with_bf(f, |file| file.clone_to(Path::new(&dest)).map_err(map_gbf));
        match copied {
            Ok(()) => {}
            Err(c) => return c,
        }
        if unsafe { monitor_cancelled(mon) } {
            set_err("cancelled", GN_E_CANCELLED);
            return GN_E_CANCELLED;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_peek(path_utf8: *const c_char, index: i32, inout: *mut GnBuf) -> i32 {
    ffi_body!({
        if inout.is_null() {
            return illegal("null out pointer");
        }
        let path = match cpath(path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        // peek must work on a non-writable file: always open read-only.
        match BufferFile::open(Path::new(&path), true) {
            Ok(mut file) => {
                let code = unsafe { buf_read(&mut file, index, inout) };
                let _ = file.close();
                code
            }
            Err(e) => map_gbf(e),
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_bfile_poke(path_utf8: *const c_char, index: i32, input: *const GnBuf) -> i32 {
    ffi_body!({
        if input.is_null() {
            return illegal("null out pointer");
        }
        let path = match cpath(path_utf8) {
            Ok(p) => p,
            Err(c) => return c,
        };
        match BufferFile::open(Path::new(&path), false) {
            Ok(mut file) => {
                let code = unsafe { buf_write(&mut file, index, input) };
                let _ = file.close();
                code
            }
            Err(e) => map_gbf(e),
        }
    })
}

/* ------------------------------------------------------------------ *
 * Tests
 * ------------------------------------------------------------------ */

#[cfg(test)]
mod tests;
