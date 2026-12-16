//! `gn_bmgr_*` C ABI — L0 step 4, stage S1.
//!
//! Thin shims over the native kernel in [`super::bmgr`].  The handle discipline,
//! the `ffi_body!` guard and the out-pointer checks are copied verbatim from
//! [`super::ffi_bfile`] (recon §6.1): handles are `(slot << 32) | generation`,
//! every call runs under `catch_unwind`, and the exact Java message text is
//! published through `gn_last_error()`.
//!
//! Unlike `ffi_bfile`, one handle may be called from several threads at once
//! (`docs/programdb/design/l0-abi-draft.md:227`): every slot stores an
//! `Arc<Mutex<Bm>>` and each call takes that per-handle lock, so concurrent
//! calls queue instead of failing with `GN_E_ILLEGAL_STATE`.
//!
//! The export list is exactly the draft in `docs/programdb/design/
//! l0-buffermgr-recon.md` §6.1 — same names, same parameter order.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::bmgr::{cleanup_old_cache_files, Bm, BmError, BmErrorKind};
use super::ffi_bfile::{monitor_cancelled, GnBuf, GnMonitor};
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

/// Underlying I/O failure.
pub(crate) const GN_E_IO: i32 = -1;
/// Cancelled through the `gn_monitor` callback (S3).
const GN_E_CANCELLED: i32 = -6;
/// Handle was closed but not disposed.
pub(crate) const GN_E_CLOSED: i32 = -3;
/// Handle is currently owned by another in-flight call, or the manager is in a
/// state the ABI forbids.
pub(crate) const GN_E_ILLEGAL_STATE: i32 = -7;
/// Unknown or already-disposed handle.
pub(crate) const GN_E_BAD_HANDLE: i32 = -100;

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

// Shared with `ffi_chained` so the `gn_chained_*` family runs under the same
// panic guard instead of a second copy of it.
pub(crate) use ffi_body;

/// Record an illegal-argument error with `msg` and return `GN_E_ILLEGAL_ARG`.
pub(crate) fn illegal(msg: &str) -> i32 {
    set_err(msg, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

/// Translate a kernel error into the ABI error code, publishing the Java-parity
/// message first (recon §3.5).
pub(crate) fn map_bm(e: BmError) -> i32 {
    let code = match e.kind() {
        BmErrorKind::Io => GN_E_IO,
        BmErrorKind::IllegalArg => GN_E_ILLEGAL_ARG,
        BmErrorKind::IllegalState => GN_E_ILLEGAL_STATE,
        BmErrorKind::Closed => GN_E_CLOSED,
        // UnsupportedOperationException maps to GN_E_ILLEGAL_STATE (§3.5).
        BmErrorKind::Unsupported => GN_E_ILLEGAL_STATE,
        // CancelledException maps to GN_E_CANCELLED (§3.5, S3).
        BmErrorKind::Cancelled => GN_E_CANCELLED,
    };
    set_err(e.message(), code);
    code
}

/// Read a required out-pointer witness; NULL -> `GN_E_ILLEGAL_ARG`.
pub(crate) fn require_out<T>(p: *mut T) -> Result<*mut T, i32> {
    if p.is_null() {
        Err(illegal("null out pointer"))
    } else {
        Ok(p)
    }
}

/// Decode an optional UTF-8 C string (NULL -> `None`).
fn cpath_opt(p: *const c_char) -> Result<Option<String>, i32> {
    if p.is_null() {
        return Ok(None);
    }
    // Safety: non-NULL, NUL-terminated, caller-owned.
    match unsafe { CStr::from_ptr(p) }.to_str() {
        Ok(s) => Ok(Some(s.to_owned())),
        Err(_) => Err(illegal("Invalid UTF-8")),
    }
}

/* ------------------------------------------------------------------ *
 * Handle table (same shape as ffi_bfile)
 * ------------------------------------------------------------------ */

/// One handle slot.
///
/// `bm` is shared (`Arc`) with every in-flight call, so a call that is already
/// running keeps the manager alive after `gn_bmgr_dispose` took the slot's
/// reference; the `Mutex` inside is the per-handle call lock required by
/// `docs/programdb/design/l0-abi-draft.md:227` ("同一个句柄允许跨线程调用 …
/// Rust 内部对每个句柄加一把 Mutex").
struct Slot {
    gen: u32,
    bm: Option<Arc<Mutex<Bm>>>,
    /// Set by `gn_bmgr_close`: the manager is disposed but the slot stays so the
    /// handle keeps reporting `GN_E_CLOSED` until `gn_bmgr_dispose`.
    closed: bool,
}

#[derive(Default)]
struct Table {
    next_index: u32,
    /// Indexed by [`slot_index`].  Indexes are handed out monotonically and are
    /// never reused; a disposed slot stays behind as a tombstone (`bm == None`)
    /// so this `Vec` keeps the index -> slot mapping stable and a stale handle
    /// keeps reporting `GN_E_BAD_HANDLE`.
    slots: Vec<Slot>,
}

/// The handle table — read-mostly, so lookups take it **shared**.
///
/// Every downcall performs exactly one lookup while the table is only mutated by
/// `gn_bmgr_open` / `gn_bmgr_close` / `gn_bmgr_dispose`.  A plain `Mutex` made
/// all ~5.7 M lookups per headless analysis — from 4+ analysis threads — queue
/// on the same lock; with an `RwLock` the lookup path only takes the shared side
/// (several threads may hold it at once) and the exclusive side still orders
/// insert/close/dispose against every running lookup.
static HANDLES: LazyLock<RwLock<Table>> = LazyLock::new(|| RwLock::new(Table::default()));

/// Take the handle table shared (lookup path), recovering from a poisoned lock.
fn read_handles() -> RwLockReadGuard<'static, Table> {
    HANDLES.read().unwrap_or_else(|e| e.into_inner())
}

/// Take the handle table exclusively (insert / close / dispose), recovering from
/// a poisoned lock.
fn write_handles() -> RwLockWriteGuard<'static, Table> {
    HANDLES.write().unwrap_or_else(|e| e.into_inner())
}

/// Lock one handle's manager, recovering from a poisoned mutex exactly like
/// [`read_handles`], so a panicking call does not brick the handle.
pub(crate) fn lock_bm(cell: &Mutex<Bm>) -> MutexGuard<'_, Bm> {
    cell.lock().unwrap_or_else(|e| e.into_inner())
}

/// `GN_E_CLOSED` with the exact Java-parity message.
fn closed() -> i32 {
    set_err("buffer manager is closed", GN_E_CLOSED);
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

/// Insert a manager and return its opaque handle.
fn insert_bm(bm: Bm) -> u64 {
    let mut table = write_handles();
    let idx = table.next_index;
    table.next_index = table.next_index.wrapping_add(1);
    let gen = 1;
    let slot = Slot {
        gen,
        bm: Some(Arc::new(Mutex::new(bm))),
        closed: false,
    };
    let at = idx as usize;
    if at < table.slots.len() {
        // Only reachable if `next_index` wrapped a u32; keep the slot aligned.
        table.slots[at] = slot;
    } else {
        debug_assert_eq!(at, table.slots.len(), "handle table index out of sync");
        table.slots.push(slot);
    }
    encode(idx, gen)
}

/// Resolve `h` to its shared manager cell.
///
/// Clones the `Arc` while the table's **shared** lock is held and returns with
/// that lock released, so the caller can take the per-handle mutex without ever
/// holding both (see [`with_bm`]).  The generation check and the closed/disposed
/// state are validated under that lock: an unknown index or a stale generation
/// is `GN_E_BAD_HANDLE`, a closed manager is `GN_E_CLOSED`, and a disposed one
/// (tombstone) is `GN_E_BAD_HANDLE` again.
pub(crate) fn lookup_cell(h: u64) -> Result<Arc<Mutex<Bm>>, i32> {
    let table = read_handles();
    match table.slots.get(slot_index(h) as usize) {
        Some(slot) if slot.gen == handle_gen(h) => match &slot.bm {
            Some(cell) if !slot.closed => Ok(Arc::clone(cell)),
            // Closed, not yet disposed: the handle is still known to the table.
            Some(_) => Err(closed()),
            // Disposed tombstone: the handle is gone.
            None => Err(bad_handle()),
        },
        // Slot never allocated (or `Vec` not grown that far) / generation stale.
        _ => Err(bad_handle()),
    }
}

/// Run `f` on the handle's manager while holding only that handle's lock.
///
/// Lock order is fixed: the handle table is taken shared, the generation and
/// closed state are checked, the `Arc` is cloned, the table lock is released,
/// and only then is the per-handle mutex taken.  The table lock is never held
/// across a per-handle lock (nor re-taken while one is held), so different
/// handles do not serialize against each other and the two locks cannot be taken
/// in opposite orders.  Concurrent calls on the *same* handle still queue on its
/// mutex, as `l0-abi-draft.md:227` requires (gate G8).
pub(crate) fn with_bm<T>(h: u64, f: impl FnOnce(&mut Bm) -> Result<T, i32>) -> Result<T, i32> {
    let cell = lookup_cell(h)?;
    let mut bm = lock_bm(&cell);
    if bm.is_disposed() {
        // `gn_bmgr_close` won the handle lock while this call was queued behind
        // it: report what a later call on the closed handle reports.
        return Err(closed());
    }
    f(&mut bm)
}

mod lifecycle;
mod state;
mod buffers;
mod checkpoint;
mod txn;
mod diagnostics;
mod save;

pub use lifecycle::*;
pub use state::*;
pub use buffers::*;
pub use checkpoint::*;
pub use txn::*;
pub use diagnostics::*;
pub use save::*;

#[cfg(test)]
mod tests;
