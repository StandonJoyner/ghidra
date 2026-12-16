//! Persistent table engine shell and handle lifecycle (DA60 §5.3).
//!
//! Every table owns a strong `Arc` to its buffer manager, but keeps its opaque
//! handle as well: persistence must not turn a disposed/replaced manager into a
//! usable table. Every operation resolves that handle again and checks the cell
//! identity and disposed state before touching engine state.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use super::super::bmgr::Bm;
use super::super::ffi_bmgr::{lock_bm, lookup_cell};
use super::super::table::{
    AnchoredPage, Bounds, Direction, Page, Stats, GN_E_BAD_HANDLE, GN_E_CLOSED, GN_E_ILLEGAL_STATE,
};
use super::cursor::{self, CursorState};
use super::field_iter::FieldIter;
use super::fieldkey::{key_shape, LONG_KEY_TYPE};
use crate::db::table::KeyBound;

// Re-exported so db::table::* (and the ABI layer) can classify a key type
// without reaching into the btree module directly. The glob re-export in
// db::table is the only caller, which the lint cannot see.
#[allow(unused_imports)]
pub(crate) use super::fieldkey::check_key_type;

use super::node::{NodeImageStore, OpJournal};
use crate::db::native_reader::MASTER_FIELDS;
use crate::{set_err, GN_E_INTERNAL};

/// Owned persistent table state.
pub(crate) struct Engine {
    pub bm: Arc<Mutex<Bm>>,
    /// Cross-operation, read-only page images. Coherence is maintained by
    /// [`with_node_cache`]; disabled whenever the buffer manager is shared with
    /// another native handle on the same file.
    pub images: Arc<Mutex<NodeImageStore>>,
    /// P6: validate images by per-page version (snapshot of
    /// `GN_TREE_SCOPED_CACHE` at open time).
    pub scoped_cache: bool,
    /// Opaque manager handle used to detect disposal/replacement on every call.
    pub bmgr: u64,
    pub root: i32,
    /// A failed commit may have flushed bytes or freed buffers. Bm owns physical
    /// recovery; this handle must never traverse its retained root afterwards.
    pub commit_failed: bool,

    /// Raw key type byte the table was opened with. Only `3` (long keys) has a
    /// record codec in this engine; the field-key node families are read-only
    /// through `field_iter`, so every record API must reject them instead of
    /// decoding their bytes with the long-key layout.
    pub key_type: u8,
    pub fixed_length: Option<i32>,
    #[allow(dead_code)] // Retained schema metadata for Tasks 2–10.
    pub schema_version: u8,
    #[allow(dead_code)] // Retained schema metadata for Tasks 2–10.
    pub field_types: Vec<u8>,
    /// Monotonic token for zero-copy record views. Every write, table close and
    /// explicit invalidation bumps it; a view records the epoch it was created
    /// at, so a view handed out before a mutation can never be read afterwards.
    /// This is the invalidation rule, not a convention: `session_view` rejects a
    /// mismatched epoch on every access.
    pub view_epoch: u64,
    /// Last root page image used by the direct view path: id, the page version
    /// it was read at, and the bytes. The root is visited by every lookup, so
    /// re-resolving it through the image store each time is pure overhead. A
    /// version match is the same validity proof the store relies on, so a write
    /// to (or deletion of) the root page can never be served from here.
    pub root_image: Option<(i32, u64, Arc<Vec<u8>>)>,
    /// G1: the highest primary key ever stored in this table, Java
    /// `Table.maximumKey` (`db/Table.java:46`). `i64::MIN` is Java's
    /// `Long.MIN_VALUE` sentinel for "no key was ever used"; every raise is
    /// persisted to the master record's column 7, a delete never lowers it.
    pub max_key: i64,
    /// G1: `(master root buffer, table number)` once the caller bound this table
    /// to its master record, else `None`. Unbound tables still raise the mark
    /// in memory; they just have nowhere to persist it.
    pub master: Option<(i32, i64)>,
    /// G3: the page plane moved under this table (undo/redo), so the in-memory
    /// mark may be ahead of the master record's column 7. The next read of the
    /// mark reloads it, which is what makes a key handed out inside an aborted
    /// transaction available again (`Table.tableRecordChanged` reloads the
    /// column for the same reason, `db/Table.java:292-308`).
    pub max_key_dirty: bool,
    /// G5 (A09, DA175): the schema version read from the bound master record's
    /// column 1 (`db/TableRecord.java:29`). The engine only exposes this stored
    /// value; comparing it with the adapter's version and deciding about an
    /// upgrade stays with the shell (adapter), so nothing here rejects a bind.
    pub stored_schema_version: Option<i32>,
}

struct TableState {
    engine: Arc<Mutex<Engine>>,
    closed: bool,
}

struct CursorSlot {
    table: u64,
    generation: u32,
    /// The table's `view_epoch` when the cursor opened. A10: a caller compares
    /// this with the table's current epoch to learn its position may be stale;
    /// the engine itself never fails a step for it (Java re-anchors instead,
    /// `Table.java:2775-2824`).
    epoch: u64,
    state: Arc<Mutex<CursorState>>,
}

/// Read-only raw-key iterator handle.
///
/// It lives in its own map so the record cursor space (which owns bounds and
/// comparison order) never sees it, while `close_cursor` still accepts either
/// handle so callers keep a single close path.
struct RawIterSlot {
    table: u64,
    generation: u32,
    /// Table `view_epoch` at open time; see [`CursorSlot::epoch`].
    epoch: u64,
    state: Arc<Mutex<RawIterState>>,
}

struct RawIterState {
    iter: FieldIter,
    /// Row pulled while establishing that the previous page was the last one.
    pending: Option<(Vec<u8>, Vec<u8>)>,
    exhausted: bool,
    /// Scan direction the cursor was opened with.
    reverse: bool,
}

#[derive(Default)]
struct Handles {
    next: u64,
    tables: HashMap<u64, TableState>,

    raw_iters: HashMap<u64, RawIterSlot>,
    cursors: HashMap<u64, CursorSlot>,
}

static HANDLES: LazyLock<Mutex<Handles>> = LazyLock::new(|| Mutex::new(Handles::default()));

fn lock<T>(cell: &Mutex<T>) -> MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|error| error.into_inner())
}

fn generation(handle: u64) -> u32 {
    handle as u32
}

fn new_handle(handles: &mut Handles) -> u64 {
    let slot = handles.next;
    handles.next = handles.next.wrapping_add(1);
    (slot << 32) | 1
}

fn bad_handle() -> i32 {
    set_err("bad handle", GN_E_BAD_HANDLE);
    GN_E_BAD_HANDLE
}

fn closed() -> i32 {
    set_err("table is closed", GN_E_CLOSED);
    GN_E_CLOSED
}

fn internal(message: &str) -> i32 {
    set_err(message, GN_E_INTERNAL);
    GN_E_INTERNAL
}

// Run a node operation, discarding staged bytes on error and flushing only
// successful results. The caller publishes mutation results only after this
// returns `Ok`; a release failure leaves the old root published and any physical
// cleanup/recovery to BufferMgr.
//
// When the table's image store is enabled, the operation brackets `Bm::mod_count`:
// entry clears the store if another writer moved the count since the last
// validation, and exit compares the observed growth with the growth this
// operation attributes to its own releases. A mismatch means a writer this
// table cannot see touched the file, so every image is dropped (and the
// generation is left where it was) instead of being served against new pages.
thread_local! {
    /// One journal per thread, re-armed with `reset` for each operation. The
    /// node map, touched/evict lists and undo arena keep their capacity, which
    /// removes several allocations from every put (and every read).
    static POOLED_JOURNAL: std::cell::RefCell<Option<OpJournal>> =
        const { std::cell::RefCell::new(None) };
}

fn take_journal(bm: &Arc<std::sync::Mutex<crate::db::bmgr::Bm>>) -> OpJournal {
    POOLED_JOURNAL
        .with(|slot| slot.borrow_mut().take())
        .unwrap_or_else(|| OpJournal::new(Arc::clone(bm)))
}

fn put_journal(journal: OpJournal) {
    POOLED_JOURNAL.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(journal);
        }
    });
}

pub(super) fn with_node_cache<T>(
    engine: &mut Engine,
    read_only: bool,
    body: impl FnOnce(&mut OpJournal) -> Result<T, i32>,
) -> Result<T, i32> {
    let (m0, pin_limit, is_shared) = {
        let mut bm = lock(&engine.bm);
        let m0 = bm.mod_count();
        let pin_limit = bm.pin_limit();
        if !read_only && pin_limit > 0 {
            // A write may hand a pinned plane back to the dirty path; release the
            // transaction pins before the first page is taken.
            bm.unpin_all();
        }
        (m0, pin_limit, bm.is_shared())
    };
    let scoped = engine.scoped_cache;
    let store = if is_shared {
        // Two native managers on one file do not share a modification count;
        // keep reading through this manager and never serve a shared image.
        let mut guard = lock(&engine.images);
        if !guard.is_empty() {
            guard.clear();
        }
        None
    } else {
        let store = Arc::clone(&engine.images);
        // Scoped mode validates each hit against its own page version, so an
        // entry survives another table's write while a direct write to its
        // page is caught on lookup. The fallback keeps the historical
        // whole-store invalidation keyed on `Bm::mod_count`.
        if !scoped {
            lock(&store).begin(m0 as u64);
        }
        Some(store)
    };
    let mut cache = match &store {
        Some(store) => {
            let mut cache = take_journal(&engine.bm);
            cache.reset(Arc::clone(&engine.bm), Some(Arc::clone(store)), read_only);
            if scoped {
                cache.enable_page_versions();
            }
            cache
        }
        None => {
            let mut cache = take_journal(&engine.bm);
            cache.reset(Arc::clone(&engine.bm), None, read_only);
            cache
        }
    };
    let outcome = body(&mut cache);
    let result = match outcome {
        Ok(value) => match cache.release_all() {
            Ok(evict) => {
                // Clean internal pages are kept as images: a pinned one is
                // re-inserted (its bytes were never copied into BufferMgr), one
                // that was already image-backed keeps its valid entry. The
                // journal already excluded them from `evict`.
                let kept = cache.take_clean_internal_images();
                if let Some(store) = &store {
                    if scoped {
                        // Per-page versions already invalidate every page this
                        // commit dirty-released; evict precisely the ids this
                        // operation touched and leave the rest of the tree's
                        // images alone. A read never changes a page. Clean
                        // internal pages are kept instead: their version did not
                        // move, so the image stays coherent and the next put can
                        // descend without pinning them again.
                        if !read_only {
                            let mut guard = lock(store);
                            if !evict.is_empty() {
                                guard.evict(&evict);
                            }
                            if !kept.is_empty() {
                                let bm = lock(&engine.bm);
                                for (id, image) in kept {
                                    if let Some(version) = bm.page_version(id) {
                                        guard.insert_versioned(id, image, version);
                                    }
                                }
                            }
                        } else if pin_limit > 0 {
                            // Transaction pin (L1′ step 3): keep the pages this
                            // read touched resident and version-free until the
                            // next boundary flush. Only already-cached pages:
                            // pinning must never become an I/O.
                            let mut bm = lock(&engine.bm);
                            for id in cache.touched() {
                                bm.pin_buffer_cached(*id);
                            }
                        }
                    } else {
                        // Read `mod_count` growth only after the commit's own
                        // releases ran; `own_delta` covers exactly those.
                        let own_delta = cache.mod_delta();
                        let m_end = lock(&engine.bm).mod_count();
                        let mut guard = lock(store);
                        if read_only {
                            guard.finish_read(m0, m_end, own_delta);
                        } else {
                            let cleared = guard.finish_write(m0, m_end, own_delta, &evict);
                            if !cleared {
                                for (id, image) in kept {
                                    guard.insert(id, image);
                                }
                            }
                        }
                    }
                }
                Ok(value)
            }
            Err(error) => {
                // Bm cannot roll back a partially completed release. Retain the
                // old root for diagnostics but make this handle unusable until
                // BufferMgr recovery and table reopen.
                engine.commit_failed = true;
                if let Some(store) = &store {
                    lock(store).clear();
                }
                Err(error)
            }
        },
        Err(error) => {
            // Preserve both the operation code and its diagnostic. Abort/cleanup
            // may set its own error, and must not replace the original failure or
            // cause a dirty reflush during cache drop.
            let kind = crate::gn_last_error_kind();
            let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) }
                .to_string_lossy()
                .into_owned();
            let _ = cache.abort();
            if let Some(store) = &store {
                if !scoped {
                    let own_delta = cache.mod_delta();
                    let m_end = lock(&engine.bm).mod_count();
                    lock(store).finish_read(m0, m_end, own_delta);
                }
            }
            set_err(&message, kind);
            Err(error)
        }
    };
    put_journal(cache);
    result
}

fn record_length(engine: &Engine) -> Result<usize, i32> {
    engine
        .fixed_length
        .and_then(|length| usize::try_from(length).ok())
        .ok_or_else(|| internal("fixed-length records required for node reads"))
}

/// A raw-key table cannot be checked with the long-key codec: the field-key
/// leaves carry their own headers, so `validate_root` would reject every one of
/// them as an "invalid leaf root". Only the node type byte is checked here;
/// the layout is decoded lazily by `fieldnode` when a node is actually read.
fn validate_foreign_root(image: &[u8]) -> Result<(), i32> {
    match image.first() {
        Some(&node_type) if super::fieldkey::node_family(node_type).is_ok() => Ok(()),
        _ => Err(internal("invalid root node type for a raw-key table")),
    }
}

fn validate_root(node: &super::Node, record_length: Option<usize>) -> Result<(), i32> {
    if let Some(interior) = node.as_interior() {
        if interior.key_count() < 2 {
            return Err(internal("interior root has fewer than two children"));
        }
        Ok(())
    } else if record_length.is_some_and(|length| node.as_fixed_leaf(length).is_some())
        || (record_length.is_none() && node.buffer()[0] == 1)
    {
        Ok(())
    } else {
        Err(internal("invalid leaf root or record length"))
    }
}

/// Clone the table cell, rejecting unknown handles regardless of closed state.
fn known_table_cell(table: u64) -> Result<(Arc<Mutex<Engine>>, bool), i32> {
    let handles = lock(&HANDLES);
    match handles.tables.get(&table) {
        Some(slot) => Ok((Arc::clone(&slot.engine), slot.closed)),
        None => Err(bad_handle()),
    }
}

/// Mutations this table has seen through the kernel.
///
/// `view_epoch` is bumped on entry to every write (`put_body_observed_in`,
/// `delete_key_in`), so this is the count the tree's own view invalidation
/// already runs on: one call is one count, however many nodes the tree
/// touched inside. A *failed* write bumps it too — the epoch already means
/// "something may have moved", and a Java page cache that invalidates once
/// too often is safe where one that misses an invalidation is not.
pub(crate) fn table_mod_count(table: u64) -> Result<u64, i32> {
    let (cell, _closed) = known_table_cell(table)?;
    let engine = lock(&cell);
    Ok(engine.view_epoch)
}

/// The page plane moved under every table opened on `bmgr` (undo / redo), so
/// each of them must re-check its root.
///
/// Java does this in `Table.tableChanged` → `resetNativeStorage`
/// (`Table.java:292-308`): the root is re-read from the master record and the
/// modification count bumps. Here the root id is re-validated against the
/// manager instead: a root buffer that undo freed becomes `-1` (the table reads
/// empty until the shell re-binds it), while an in-place update whose root
/// survived the undo keeps working with its restored bytes. The view epoch
/// always bumps, so cursors and record views from before the move are refused.
pub(crate) fn reset_tables_on_bmgr(bmgr: u64) {
    let tables: Vec<Arc<Mutex<Engine>>> = {
        let handles = lock(&HANDLES);
        handles
            .tables
            .values()
            .map(|state| Arc::clone(&state.engine))
            .collect()
    };
    for cell in tables {
        let mut engine = lock(&cell);
        if engine.bmgr != bmgr {
            continue;
        }
        let root_alive = engine.root < 0 || lock(&engine.bm).has_buffer(engine.root);
        if !root_alive {
            engine.root = -1;
        }
        engine.root_image = None;
        engine.view_epoch += 1;
        // G3: the persisted mark may have moved with the pages.
        if engine.master.is_some() {
            engine.max_key_dirty = true;
        }
    }
}

/// A10: the table's current generation, the same counter `gn_table_mod_count`
/// reports. One number, one meaning: the shell's cache invalidation and the
/// cursor staleness check must agree, or `NativeTableStorage.tableChanged`
/// (`NativeTableStorage.java:2306-2324`) sees two counters drifting.
pub(crate) fn table_generation(table: u64) -> Result<u64, i32> {
    table_mod_count(table)
}

/// The generation a cursor (record or raw-key) was opened at.
fn cursor_opened_at(cursor: u64) -> Result<(u64, u64), i32> {
    let handles = lock(&HANDLES);
    if let Some(slot) = handles.cursors.get(&cursor) {
        if slot.generation == generation(cursor) {
            return Ok((slot.table, slot.epoch));
        }
    }
    if let Some(slot) = handles.raw_iters.get(&cursor) {
        if slot.generation == generation(cursor) {
            return Ok((slot.table, slot.epoch));
        }
    }
    Err(bad_handle())
}

/// A10: the generation this cursor anchored on.
pub(crate) fn cursor_generation(cursor: u64) -> Result<u64, i32> {
    Ok(cursor_opened_at(cursor)?.1)
}

/// A10: whether the table moved since the cursor opened. Reported, never fatal:
/// Java re-anchors a stale iterator by its key (`Table.java:2775-2824`,
/// `Table.java:3477-3479`) and never raises `ConcurrentModificationException`
/// anywhere in `Ghidra/Framework/DB`.
pub(crate) fn cursor_is_stale(cursor: u64) -> Result<bool, i32> {
    let (table, epoch) = cursor_opened_at(cursor)?;
    let (cell, is_closed) = known_table_cell(table)?;
    if is_closed {
        return Err(closed());
    }
    let current = {
        let engine = lock(&cell);
        engine.view_epoch
    };
    Ok(current != epoch)
}

fn known_cursor_cell(cursor: u64) -> Result<Arc<Mutex<CursorState>>, i32> {
    let handles = lock(&HANDLES);
    match handles.cursors.get(&cursor) {
        Some(slot) if slot.generation == generation(cursor) => Ok(Arc::clone(&slot.state)),
        _ => Err(bad_handle()),
    }
}

/// Clone the table cell, rejecting stale generations and closed tables.
fn table_cell(table: u64) -> Result<Arc<Mutex<Engine>>, i32> {
    let (cell, is_closed) = known_table_cell(table)?;
    if is_closed {
        return Err(closed());
    }
    Ok(cell)
}

/// Record APIs are defined only for long-key tables (key type `3`). Every other
/// node family is addressed by raw byte keys and is read-only through
/// `raw_iter_open`, so a record call must fail rather than reinterpret bytes.
fn ensure_long_keys(engine: &Engine) -> Result<(), i32> {
    if engine.key_type == LONG_KEY_TYPE {
        Ok(())
    } else {
        set_err("only long keys are supported", crate::GN_E_ILLEGAL_ARG);
        Err(crate::GN_E_ILLEGAL_ARG)
    }
}

/// Validate that the original manager handle still names this exact live cell.
fn validate_bm(engine: &Engine) -> Result<(), i32> {
    let current = lookup_cell(engine.bmgr)?;
    if !Arc::ptr_eq(&current, &engine.bm) {
        return Err(bad_handle());
    }
    if lock_bm(&engine.bm).is_disposed() {
        return Err(closed());
    }
    Ok(())
}

fn with_engine_mut<T>(
    table: u64,
    body: impl FnOnce(&mut Engine) -> Result<T, i32>,
) -> Result<T, i32> {
    let cell = table_cell(table)?;
    let mut engine = lock(&cell);
    validate_bm(&engine)?;
    ensure_usable(&engine)?;
    ensure_long_keys(&engine)?;
    body(&mut engine)
}

fn ensure_usable(engine: &Engine) -> Result<(), i32> {
    if engine.commit_failed {
        return Err(internal(
            "table commit failed; recover BufferMgr and reopen the table",
        ));
    }
    Ok(())
}

/// L1′ prototype (`ghidra.db.nativeSession.enabled`): one per-table session
/// which holds the engine cell directly. A `session_*` call skips the global
/// handle registry lookup and its mutex; the per-table engine lock and the
/// buffer-manager identity check stay, so a session fails in exactly the same
/// situations as a table handle.
///
/// Ownership: `session_open` boxes the session and returns the pointer as the
/// token; `session_close` frees it. The token is valid exactly once, like a
/// file descriptor: the Java wrapper keeps it in one field, zeroes the field
/// before closing and never closes twice. A zero token reports
/// `GN_E_BAD_HANDLE`; the magic catches a corrupted token.
pub(crate) struct Session {
    magic: u64,
    table: u64,
    cell: Arc<Mutex<Engine>>,
    /// Outstanding zero-copy record views handed out by this session. Dropping
    /// the session drops every image reference, which is what makes a view
    /// unusable after close.
    views: Mutex<ViewTable>,
}

/// Views are addressed by opaque tokens; 0 is never handed out so the Java side
/// can keep using it as "no view".
struct ViewTable {
    next: u64,
    entries: HashMap<u64, ViewEntry>,
}

impl ViewTable {
    fn new() -> Self {
        Self {
            next: 1,
            entries: HashMap::new(),
        }
    }
}

struct ViewEntry {
    /// Keeps the page image alive independently of the image store and of the
    /// operation that produced it.
    image: Arc<Vec<u8>>,
    offset: usize,
    length: usize,
    key: i64,
    /// `Engine::view_epoch` at registration; a later epoch means the tree moved.
    epoch: u64,
}

const SESSION_MAGIC: u64 = 0x4c31_5052_4f54_4f31; // "L1PROTO1"

fn with_session<T>(session: u64, body: impl FnOnce(&Session) -> Result<T, i32>) -> Result<T, i32> {
    if session == 0 {
        return Err(bad_handle());
    }
    // Safety: a session token is only produced by `session_open`; it is freed
    // exactly once by `session_close`, and the owner never uses it afterwards
    // (see the ownership note above).
    let session = unsafe { &*(session as *const Session) };
    if session.magic != SESSION_MAGIC {
        return Err(bad_handle());
    }
    body(session)
}

fn with_session_mut<T>(
    session: u64,
    body: impl FnOnce(&mut Engine) -> Result<T, i32>,
) -> Result<T, i32> {
    with_session(session, |session| {
        let mut engine = lock(&session.cell);
        validate_bm(&engine)?;
        ensure_usable(&engine)?;
        body(&mut engine)
    })
}

pub(crate) fn ensure_linked() -> Result<(), i32> {
    Ok(())
}

pub(crate) fn open_table(
    bmgr: u64,
    root_buffer_id: i32,
    schema_version: u8,
    field_types: &[u8],
    fixed_length: Option<i32>,
) -> Result<u64, i32> {
    open_table_typed(
        bmgr,
        root_buffer_id,
        schema_version,
        field_types,
        fixed_length,
        LONG_KEY_TYPE,
    )
}

/// Open a table whose key type may belong to any node family.
///
/// `key_type` selects the record codec. Only long keys (`3`) are record
/// oriented; every other family is raw-key and read-only, so `fixed_length`
/// stays a schema hint there and root validation only checks the node type.
pub(crate) fn open_table_typed(
    bmgr: u64,
    root_buffer_id: i32,
    schema_version: u8,
    field_types: &[u8],
    fixed_length: Option<i32>,
    key_type: u8,
) -> Result<u64, i32> {
    let bm = lookup_cell(bmgr)?;
    if lock_bm(&bm).is_disposed() {
        set_err("buffer manager is closed", GN_E_CLOSED);
        return Err(GN_E_CLOSED);
    }
    if root_buffer_id >= 0 {
        // The node codec stores record lengths, not field descriptors. A fixed
        // schema selects type 2; a variable schema selects type 1. Field types
        // remain handle metadata for schema identity/validation.
        let length = fixed_length
            .map(|length| {
                usize::try_from(length).map_err(|_| {
                    set_err("invalid fixed record length", GN_E_INTERNAL);
                    GN_E_INTERNAL
                })
            })
            .transpose()?;
        let mut cache = OpJournal::new(Arc::clone(&bm));
        let result = (|| {
            if key_type == LONG_KEY_TYPE {
                let node = cache.get(root_buffer_id)?;
                validate_root(&node, length)
            } else {
                // The long-key codec parses node types 0-2 only, so a foreign
                // root is judged from its raw image: the family must be known.
                let image = lock_bm(&bm)
                    .get_buffer(root_buffer_id)
                    .map_err(|error| internal(&error.message().to_owned()))?;
                let verdict = validate_foreign_root(&image);
                lock_bm(&bm)
                    .release_buffer(root_buffer_id, &image, false, false)
                    .map_err(|error| internal(&error.message().to_owned()))?;
                verdict
            }
        })();
        let release = cache.release_all();
        result?;
        release?;
    }
    let _ = fixed_length;
    let images = {
        let bm_size = lock(&bm).buffer_size();
        Arc::new(Mutex::new(NodeImageStore::for_manager(bm_size)))
    };
    let mut handles = lock(&HANDLES);
    let handle = new_handle(&mut handles);
    handles.tables.insert(
        handle,
        TableState {
            engine: Arc::new(Mutex::new(Engine {
                bm,
                images,
                scoped_cache: super::node::tree_scoped_cache_enabled(),

                bmgr,
                root: root_buffer_id,
                commit_failed: false,

                key_type,
                fixed_length,
                schema_version,
                field_types: field_types.to_vec(),
                view_epoch: 0,
                root_image: None,
                max_key: i64::MIN,
                master: None,
                max_key_dirty: false,
                stored_schema_version: None,
            })),
            closed: false,
        },
    );
    Ok(handle)
}

pub(crate) fn close_table(table: u64) -> Result<(), i32> {
    let (cell, _) = known_table_cell(table)?;
    {
        let mut engine = lock(&cell);
        // The manager may already be disposed when Java resets this table's
        // storage: BufferMgr.doSetSourceFile replaces the manager handle before
        // DBHandle.resetNativeStorages closes the tables still bound to the old
        // one. Closing such a table is still correct - Bm::dispose already
        // released its pins and dispose_table still removes the handle - so a
        // tombstoned manager must not turn close() into "bad handle".
        engine.view_epoch = engine.view_epoch.wrapping_add(1);
        if validate_bm(&engine).is_ok() {
            // Transaction pins are per-manager; release them rather than leave a
            // lock behind for a checkpoint that follows the close.
            lock(&engine.bm).unpin_all();
        }
    }
    let cursor_cells = {
        let mut handles = lock(&HANDLES);
        {
            let slot = handles.tables.get_mut(&table).ok_or_else(bad_handle)?;
            slot.closed = true;
        }
        // A raw iterator borrows the same table; drop it with the handle.
        handles.raw_iters.retain(|_, iter| iter.table != table);
        handles
            .cursors
            .values()
            .filter(|cursor| cursor.table == table)
            .map(|cursor| Arc::clone(&cursor.state))
            .collect::<Vec<_>>()
    };
    // Do not hold the registry while locking cursor state: next_page locks the
    // state before resolving its table. Registration and table close are
    // serialized above, so no cursor can miss this close notification.
    for cell in cursor_cells {
        lock(&cell).closed = true;
    }
    Ok(())
}

pub(crate) fn dispose_table(table: u64) -> Result<(), i32> {
    if let Ok((cell, _)) = known_table_cell(table) {
        // Invalidate views before the engine cell can be dropped. The lock is
        // released before the registry lock, keeping the cell -> HANDLES order
        // used by cursor registration.
        let mut engine = lock(&cell);
        engine.view_epoch = engine.view_epoch.wrapping_add(1);
        lock(&engine.bm).unpin_all();
    }
    let mut handles = lock(&HANDLES);
    handles.tables.remove(&table);
    handles.cursors.retain(|_, cursor| cursor.table != table);
    Ok(())
}

/// Create a session bound to `table` (L1′ prototype). Validates the handle and
/// the buffer manager once; every `session_*` call then goes straight to the
/// engine cell.
pub(crate) fn session_open(table: u64) -> Result<u64, i32> {
    let cell = table_cell(table)?;
    {
        let engine = lock(&cell);
        validate_bm(&engine)?;
        ensure_usable(&engine)?;
    }
    let session = Box::new(Session {
        magic: SESSION_MAGIC,
        table,
        cell,
        views: Mutex::new(ViewTable::new()),
    });
    Ok(Box::into_raw(session) as u64)
}

/// Release a session token. `session_open` ownership is transferred here once.
pub(crate) fn session_close(session: u64) -> Result<(), i32> {
    if session == 0 {
        return Err(bad_handle());
    }
    // Safety: the token came from `session_open`; see its ownership note.
    unsafe {
        let pointer = session as *mut Session;
        if (*pointer).magic != SESSION_MAGIC {
            return Err(bad_handle());
        }
        drop(Box::from_raw(pointer));
    }
    Ok(())
}

mod tree;
pub(crate) use tree::*;

mod fieldkey;
pub(crate) use fieldkey::*;

mod writes;
pub(crate) use writes::*;

mod delete;
pub(crate) use delete::*;

mod cursors;
pub(crate) use cursors::*;

mod keys;
pub(crate) use keys::*;

mod session;
pub(crate) use session::*;

mod raw_iter;
pub(crate) use raw_iter::*;
