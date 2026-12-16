//! `gn_recovery_*` C ABI for L1 B2 recovery snapshots.
//!
//! Handles, errors, panic guards and two-phase outputs follow `ffi_changemap`.
//! `gn_recovery_apply` is the only two-handle operation: it always locks the
//! recovery handle first and the Bm handle second. No path acquires them in the
//! reverse order.

use std::ffi::{c_char, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use super::bmgr::BmError;
use super::ffi_bfile::{monitor_cancelled, GnMonitor};
use super::gbf::GbfError;
use super::recovery::RecoveryFile;
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

const GN_E_IO: i32 = -1;
const GN_E_EOF: i32 = -2;
const GN_E_CLOSED: i32 = -3;
const GN_E_NO_SUCH_ELEMENT: i32 = -5;
const GN_E_CANCELLED: i32 = -6;
const GN_E_BAD_HANDLE: i32 = -100;
const BAD_MAP: &str = "Recovery file is corrupt - bad buffer map";

macro_rules! ffi_body {
    ($body:block) => {
        match catch_unwind(AssertUnwindSafe(|| $body)) {
            Ok(value) => value,
            Err(_) => {
                set_err("panic", GN_E_INTERNAL);
                GN_E_INTERNAL
            }
        }
    };
}

fn illegal(message: &str) -> i32 {
    set_err(message, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

fn require_out<T>(pointer: *mut T) -> Result<*mut T, i32> {
    if pointer.is_null() {
        Err(illegal("null out pointer"))
    } else {
        Ok(pointer)
    }
}

fn cpath(pointer: *const c_char) -> Result<String, i32> {
    if pointer.is_null() {
        return Err(illegal("null path"));
    }
    match unsafe { CStr::from_ptr(pointer) }.to_str() {
        Ok(path) => Ok(path.to_owned()),
        Err(_) => Err(illegal("Invalid UTF-8")),
    }
}

fn map_recovery(error: GbfError) -> i32 {
    let code = match error {
        GbfError::Eof(_) => GN_E_EOF,
        GbfError::IllegalArg(_) => GN_E_ILLEGAL_ARG,
        GbfError::Io(_) | GbfError::Corrupt(_) => GN_E_IO,
        GbfError::Cancelled => GN_E_CANCELLED,
    };
    set_err(error.message(), code);
    code
}

fn map_bm(error: BmError) -> i32 {
    super::ffi_bmgr::map_bm(error)
}

struct Slot {
    gen: u32,
    recovery: Option<Arc<Mutex<RecoveryFile>>>,
    closed: bool,
}

#[derive(Default)]
struct Table {
    next_index: u32,
    slots: Vec<Slot>,
}

impl Table {
    fn insert(&mut self, index: u32, recovery: RecoveryFile) -> u64 {
        let gen = self
            .slots
            .get(index as usize)
            .map_or(0, |slot| slot.gen)
            .wrapping_add(1);
        let gen = if gen == 0 { 1 } else { gen };
        let slot = Slot {
            gen,
            recovery: Some(Arc::new(Mutex::new(recovery))),
            closed: false,
        };
        let at = index as usize;
        if at < self.slots.len() {
            self.slots[at] = slot;
        } else {
            debug_assert_eq!(at, self.slots.len(), "handle table index out of sync");
            self.slots.push(slot);
        }
        encode(index, gen)
    }

    fn lookup(&self, handle: u64) -> Result<Arc<Mutex<RecoveryFile>>, i32> {
        match self.slots.get(slot_index(handle) as usize) {
            Some(slot) if slot.gen == handle_gen(handle) => match &slot.recovery {
                Some(cell) if !slot.closed => Ok(Arc::clone(cell)),
                Some(_) => Err(closed()),
                None => Err(bad_handle()),
            },
            _ => Err(bad_handle()),
        }
    }
}

static HANDLES: LazyLock<RwLock<Table>> = LazyLock::new(|| RwLock::new(Table::default()));

fn read_handles() -> RwLockReadGuard<'static, Table> {
    HANDLES.read().unwrap_or_else(|error| error.into_inner())
}

fn write_handles() -> RwLockWriteGuard<'static, Table> {
    HANDLES.write().unwrap_or_else(|error| error.into_inner())
}

fn lock_recovery(cell: &Mutex<RecoveryFile>) -> MutexGuard<'_, RecoveryFile> {
    cell.lock().unwrap_or_else(|error| error.into_inner())
}

fn slot_index(handle: u64) -> u32 {
    (handle >> 32) as u32
}

fn handle_gen(handle: u64) -> u32 {
    handle as u32
}

fn encode(index: u32, gen: u32) -> u64 {
    ((index as u64) << 32) | gen as u64
}

fn bad_handle() -> i32 {
    set_err("bad handle", GN_E_BAD_HANDLE);
    GN_E_BAD_HANDLE
}

fn closed() -> i32 {
    set_err("recovery file is closed", GN_E_CLOSED);
    GN_E_CLOSED
}

fn insert_recovery(recovery: RecoveryFile) -> u64 {
    let mut table = write_handles();
    let index = table.next_index;
    table.next_index = table.next_index.wrapping_add(1);
    table.insert(index, recovery)
}

fn lookup_cell(handle: u64) -> Result<Arc<Mutex<RecoveryFile>>, i32> {
    let table = read_handles();
    let cell = table.lookup(handle)?;
    drop(table);
    #[cfg(test)]
    tests::pause_at_recovery_lookup();
    Ok(cell)
}

fn revalidate_recovery(handle: u64) -> Result<(), i32> {
    let table = read_handles();
    table.lookup(handle)?;
    Ok(())
}

fn with_recovery<T>(
    handle: u64,
    function: impl FnOnce(&mut RecoveryFile) -> Result<T, GbfError>,
) -> Result<T, i32> {
    let cell = lookup_cell(handle)?;
    let mut recovery = lock_recovery(&cell);
    revalidate_recovery(handle)?;
    function(&mut recovery).map_err(map_recovery)
}

fn packed_names(names: *const c_char, count: u32) -> Result<Vec<String>, i32> {
    if names.is_null() && count > 0 {
        return Err(illegal("null out pointer"));
    }
    let mut ordered = Vec::with_capacity(count as usize);
    let mut pointer = names;
    for _ in 0..count {
        let raw = unsafe { CStr::from_ptr(pointer) };
        match raw.to_str() {
            Ok(name) => ordered.push(name.to_owned()),
            Err(_) => return Err(illegal("Invalid UTF-8")),
        }
        pointer = unsafe { pointer.add(raw.to_bytes_with_nul().len()) };
    }
    Ok(ordered)
}

/// Create an invalid snapshot associated with the source file.
#[no_mangle]
pub extern "C" fn gn_recovery_create_write(
    out_handle: *mut u64,
    file_path: *const c_char,
    source_file_id: i64,
    index_count: i32,
    buffer_size: i32,
) -> i32 {
    ffi_body!({
        let out_handle = match require_out(out_handle) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let path = match cpath(file_path) {
            Ok(path) => path,
            Err(code) => return code,
        };
        match RecoveryFile::create(
            std::path::Path::new(&path),
            source_file_id,
            index_count,
            buffer_size,
            Vec::new(),
        ) {
            Ok(recovery) => {
                unsafe { *out_handle = insert_recovery(recovery) };
                GN_OK
            }
            Err(error) => map_recovery(error),
        }
    })
}

/// Replace a snapshot with a durably invalid file and never publish valid=1.
#[no_mangle]
pub extern "C" fn gn_recovery_invalidate(
    file_path: *const c_char,
    source_file_id: i64,
    index_count: i32,
    buffer_size: i32,
) -> i32 {
    ffi_body!({
        let path = match cpath(file_path) {
            Ok(path) => path,
            Err(code) => return code,
        };
        match RecoveryFile::invalidate_snapshot(
            std::path::Path::new(&path),
            source_file_id,
            index_count,
            buffer_size,
            Vec::new(),
        ) {
            Ok(()) => GN_OK,
            Err(error) => map_recovery(error),
        }
    })
}

/// Open a valid snapshot for update after checking its source identity.
#[no_mangle]
pub extern "C" fn gn_recovery_open_write(
    out_handle: *mut u64,
    file_path: *const c_char,
    source_file_id: i64,
) -> i32 {
    ffi_body!({
        let out_handle = match require_out(out_handle) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let path = match cpath(file_path) {
            Ok(path) => path,
            Err(code) => return code,
        };
        match RecoveryFile::open_write(std::path::Path::new(&path), source_file_id, Vec::new()) {
            Ok(recovery) => {
                unsafe { *out_handle = insert_recovery(recovery) };
                GN_OK
            }
            Err(error) => map_recovery(error),
        }
    })
}

/// Open a snapshot read-only, whether its valid flag is set or clear.
#[no_mangle]
pub extern "C" fn gn_recovery_open_read(out_handle: *mut u64, file_path: *const c_char) -> i32 {
    ffi_body!({
        let out_handle = match require_out(out_handle) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let path = match cpath(file_path) {
            Ok(path) => path,
            Err(code) => return code,
        };
        match RecoveryFile::open_read(std::path::Path::new(&path)) {
            Ok(recovery) => {
                unsafe { *out_handle = insert_recovery(recovery) };
                GN_OK
            }
            Err(error) => map_recovery(error),
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_is_valid_for(
    handle: u64,
    source_file_id: i64,
    out_valid: *mut i32,
) -> i32 {
    ffi_body!({
        let out_valid = match require_out(out_valid) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| {
            Ok(i32::from(recovery.is_valid_for(source_file_id)))
        }) {
            Ok(valid) => {
                unsafe { *out_valid = valid };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_get_timestamp(handle: u64, out_timestamp: *mut i64) -> i32 {
    ffi_body!({
        let out_timestamp = match require_out(out_timestamp) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| Ok(recovery.timestamp())) {
            Ok(timestamp) => {
                unsafe { *out_timestamp = timestamp };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_get_source_id(handle: u64, out_source_id: *mut i64) -> i32 {
    ffi_body!({
        let out_source_id = match require_out(out_source_id) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| Ok(recovery.source_file_id())) {
            Ok(source_id) => {
                unsafe { *out_source_id = source_id };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_get_index_count(handle: u64, out_count: *mut i32) -> i32 {
    ffi_body!({
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| Ok(recovery.index_count())) {
            Ok(count) => {
                unsafe { *out_count = count };
                GN_OK
            }
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_set_index_count(handle: u64, count: i32) -> i32 {
    ffi_body!({
        match with_recovery(handle, |recovery| recovery.set_index_count(count)) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_set_free_index_list(
    handle: u64,
    indexes: *const i32,
    len: u32,
) -> i32 {
    ffi_body!({
        if indexes.is_null() && len > 0 {
            return illegal("null out pointer");
        }
        let values: Vec<i32> = if len == 0 {
            Vec::new()
        } else {
            unsafe { std::slice::from_raw_parts(indexes, len as usize) }.to_vec()
        };
        match with_recovery(handle, |recovery| recovery.set_free_index_list(&values)) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_put_buffer(
    handle: u64,
    id: i32,
    data: *const u8,
    data_len: u32,
) -> i32 {
    ffi_body!({
        if data.is_null() && data_len > 0 {
            return illegal("null out pointer");
        }
        let data = if data_len == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(data, data_len as usize) }
        };
        match with_recovery(handle, |recovery| recovery.put_buffer(id, data)) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Two-phase modified-buffer output. `out_found` is always written on success;
/// absent buffers report length zero. A NULL/too-small buffer leaves it untouched.
#[no_mangle]
pub extern "C" fn gn_recovery_get_buffer(
    handle: u64,
    id: i32,
    out_data: *mut u8,
    out_cap: u32,
    out_len: *mut u32,
    out_found: *mut u8,
) -> i32 {
    ffi_body!({
        let out_len = match require_out(out_len) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_found = match require_out(out_found) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if id < 0 {
            return illegal("Bad buffer index");
        }
        let read = with_recovery(handle, |recovery| {
            let mut data = vec![0u8; recovery.buffer_size()];
            let found = recovery.get_buffer(id, &mut data)?;
            Ok((found, data))
        });
        let (found, data) = match read {
            Ok(value) => value,
            Err(code) => return code,
        };
        match found {
            None => unsafe {
                *out_len = 0;
                *out_found = 0;
            },
            Some(stored_id) if stored_id != id => {
                set_err(BAD_MAP, GN_E_IO);
                return GN_E_IO;
            }
            Some(_) => {
                unsafe {
                    *out_len = data.len() as u32;
                    *out_found = 1;
                }
                if !out_data.is_null() && out_cap as usize >= data.len() {
                    unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), out_data, data.len()) };
                }
            }
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_remove_buffer(handle: u64, id: i32) -> i32 {
    ffi_body!({
        match with_recovery(handle, |recovery| recovery.remove_buffer(id)) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

/// Two-phase source buffer ids in native IntIntHashtable bucket order.
#[no_mangle]
pub extern "C" fn gn_recovery_get_buffer_indexes(
    handle: u64,
    out_indexes: *mut i32,
    out_cap: u32,
    out_count: *mut u32,
) -> i32 {
    ffi_body!({
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let indexes = match with_recovery(handle, |recovery| recovery.buffer_indexes()) {
            Ok(indexes) => indexes,
            Err(code) => return code,
        };
        unsafe { *out_count = indexes.len() as u32 };
        if out_indexes.is_null() || (out_cap as usize) < indexes.len() {
            return GN_OK;
        }
        unsafe { std::ptr::copy_nonoverlapping(indexes.as_ptr(), out_indexes, indexes.len()) };
        GN_OK
    })
}

/// Two-phase source free-index list in stored order.
#[no_mangle]
pub extern "C" fn gn_recovery_get_free_index_list(
    handle: u64,
    out_indexes: *mut i32,
    out_cap: u32,
    out_count: *mut u32,
) -> i32 {
    ffi_body!({
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let indexes = match with_recovery(handle, |recovery| recovery.free_index_list()) {
            Ok(indexes) => indexes,
            Err(code) => return code,
        };
        unsafe { *out_count = indexes.len() as u32 };
        if out_indexes.is_null() || (out_cap as usize) < indexes.len() {
            return GN_OK;
        }
        unsafe { std::ptr::copy_nonoverlapping(indexes.as_ptr(), out_indexes, indexes.len()) };
        GN_OK
    })
}

/// Two-phase packed NUL-terminated user-parameter names, excluding `~RF.` keys.
#[no_mangle]
pub extern "C" fn gn_recovery_get_user_params(
    handle: u64,
    out_names: *mut c_char,
    out_cap: u32,
    out_bytes: *mut u32,
    out_count: *mut u32,
) -> i32 {
    ffi_body!({
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let names = match with_recovery(handle, |recovery| recovery.user_parameter_names()) {
            Ok(names) => names,
            Err(code) => return code,
        };
        let total: usize = names.iter().map(|name| name.len() + 1).sum();
        unsafe {
            *out_bytes = total as u32;
            *out_count = names.len() as u32;
        }
        if out_names.is_null() || (out_cap as usize) < total {
            return GN_OK;
        }
        let mut offset = 0usize;
        for name in &names {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    name.as_ptr(),
                    out_names.add(offset) as *mut u8,
                    name.len(),
                );
                *out_names.add(offset + name.len()) = 0;
            }
            offset += name.len() + 1;
        }
        GN_OK
    })
}

/// Two-phase packed NUL-terminated names of every parameter, including reserved keys.
#[no_mangle]
pub extern "C" fn gn_recovery_get_parameter_names(
    handle: u64,
    out_names: *mut c_char,
    out_cap: u32,
    out_bytes: *mut u32,
    out_count: *mut u32,
) -> i32 {
    ffi_body!({
        let out_bytes = match require_out(out_bytes) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let names = match with_recovery(handle, |recovery| recovery.parameter_names()) {
            Ok(names) => names,
            Err(code) => return code,
        };
        let total: usize = names.iter().map(|name| name.len() + 1).sum();
        unsafe {
            *out_bytes = total as u32;
            *out_count = names.len() as u32;
        }
        if out_names.is_null() || (out_cap as usize) < total {
            return GN_OK;
        }
        let mut offset = 0usize;
        for name in &names {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    name.as_ptr(),
                    out_names.add(offset) as *mut u8,
                    name.len(),
                );
                *out_names.add(offset + name.len()) = 0;
            }
            offset += name.len() + 1;
        }
        GN_OK
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_get_user_param(
    handle: u64,
    name: *const c_char,
    out_value: *mut i32,
) -> i32 {
    ffi_body!({
        let out_value = match require_out(out_value) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let name = match cpath(name) {
            Ok(name) => name,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| recovery.get_user_parameter(&name)) {
            Ok(Some(value)) => {
                unsafe { *out_value = value };
                GN_OK
            }
            Ok(None) => {
                set_err("No such element", GN_E_NO_SUCH_ELEMENT);
                GN_E_NO_SUCH_ELEMENT
            }
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_set_user_param(handle: u64, name: *const c_char, value: i32) -> i32 {
    ffi_body!({
        let name = match cpath(name) {
            Ok(name) => name,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| recovery.set_user_parameter(&name, value)) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_clear_user_params(handle: u64) -> i32 {
    ffi_body!({
        match with_recovery(handle, |recovery| recovery.clear_user_parameters()) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

#[no_mangle]
pub extern "C" fn gn_recovery_set_parameter_order(
    handle: u64,
    names: *const c_char,
    count: u32,
) -> i32 {
    ffi_body!({
        let names = match packed_names(names, count) {
            Ok(names) => names,
            Err(code) => return code,
        };
        match with_recovery(handle, |recovery| {
            recovery.set_parameter_order(names);
            Ok(())
        }) {
            Ok(()) => GN_OK,
            Err(code) => code,
        }
    })
}

fn close_recovery(handle: u64, monitor: *const GnMonitor, cancellable: bool) -> i32 {
    ffi_body!({
        if let Err(code) = lookup_cell(handle) {
            return code;
        }
        if unsafe { monitor_cancelled(monitor) } {
            set_err("cancelled", GN_E_CANCELLED);
            return GN_E_CANCELLED;
        }
        let cell = {
            let mut table = write_handles();
            match table.slots.get_mut(slot_index(handle) as usize) {
                Some(slot) if slot.gen == handle_gen(handle) && !slot.closed => {
                    slot.closed = true;
                    slot.recovery.as_ref().map(Arc::clone)
                }
                Some(slot) if slot.gen == handle_gen(handle) => None,
                _ => return bad_handle(),
            }
        };
        let cell = match cell {
            Some(cell) => cell,
            None => return closed(),
        };
        let mut recovery = lock_recovery(&cell);
        let result = if cancellable {
            recovery.close_with_cancel(&|| unsafe { monitor_cancelled(monitor) })
        } else {
            recovery.close()
        };
        let code = match result {
            Ok(()) => GN_OK,
            Err(error) => map_recovery(error),
        };
        drop(recovery);
        if code != GN_OK {
            // A failed/uncertain publication must remain retryable on the same
            // RecoveryFile, whose invalidation protocol owns the retry.
            let mut table = write_handles();
            if let Some(slot) = table.slots.get_mut(slot_index(handle) as usize) {
                if slot.gen == handle_gen(handle) {
                    slot.closed = false;
                }
            }
        }
        code
    })
}

/// Persist and publish the snapshot. Cancellation is checked before close only.
#[no_mangle]
pub extern "C" fn gn_recovery_close(handle: u64, monitor: *const GnMonitor) -> i32 {
    close_recovery(handle, monitor, false)
}

/// Persist and publish while checking cancellation during map/free finalization.
#[no_mangle]
pub extern "C" fn gn_recovery_close_cancellable(handle: u64, monitor: *const GnMonitor) -> i32 {
    close_recovery(handle, monitor, true)
}

/// Idempotently release a recovery handle.
#[no_mangle]
pub extern "C" fn gn_recovery_dispose(handle: u64) -> i32 {
    ffi_body!({
        let cell = {
            let mut table = write_handles();
            match table.slots.get_mut(slot_index(handle) as usize) {
                Some(slot) if slot.gen == handle_gen(handle) => {
                    slot.closed = true;
                    slot.recovery.take()
                }
                _ => None,
            }
        };
        drop(cell);
        GN_OK
    })
}

/// Validate/stage the snapshot and apply it to `bm`.
///
/// Lock order is fixed: recovery handle -> Bm handle. The Bm handle is resolved
/// only after the recovery lock is held; no Bm entry point calls back into the
/// recovery table. Any panic after publication starts also poisons the Bm.
#[no_mangle]
pub extern "C" fn gn_recovery_apply(
    recovery_handle: u64,
    bm_handle: u64,
    monitor: *const GnMonitor,
) -> i32 {
    ffi_body!({
        let recovery_cell = match lookup_cell(recovery_handle) {
            Ok(cell) => cell,
            Err(code) => return code,
        };
        let mut recovery = lock_recovery(&recovery_cell);
        if let Err(code) = revalidate_recovery(recovery_handle) {
            return code;
        }
        let bm_cell = match super::ffi_bmgr::lookup_cell(bm_handle) {
            Ok(cell) => cell,
            Err(code) => return code,
        };
        let mut bm = super::ffi_bmgr::lock_bm(&bm_cell);
        if bm.is_disposed() {
            set_err("buffer manager is closed", GN_E_CLOSED);
            return GN_E_CLOSED;
        }
        let cancel = || unsafe { monitor_cancelled(monitor) };
        let code = match catch_unwind(AssertUnwindSafe(|| recovery.apply_to_bm(&mut bm, &cancel))) {
            Ok(result) => match result {
                Ok(()) => GN_OK,
                Err(error) => map_bm(error),
            },
            Err(_) => {
                bm.set_corrupted_state();
                set_err("panic", GN_E_INTERNAL);
                GN_E_INTERNAL
            }
        };
        // Design §7: a failed FFI apply disposes the Bm handle. Drop both
        // per-handle guards first; dispose reacquires the Bm handle lock.
        drop(bm);
        drop(recovery);
        if code != GN_OK {
            super::ffi_bmgr::gn_bmgr_dispose(bm_handle);
        }
        code
    })
}

/// Select and apply the newest valid snapshot beside a source buffer file.
///
/// Probes `snapshotA.grf` / `snapshotB.grf` in `directory`, compares their
/// embedded `~RF.Timestamp` values (never the file mtime) and applies the
/// winner through the same staging/publication path as `gn_recovery_apply`.
/// The selected snapshot and its change set are kept; the loser pair is
/// removed best effort (a cleanup failure is reported through `gn_last_error`
/// while the call still returns `GN_OK`). When both valid snapshots carry the
/// same timestamp nothing is applied: both pairs are removed best effort and
/// the call succeeds with `out_slot = 2`, mirroring
/// `RecoveryMgr.getRecoveryFile:274-284` + `RecoveryMgr.java:99-106`.
///
/// `require_change_set != 0` requires `changeA.grf` / `changeB.grf` for the
/// selected slot to exist; the change-set *content* stays Java-owned.
///
/// Errors: `GN_E_ILLEGAL_ARG` for NULL out pointers / path, `GN_E_BAD_HANDLE`
/// for an unknown Bm handle, `GN_E_CLOSED` for a disposed manager,
/// `GN_E_ILLEGAL_STATE` for an open transaction,
/// `GN_E_IO` when no valid candidate exists or a required change set is
/// missing, `GN_E_CANCELLED` for a cancelled monitor. An apply failure poisons
/// and disposes the Bm handle exactly like `gn_recovery_apply`.
#[no_mangle]
pub extern "C" fn gn_recovery_restore(
    bm_handle: u64,
    directory: *const c_char,
    source_file_id: i64,
    require_change_set: u8,
    out_slot: *mut u8,
    out_timestamp: *mut i64,
    monitor: *const GnMonitor,
) -> i32 {
    ffi_body!({
        let out_slot = match require_out(out_slot) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_timestamp = match require_out(out_timestamp) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let directory = match cpath(directory) {
            Ok(path) => path,
            Err(code) => return code,
        };
        // Only the Bm handle is locked here; this call never touches the
        // global recovery handle table, so no second lock can deadlock.
        let bm_cell = match super::ffi_bmgr::lookup_cell(bm_handle) {
            Ok(cell) => cell,
            Err(code) => return code,
        };
        let mut bm = super::ffi_bmgr::lock_bm(&bm_cell);
        if bm.is_disposed() {
            set_err("buffer manager is closed", GN_E_CLOSED);
            return GN_E_CLOSED;
        }
        let cancel = || unsafe { monitor_cancelled(monitor) };
        let result = catch_unwind(AssertUnwindSafe(|| {
            super::recovery::restore_from_pair(
                &mut bm,
                std::path::Path::new(&directory),
                source_file_id,
                require_change_set != 0,
                &cancel,
            )
        }));
        let code = match result {
            Ok(Ok(report)) => {
                unsafe {
                    *out_slot = report.selected as u8;
                    *out_timestamp = report.timestamp;
                }
                if let Some(message) = report.cleanup_error {
                    set_err(
                        &format!("Recovered {} pages, but {message}", report.pages_applied),
                        GN_OK,
                    );
                }
                GN_OK
            }
            Ok(Err(error)) => map_bm(error),
            Err(_) => {
                bm.set_corrupted_state();
                set_err("panic", GN_E_INTERNAL);
                GN_E_INTERNAL
            }
        };
        // Selection/gate failures leave the manager usable; only a poisoned
        // manager (failed apply or panic) is disposed, as in `gn_recovery_apply`.
        let corrupted = bm.is_corrupted();
        drop(bm);
        if code != GN_OK && corrupted {
            super::ffi_bmgr::gn_bmgr_dispose(bm_handle);
        }
        code
    })
}

#[cfg(test)]
mod tests;
