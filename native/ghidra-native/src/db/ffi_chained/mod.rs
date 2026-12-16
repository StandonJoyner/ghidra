//! `gn_chained_*` C ABI — C1 / M1 kernel half.
//!
//! Thin shims over [`super::chained`] (plan: `docs/programdb/rust-core-c1-chained-buffer-plan.md`
//! §4) so `db.ChainedBuffer` can become a proxy over the native kernel without
//! the Java side ever touching a page.
//!
//! Shape is copied from [`super::ffi_bmgr`]: `ffi_body!` guards every call,
//! out-pointers are witnessed with `require_out`, the manager is reached through
//! `with_bm`, and every kernel error is published through `map_bm`, so the codes
//! and the message text follow the same table as the `gn_bmgr_*` family
//! (`docs/programdb/rust-core-boundary-contract.md` §3.2). The one difference is
//! the key: a chained buffer is addressed by the `i32` id of its **first node** —
//! exactly the id the Java shell keeps in `ChainedBuffer.firstBufferId` — and the
//! open handles live in the manager ([`Bm::chained_register`]) rather than in the
//! FFI handle table, so a handle can never outlive the state it walks.
//!
//! Two kernel-side rules carry the Java `ChainedBuffer` object model:
//!
//! * open is re-entrant — `gn_chained_open` on an id that already has a handle
//!   adds an owner instead of failing, because Java lets several objects share
//!   one `firstBufferId`;
//! * a handle whose cached id tables may no longer be current (undo, redo,
//!   recovery import, `delete_buffer` on the chain's first node) is refused with
//!   `GN_E_ILLEGAL_STATE` / `Chained buffer handle expired: <id>` and dropped, so
//!   the caller reopens instead of reading freed nodes.
//!
//! Deliberately absent in M1: `setSize` / `split` / `append` need new layout code
//! in the kernel (plan §2), and `length` / `getId` are answered from the handle
//! without touching a page.
//!
//! Writes go through [`ChainedBuffer::put`] → `Bm::release_buffer(dirty)`, so they
//! land on the checkpoint ledger exactly like the Java `deleteBuffer` /
//! `releaseBuffer` loop they replace (contract §9): nothing here bypasses the
//! manager.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use super::bmgr::BmError;
use super::chained::ChainedBuffer;
use super::ffi_bmgr::{ffi_body, illegal, map_bm, require_out, with_bm};
// `ffi_body!` expands to `catch_unwind` / `AssertUnwindSafe` / `set_err` /
// `GN_E_INTERNAL` at the *call* site (macro bodies are resolved where they
// expand), so this module has to name them itself.
use crate::{set_err, GN_E_INTERNAL, GN_OK};

/* ------------------------------------------------------------------ *
 * Lifecycle
 * ------------------------------------------------------------------ */

/// Create a chain of `size` bytes and register a handle for it.
///
/// `out_id` receives the id of the first node (Java `ChainedBuffer.getId()`).
/// The layout is Java's: one non-indexed data node while `size` fits in a page,
/// otherwise an eagerly allocated index chain whose data nodes are allocated
/// zero-filled on first write. An invalid `size` is `GN_E_ILLEGAL_ARG` with the
/// exact Java text (`Zero length buffer not permitted` / `Maximum bufer size is
/// …`), and nothing is allocated or left locked.
#[no_mangle]
pub extern "C" fn gn_chained_create(bm: u64, size: i32, out_id: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_id) {
            return c;
        }
        match with_bm(bm, |m| {
            let chained = ChainedBuffer::new(size, m).map_err(map_bm)?;
            m.chained_register(chained).map_err(map_bm)
        }) {
            Ok(id) => {
                unsafe { *out_id = id };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Open a chain and register a handle for it.
///
/// `buffer_id` is the id of the chain's first node. Open is **re-entrant**, the
/// way Java is: nothing stops two `ChainedBuffer` objects from being built over
/// one id (an editor and a walker, say), and both must keep working. Opening an
/// id that already has a live handle adds an owner (`+1` refcount) and returns
/// `GN_OK` without re-reading the pages; both owners then share one id table,
/// which is exactly why neither can diverge from the other. The handle goes away
/// when the last owner calls [`gn_chained_close`].
///
/// A node that is not a chained-buffer first node, a corrupt chain, or a freed id
/// is `GN_E_IO` with Java's `Invalid Buffer` (or the manager's `Invalid buffer:
/// <id>`); every page the walk touched is released either way. An expired handle
/// (see `Chained buffer handle expired`) is dropped and the chain is re-read from
/// the pages, so reopening after an undo/redo is the supported recovery.
#[no_mangle]
pub extern "C" fn gn_chained_open(bm: u64, buffer_id: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            if m.chained_ref(buffer_id) {
                return Ok(());
            }
            let chained = ChainedBuffer::open(m, buffer_id).map_err(map_bm)?;
            m.chained_register(chained).map(|_| ()).map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Drop one owner of the handle for `buffer_id`; the last one removes it.
///
/// The chain itself is untouched, so the id can be opened again (that is the
/// `close → reopen` path the Java proxy uses for `dispose`). Idempotent: closing
/// a handle that is not open, or closing it one time too many, is not an error.
#[no_mangle]
pub extern "C" fn gn_chained_close(bm: u64, buffer_id: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.chained_close(buffer_id);
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Delete the whole chain (Java `ChainedBuffer.delete()`) and drop its handle.
///
/// Every data node and then every index node goes through `Bm::delete_buffer`, so
/// the deletion is on the checkpoint ledger like the Java `deleteBuffer` loop.
/// The handle must be open (`GN_E_ILLEGAL_STATE` otherwise); on failure the chain
/// is partly deleted and the handle stays registered so the caller can retry,
/// exactly like the Java object that keeps its id while its `delete()` throws.
///
/// Delete wins over the other owners: the handle is dropped even when more than
/// one `gn_chained_open` is outstanding, because Java's `delete()` destroys the
/// chain for everybody and the remaining owners must not keep addressing a chain
/// that no longer exists. They get `Chained buffer not open: <id>` on their next
/// call (reopening fails on the freed first node), which is a state error the
/// shell can act on rather than a silent read of stale pages.
#[no_mangle]
pub extern "C" fn gn_chained_delete(bm: u64, buffer_id: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| m.chained_delete(buffer_id).map_err(map_bm)) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/* ------------------------------------------------------------------ *
 * Reads and writes
 * ------------------------------------------------------------------ */

/// `ChainedBuffer.length()` — answered from the handle, no page I/O.
///
/// The size is cached at open time, so this only reports it while the handle is
/// still valid: an expired handle (undo/redo/recovery/external node delete) is
/// `GN_E_ILLEGAL_STATE` with `Chained buffer handle expired: <id>` and is dropped,
/// instead of answering with the old length.
#[no_mangle]
pub extern "C" fn gn_chained_length(bm: u64, buffer_id: i32, out_len: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_len) {
            return c;
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |_, chained| Ok(chained.length()))
                .map_err(map_bm)
        }) {
            Ok(len) => {
                unsafe { *out_len = len };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Read `len` bytes at `offset` into `dst`.
///
/// The range is validated inside the handle *before* `dst` is turned into a
/// slice, so an out-of-range request neither touches caller memory nor locks a
/// page; a zero-length request dereferences nothing, so `dst` may be NULL.
#[no_mangle]
pub extern "C" fn gn_chained_get(
    bm: u64,
    buffer_id: i32,
    offset: i32,
    dst: *mut u8,
    len: i32,
) -> i32 {
    ffi_body!({
        if len < 0 {
            return illegal("ChainedBuffer offset out of bounds");
        }
        if len > 0 && dst.is_null() {
            return illegal("null out pointer");
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |m, chained| {
                chained.check_range(offset, len)?;
                // Safety: `dst` was checked non-NULL and the range was checked
                // against the chain, so the caller promised `len` writable bytes.
                // A zero-length request never dereferences the pointer, and
                // `from_raw_parts_mut` would still demand a non-NULL one, so an
                // empty target is used instead.
                let out: &mut [u8] = if len == 0 {
                    &mut []
                } else {
                    unsafe { slice::from_raw_parts_mut(dst, len as usize) }
                };
                chained.get_into(m, offset, out)
            })
            .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Write `len` bytes at `offset` from `src`, allocating data nodes on first
/// touch (the Java `put` path). Same validation order as [`gn_chained_get`].
#[no_mangle]
pub extern "C" fn gn_chained_put(
    bm: u64,
    buffer_id: i32,
    offset: i32,
    src: *const u8,
    len: i32,
) -> i32 {
    ffi_body!({
        if len < 0 {
            return illegal("ChainedBuffer offset out of bounds");
        }
        if len > 0 && src.is_null() {
            return illegal("null input buffer");
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |m, chained| {
                chained.check_range(offset, len)?;
                // Safety: `src` was checked non-NULL and the range was checked
                // against the chain, so the caller promised `len` readable bytes.
                // Zero length never reads, so no slice is formed at all.
                let data: &[u8] = if len == 0 {
                    &[]
                } else {
                    unsafe { slice::from_raw_parts(src, len as usize) }
                };
                chained.put(m, offset, data)
            })
            .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// `ChainedBuffer.getByte(offset)`, returned through `out_byte`.
#[no_mangle]
pub extern "C" fn gn_chained_get_byte(
    bm: u64,
    buffer_id: i32,
    offset: i32,
    out_byte: *mut u8,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_byte) {
            return c;
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |m, chained| chained.get_byte(m, offset))
                .map_err(map_bm)
        }) {
            Ok(byte) => {
                unsafe { *out_byte = byte };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// `ChainedBuffer.putByte(offset, value)`.
#[no_mangle]
pub extern "C" fn gn_chained_put_byte(bm: u64, buffer_id: i32, offset: i32, value: u8) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |m, chained| chained.put_byte(m, offset, value))
                .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Read `len` bytes at `offset` straight into the zero-copy plane of page
/// `dst_plane_id` (C1 §3 `gn_chained_get_into`).
///
/// The destination must be a page the caller already holds as a view
/// (`gn_bmgr_pin_buffer` / `gn_bmgr_create_buffer_view`); `dst_offset` is where
/// inside that page the bytes land. The plane is moved out of `views` for the
/// duration and put back on every path, so the pointer the caller was given stays
/// valid and the page stays locked and dirty; nothing here releases it — the
/// caller still owns `gn_bmgr_unpin_buffer(dirty)` — so a write that lands
/// through this entry is checkpointed exactly like one that went through
/// [`gn_chained_put`].
///
/// A destination range outside the page is `GN_E_ILLEGAL_ARG` (`Bad buffer
/// size`), a page that is not currently handed out as a view is
/// `GN_E_ILLEGAL_STATE` (`Invalid buffer: <id>`); both leave the view, the handle
/// and the lock count untouched.
#[no_mangle]
pub extern "C" fn gn_chained_get_into(
    bm: u64,
    buffer_id: i32,
    offset: i32,
    dst_plane_id: i32,
    dst_offset: i32,
    len: i32,
) -> i32 {
    ffi_body!({
        if len < 0 {
            return illegal("ChainedBuffer offset out of bounds");
        }
        match with_bm(bm, |m| {
            m.chained_get_into(buffer_id, offset, dst_plane_id, dst_offset, len)
                .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/* ------------------------------------------------------------------ *
 * Structural operations (C1 M2)
 * ------------------------------------------------------------------ */

/// `ChainedBuffer.setSize` — grow or shrink the chain in place.
///
/// The kernel owns the id tables, so the handle stays open across the change and
/// no page is re-read: the shell only refreshes its mirror afterwards. Argument
/// errors (`Zero length buffer not permitted`, out-of-range size) are
/// `GN_E_ILLEGAL_ARG`; a missing or expired handle stays `GN_E_ILLEGAL_STATE`;
/// a damaged layout is `GN_E_IO` with `Invalid Buffer`.
#[no_mangle]
pub extern "C" fn gn_chained_set_size(
    bm: u64,
    buffer_id: i32,
    new_size: i32,
    preserve_data: i32,
) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |m, chained| {
                chained.set_size(m, new_size, preserve_data != 0)
            })
            .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// `ChainedBuffer.split` — the tail becomes a new chain, registered for the
/// caller with one reference (the shell attaches its new object to it).
#[no_mangle]
pub extern "C" fn gn_chained_split(bm: u64, buffer_id: i32, offset: i32, out_id: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_id) {
            return c;
        }
        match with_bm(bm, |m| {
            let tail = m
                .with_chained(buffer_id, |m, chained| chained.split(m, offset))
                .map_err(map_bm)?;
            m.chained_register(tail).map_err(map_bm)
        }) {
            Ok(id) => {
                unsafe { *out_id = id };
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// `ChainedBuffer.append` — move the source chain's bytes into `buffer_id`.
///
/// The source is opened by its first buffer id, which is what the shell keeps
/// when the source object runs the Java implementation; afterwards its nodes are
/// freed and its handle is marked expired, matching the Java object that ends up
/// with `firstBufferId == -1` and null tables.
#[no_mangle]
pub extern "C" fn gn_chained_append(bm: u64, buffer_id: i32, src_id: i32) -> i32 {
    ffi_body!({
        match with_bm(bm, |m| {
            let mut other = ChainedBuffer::open(m, src_id).map_err(map_bm)?;
            m.with_chained(buffer_id, |m, chained| chained.append(m, &mut other))
                .map_err(map_bm)?;
            m.chained_absorb(src_id);
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/// Report the chain layout: `size, data_space, data_base_offset, data_count,
/// index_count, indexes_per_buffer` as six `i32` fields.
///
/// This is how the shell keeps its id-table mirror truthful without re-reading
/// the pages (the `reloadNativeIdTables` path this milestone removes).
#[no_mangle]
pub extern "C" fn gn_chained_shape(bm: u64, buffer_id: i32, out: *mut i32) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out) {
            return c;
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |_, chained| Ok(chained.shape()))
                .map_err(map_bm)
        }) {
            Ok(shape) => {
                let fields = [
                    shape.size,
                    shape.data_space,
                    shape.data_base_offset,
                    shape.data_count,
                    shape.index_count,
                    shape.indexes_per_buffer,
                ];
                unsafe {
                    for (index, value) in fields.iter().enumerate() {
                        *out.add(index) = *value;
                    }
                }
                GN_OK
            }
            Err(c) => c,
        }
    })
}

/// Copy the data-node ids followed by the index-node ids into `dst`
/// (`cap` slots), reporting the total in `out_len`.
///
/// The total is always reported, so a caller with a short buffer learns the
/// required capacity instead of truncating a table.
#[no_mangle]
pub extern "C" fn gn_chained_tables(
    bm: u64,
    buffer_id: i32,
    dst: *mut i32,
    cap: i32,
    out_len: *mut i32,
) -> i32 {
    ffi_body!({
        if let Err(c) = require_out(out_len) {
            return c;
        }
        if cap < 0 {
            return illegal("ChainedBuffer table capacity is invalid");
        }
        match with_bm(bm, |m| {
            m.with_chained(buffer_id, |_, chained| {
                let data = chained.data_table();
                let indexes = chained.index_table();
                let total = data.len() + indexes.len();
                unsafe { *out_len = total as i32 };
                if (cap as usize) < total {
                    return Err(BmError::illegal_arg(
                        "ChainedBuffer table capacity is too small",
                    ));
                }
                if total > 0 && dst.is_null() {
                    return Err(BmError::illegal_arg("null out pointer"));
                }
                unsafe {
                    for (index, id) in data.iter().chain(indexes.iter()).enumerate() {
                        *dst.add(index) = *id;
                    }
                }
                Ok(())
            })
            .map_err(map_bm)
        }) {
            Ok(()) => GN_OK,
            Err(c) => c,
        }
    })
}

/* ------------------------------------------------------------------ *
 * Tests
 * ------------------------------------------------------------------ */

#[cfg(test)]
mod tests;
