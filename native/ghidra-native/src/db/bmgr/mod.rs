//! Native buffer-manager kernel (`BufferMgr` model) — L0 step 4, stage S1.
//!
//! This is a faithful port of
//! `Ghidra/Framework/DB/src/main/java/db/buffers/BufferMgr.java` restricted to
//! the state the buffer manager owns itself.  The Java layer keeps its
//! `DataBuffer` byte planes; this module owns the node graph, the index
//! providers, the checkpoint / redo stacks and the disk cache file.
//!
//! Spec: `docs/programdb/design/l0-buffermgr-recon.md` §2, §6.1, §9.
//!
//! ## Fidelity notes (deliberate, see the DA27 recon)
//!
//! * The in-memory LRU cache list is modelled exactly (`cacheHead`/`cacheTail`
//!   sentinels, `buffersOnHand`, `lowWaterMark`) and the disk cache file
//!   `ghidra<N>.cache` is written through [`super::bfile`] with the same
//!   `unloadCachedNode` / `loadCachedNode` rules.
//! * Parameters live in the *cache* file (BufferMgr.java:262-267 / 383-394) and
//!   are only copied into a saved file by `doSave`; nothing here writes the
//!   source file.
//! * `clear_checkpoints()` preserves the upstream `+1` drift bug
//!   (BufferMgr.java:585-588 vs :570).  Do not "fix" it.
//! * `save()` / `save_as()` are **not** implemented in S1: the save path needs
//!   the managed-file layering (and a cross-module buffer-file handle) that S1
//!   deliberately omits.  They fail with an explicit `IllegalState`, never with
//!   `todo!()`.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use super::bfile::{BufInfo, BufferFile};
use super::chained::ChainedBuffer;
use super::gbf::{GbfError, MINIMUM_BLOCK_SIZE};

/// BufferMgr.java:43.
pub const DEFAULT_BUFFER_SIZE: i32 = 16 * 1024;
/// BufferMgr.java:44.
pub const DEFAULT_CHECKPOINT_COUNT: i32 = 10;
/// BufferMgr.java:45.
pub const DEFAULT_CACHE_SIZE: i64 = 4 * 1024 * 1024;
/// BufferMgr.java:46.
pub const MINIMUM_CACHE_SIZE: i64 = 64 * 1024;
/// BufferMgr.java:48.
pub const CACHE_FILE_PREFIX: &str = "ghidra";
/// BufferMgr.java:49.
pub const CACHE_FILE_EXT: &str = ".cache";
/// BufferMgr.java:52 — sentinel node ids.
pub const HEAD: i32 = -1;
/// BufferMgr.java:53.
pub const TAIL: i32 = -2;
/// BufferMgr.java:136.
const INITIAL_BUFFER_TABLE_SIZE: i32 = 1024;
/// LocalBufferFile.java:93 — `BUFFER_PREFIX_SIZE`.
const BUFFER_PREFIX_SIZE: i32 = 5;

/// Upper bound on the byte planes `Bm` keeps for reuse (`pooled_planes`).
///
/// A plane is only pooled while it is *out of* the memory cache — i.e. between a
/// `copy_buffer_into`/`create_buffer` handing its bytes to the caller and the
/// matching `release_buffer` giving them back — so the number of planes that can
/// ever be in the pool is bounded by the concurrent in-flight calls, not by the
/// cache size.  The cap only exists to keep an idle manager small.
const MAX_POOLED_PLANES: usize = 8;

/// LocalBufferFile.getRecommendedBufferSize(int) (LocalBufferFile.java:1586).
///
/// Used by `gn_bmgr_open` when no source file is supplied (BufferMgr.java:216).
pub fn get_recommended_buffer_size(requested_buffer_size: i32) -> i32 {
    let mut size = requested_buffer_size.wrapping_add(BUFFER_PREFIX_SIZE) & -MINIMUM_BLOCK_SIZE;
    if size <= 0 {
        size = MINIMUM_BLOCK_SIZE;
    }
    size - BUFFER_PREFIX_SIZE
}

/* ------------------------------------------------------------------ *
 * Errors
 * ------------------------------------------------------------------ */

/// Error class, mirroring the Java exception kinds the ABI maps back
/// (recon §3.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BmErrorKind {
    /// `IOException`
    Io,
    /// `IllegalArgumentException`
    IllegalArg,
    /// `IllegalStateException` / `AssertException` / `AssertionError` /
    /// `UnsupportedOperationException`
    IllegalState,
    /// `ClosedException`
    Closed,
    /// `UnsupportedOperationException`
    Unsupported,
    /// `TaskMonitor` cancellation (`CancelledException`); never produced by the
    /// Java reference implementation, which throws `CancelledException` out of
    /// `monitor.checkCancelled()` — mapped to `GN_E_CANCELLED` (S3).
    Cancelled,
}

/// Error with the exact Java-parity message text.
#[derive(Debug, Clone)]
pub struct BmError {
    kind: BmErrorKind,
    message: String,
}

impl BmError {
    pub fn new(kind: BmErrorKind, message: impl Into<String>) -> Self {
        BmError {
            kind,
            message: message.into(),
        }
    }

    pub fn io(message: impl Into<String>) -> Self {
        BmError::new(BmErrorKind::Io, message)
    }

    pub fn illegal_arg(message: impl Into<String>) -> Self {
        BmError::new(BmErrorKind::IllegalArg, message)
    }

    pub fn illegal_state(message: impl Into<String>) -> Self {
        BmError::new(BmErrorKind::IllegalState, message)
    }

    pub fn closed(message: impl Into<String>) -> Self {
        BmError::new(BmErrorKind::Closed, message)
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        BmError::new(BmErrorKind::Unsupported, message)
    }

    /// Monitor cancellation (S3 save plane).
    pub fn cancelled() -> Self {
        BmError::new(BmErrorKind::Cancelled, "cancelled")
    }

    pub fn kind(&self) -> BmErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for BmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl From<GbfError> for BmError {
    /// Java maps every `IOException` from the buffer file layer to `GN_E_IO`
    /// (recon §3.5); `GbfError::Eof`/`Corrupt` are IO failures as well.
    fn from(e: GbfError) -> Self {
        match e {
            GbfError::Io(m) => BmError::io(m),
            GbfError::Eof(m) => BmError::io(m),
            GbfError::IllegalArg(m) => BmError::illegal_arg(m),
            GbfError::Corrupt(m) => BmError::io(m),
            GbfError::Cancelled => BmError::cancelled(),
        }
    }
}

type BmResult<T> = Result<T, BmError>;

impl Drop for Bm {
    fn drop(&mut self) {
        self.dispose();
    }
}

/* ------------------------------------------------------------------ *
 * IndexProvider (IndexProvider.java, 146 lines)
 * ------------------------------------------------------------------ */

/// Free-index allocator.  The stack order is load-bearing: `undo`/`redo` push
/// and pop ids and `get_free_indexes()` must reproduce the Java LIFO order.
#[derive(Debug, Clone, Default)]
pub struct IndexProvider {
    next_index: i32,
    /// `java.util.Stack<Integer>`: index 0 is the bottom of the stack.
    free_indexes: Vec<i32>,
}

impl IndexProvider {
    pub fn new() -> Self {
        IndexProvider {
            next_index: 0,
            free_indexes: Vec::new(),
        }
    }

    /// `IndexProvider(int indexCount, int[] freeIndexes)`.
    pub fn with_indexes(index_count: i32, free_indexes: &[i32]) -> Self {
        IndexProvider {
            next_index: index_count,
            free_indexes: free_indexes.to_vec(),
        }
    }

    /// `getIndexCount()`.
    pub fn index_count(&self) -> i32 {
        self.next_index
    }

    /// `getFreeIndexCount()`.
    pub fn free_index_count(&self) -> i32 {
        self.free_indexes.len() as i32
    }

    /// `allocateIndex()`.
    pub fn allocate_index(&mut self) -> i32 {
        match self.free_indexes.pop() {
            Some(i) => i,
            None => {
                let i = self.next_index;
                self.next_index += 1;
                i
            }
        }
    }

    /// The index [`IndexProvider::allocate_index`] would hand out next, without
    /// consuming it. Used to reject a still-live buffer view *before* an index
    /// is taken, so a rejected allocation cannot leak an index.
    fn peek_index(&self) -> i32 {
        match self.free_indexes.last() {
            Some(&i) => i,
            None => self.next_index,
        }
    }

    /// `allocateIndex(int index)` — true when `index` was free (or is new).
    pub fn allocate_index_at(&mut self, index: i32) -> bool {
        if index >= self.next_index {
            let mut i = self.next_index;
            while i < index {
                self.free_indexes.push(i);
                i += 1;
            }
            self.next_index = index + 1;
            return true;
        }
        // `Stack.remove(Integer.valueOf(index))` removes the *first* (bottom
        // most) occurrence, matching java.util.Vector.remove(Object).
        match self.free_indexes.iter().position(|&v| v == index) {
            Some(pos) => {
                self.free_indexes.remove(pos);
                true
            }
            None => false,
        }
    }

    /// `isFree(int index)`.
    pub fn is_free(&self, index: i32) -> bool {
        self.free_indexes.iter().any(|&v| v == index)
    }

    /// `freeIndex(int index)` — pushes without de-duplication, like Java.
    pub fn free_index(&mut self, index: i32) {
        self.free_indexes.push(index);
    }

    /// `truncate(int newIndexCnt)`.
    pub fn truncate(&mut self, new_index_cnt: i32) -> bool {
        if new_index_cnt >= self.next_index {
            return false;
        }
        self.next_index = new_index_cnt;
        self.free_indexes.retain(|&v| v < new_index_cnt);
        true
    }

    /// `getFreeIndexes()` — stack (LIFO) order, not sorted.
    pub fn free_indexes(&self) -> Vec<i32> {
        self.free_indexes.clone()
    }

    /// Replace the logical index extent while retaining the current free stack.
    fn restore_index_count(&mut self, count: i32) {
        if count >= self.next_index {
            self.next_index = count;
        } else {
            self.next_index = count;
            self.free_indexes.retain(|&index| index < count);
        }
    }
}

/* ------------------------------------------------------------------ *
 * BufferNode (BufferNode.java, 178 lines)
 * ------------------------------------------------------------------ */

/// Arena node handle.  Nodes are never moved out of the arena; a disposed node
/// is simply unlinked (the arena retains its slot, like a GC'd Java node).
pub type NodeId = usize;

/// One buffer version (BufferNode.java).
#[derive(Debug, Clone)]
pub struct Node {
    pub id: i32,
    pub checkpoint: i32,
    pub next_cached: Option<NodeId>,
    pub prev_cached: Option<NodeId>,
    pub next_version: Option<NodeId>,
    pub prev_version: Option<NodeId>,
    pub next_in_checkpoint: Option<NodeId>,
    pub prev_in_checkpoint: Option<NodeId>,
    /// Java `BufferNode.buffer` (the `DataBuffer` bytes), `None` while the
    /// buffer is locked by a caller.
    pub buffer: Option<Vec<u8>>,
    /// The `DataBuffer.empty` flag that travels with `buffer`
    /// (BufferMgr.java:971 `node.empty || buf.isEmpty()`).
    pub buf_empty: bool,
    pub disk_cache_index: i32,
    pub locked: bool,
    pub empty: bool,
    pub modified: bool,
    pub is_dirty: bool,
    pub snapshot_taken: [bool; 2],
    /// Monotonic stamp of the bytes this version holds. A page image cached
    /// outside BufferMgr is valid only while the current version's stamp is
    /// unchanged; every dirty release re-stamps, and undo/redo make a different
    /// (already stamped) version current.
    pub stamp: u64,
}

impl Node {
    fn new(id: i32, checkpoint: i32) -> Self {
        Node {
            id,
            checkpoint,
            next_cached: None,
            prev_cached: None,
            next_version: None,
            prev_version: None,
            next_in_checkpoint: None,
            prev_in_checkpoint: None,
            buffer: None,
            buf_empty: false,
            disk_cache_index: -1,
            locked: false,
            empty: false,
            modified: false,
            is_dirty: false,
            snapshot_taken: [false, false],
            stamp: 0,
        }
    }

    fn clear_snapshot_taken(&mut self) {
        self.snapshot_taken = [false, false];
    }
}

/// Cache statistics snapshot (`getCacheHits`/`getCacheMisses`/`getLowBufferCount`).
#[derive(Debug, Clone, Copy)]
pub struct CacheStats {
    pub hits: i64,
    pub misses: i64,
    pub low_water: i32,
    pub cache_size: i32,
    pub buffers_on_hand: i32,
}

/* ------------------------------------------------------------------ *
 * The buffer manager
 * ------------------------------------------------------------------ */

/// Live native buffer managers grouped by canonical source path.
///
/// A native table engine keeps a cross-operation page-image cache that is only
/// coherent while it is the single writer of the file (`l1-bplus-tree-design.md`
/// §15.1). Two managers over one file each hold their own memory cache, so a
/// write through one is invisible to the other's `mod_count`; the image cache
/// must therefore be off whenever the count exceeds one.
static SHARED_PATHS: LazyLock<Mutex<HashMap<PathBuf, Arc<AtomicUsize>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn lock<T>(cell: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|error| error.into_inner())
}

/// One manager's registration in [`SHARED_PATHS`]; released by `Bm::dispose`
/// (or, if a manager is dropped without disposal, by `Drop`).
struct PathShare {
    key: PathBuf,
    count: Arc<AtomicUsize>,
}

impl PathShare {
    /// Register `path` for a manager that is opening. Canonicalisation failures
    /// (e.g. a path that does not exist yet) fall back to the literal path so a
    /// later manager naming the same file still matches.
    fn register(path: &Path) -> PathShare {
        let key = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let count = {
            let mut paths = lock(&SHARED_PATHS);
            Arc::clone(
                paths
                    .entry(key.clone())
                    .or_insert_with(|| Arc::new(AtomicUsize::new(0))),
            )
        };
        count.fetch_add(1, Ordering::AcqRel);
        PathShare { key, count }
    }

    fn handles(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }
}

impl Drop for PathShare {
    fn drop(&mut self) {
        // Decrement and prune under the registry lock so a manager opening the
        // same file can never install a fresh counter between the two steps.
        let mut paths = lock(&SHARED_PATHS);
        match paths.get(&self.key) {
            Some(current) if Arc::ptr_eq(current, &self.count) => {
                if current.fetch_sub(1, Ordering::AcqRel) <= 1 {
                    paths.remove(&self.key);
                }
            }
            _ => {
                self.count.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
}

/// Native `BufferMgr` state (recon §2.3).
pub struct Bm {
    buffer_size: i32,
    max_checkpoints: i32,
    max_cache_size: i32,

    index_provider: IndexProvider,
    buffer_table: Vec<Option<NodeId>>,
    nodes: Vec<Node>,

    cache_head: NodeId,
    cache_tail: NodeId,
    cache_file: Option<BufferFile>,
    cache_file_path: PathBuf,
    cache_index_provider: IndexProvider,

    checkpoint_heads: Vec<NodeId>,
    redo_checkpoint_heads: Vec<NodeId>,
    baseline_checkpoint_head: NodeId,
    current_checkpoint_head: Option<NodeId>,
    current_checkpoint: i32,

    lock_count: i32,
    /// Transaction-scoped page pins (L1′ step 3). A pinned page stays locked in
    /// the cache and reports no page version, so an imaged page is served
    /// without a version lookup. `pin_limit == 0` disables the mode.
    pinned: HashMap<i32, u64>,
    pin_limit: usize,
    /// Pages handed to a caller as a zero-copy view (L1 zero-copy, branch
    /// l1/zerocopy). The plane is moved out of its node into this map while the
    /// caller reads and writes it in place: the `Vec`'s heap block does not move
    /// when the `Vec` itself is moved, so the pointer the caller was given stays
    /// valid until the page is released. The node is `locked` for the whole
    /// window and its `buffer` is `None`, exactly like `get_buffer`.
    views: HashMap<i32, Vec<u8>>,
    /// Open `ChainedBuffer` handles (C1, M1), keyed by the id of the chain's
    /// first node — the same id the Java shell holds in
    /// `ChainedBuffer.firstBufferId`.
    ///
    /// The handle lives here rather than in the FFI handle table so it cannot
    /// outlive the manager it walks: it caches the index/data id tables it read
    /// at open time, and those ids are only meaningful while this `Bm` is alive.
    /// [`Bm::try_dispose`] clears the map with the rest of the state.
    chained_handles: HashMap<i32, ChainedHandle>,
    /// Bumped whenever an operation may free or reuse buffer ids behind the
    /// handles' backs (`undo`, `redo`, recovery import, index-extent changes).
    /// A handle whose `epoch` no longer matches is refused instead of walking a
    /// stale id table; see [`Bm::with_chained`].
    chained_epoch: u64,
    /// Bumped on every flush so engine-local pin mirrors can reset without a
    /// second shared structure.
    pin_epoch: u64,
    mod_count: i64,
    /// Monotonic source of [`Node::stamp`] values. A cached page image is valid
    /// only while the page's current stamp still matches the one it recorded.
    page_clock: u64,
    cache_size: i32,
    buffers_on_hand: i32,
    free_buffers: Vec<Vec<u8>>,
    /// Spare `buffer_size` planes lifted out of the memory cache by
    /// [`Bm::copy_buffer_into`], waiting to be filled by the next
    /// [`Bm::release_buffer`] instead of allocating a fresh `Vec` per call.
    pooled_planes: Vec<Vec<u8>>,
    /// A page plane handed over by [`Bm::release_buffer_owned`] and consumed by
    /// the `plane_from` of that same release, so a whole-page dirty return does
    /// not copy the node's bytes into a pooled plane.
    pending_owned_plane: Option<Vec<u8>>,
    cache_hits: i64,
    cache_misses: i64,
    low_water_mark: i32,

    corrupted_state: bool,
    modified_since_snapshot: bool,
    has_non_undoable_changes: bool,

    /// G2 (A04): same-thread transaction nesting. `0` means no transaction is
    /// open. A `begin` inside a `begin` only raises the count; the checkpoint
    /// boundary is crossed once, when the count falls back to zero.
    txn_depth: i64,
    /// `mod_count` when the outermost `begin` ran — Java
    /// `DBHandle.txStartingModCount` (`DBHandle.java:489`). Compared with the
    /// live count by [`Bm::txn_is_changed`], so a write that was refused still
    /// reports a change.
    txn_starting_mod_count: i64,
    /// Java `DBHandle.cachedChangedState` (`DBHandle.java:566-569`): refreshed
    /// whenever a transaction boundary completes, so `is_changed` outside a
    /// transaction answers from the last boundary instead of re-deriving it.
    txn_cached_changed: bool,
    /// G6 (A13): the row-level event queue of this manager. It lives here, not
    /// on a table handle, so one manager's events survive across table handles
    /// and are read through the `gn_event_*` exports on the `gn_handle bm` that
    /// G2 transactions already use (design §1.3).
    pub(crate) events: crate::db::events::EventQueue,

    source: Option<BufferFile>,
    source_path: Option<PathBuf>,
    /// Registration of `source_path` in [`SHARED_PATHS`]; `None` for an
    /// in-memory cache manager with no source file, and cleared by
    /// `Bm::dispose` so a disposed manager stops counting as open.
    share: Option<PathShare>,
    disposed: bool,
    #[cfg(test)]
    cache_write_fail_at: Option<usize>,
    #[cfg(test)]
    recovery_cache_writes: usize,
    #[cfg(test)]
    fail_next_dirty_release_after_io: bool,
    #[cfg(test)]
    fail_next_delete_after_io: bool,
}

fn new_cache_path() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!(
        "{}{}_{}_{}{}",
        CACHE_FILE_PREFIX,
        std::process::id(),
        n,
        nanos,
        CACHE_FILE_EXT
    ))
}

/// One open chained-buffer handle (C1, M1).
///
/// `refs` counts the owners of the handle. Java has no exclusive open: several
/// `ChainedBuffer` objects may be built over one `firstBufferId` (an editor and
/// a tree walker, say) and they must keep working, so `gn_chained_open` on an
/// already-open id bumps `refs` instead of failing, and the id tables are
/// shared — every owner walks the same chain, which is also what makes the
/// object model safe (no owner can diverge from another). The last
/// `gn_chained_close` drops the handle.
struct ChainedHandle {
    chained: ChainedBuffer,
    /// Live owners; `>= 1` for a registered handle.
    refs: u32,
    /// `Bm::chained_epoch` when the id tables were read.
    epoch: u64,
    /// The chain's first node was freed under the handle (`delete_buffer`, or a
    /// recovery import that recycled the id), so the tables cannot be trusted.
    expired: bool,
}

impl Bm {
    /* -------------------------------------------------------------- *
     * Construction / teardown
     * -------------------------------------------------------------- */

    /// Collapsed form of the four Java constructors (recon §6.1):
    /// `source_path = None` behaves like `BufferMgr(BufferFile sourceFile, ...)`
    /// with `sourceFile == null` (BufferMgr.java:213-217); with a source the
    /// requested buffer size is ignored and the source size is used
    /// (BufferMgr.java:211).
    pub fn open(
        source_path: Option<&Path>,
        requested_buffer_size: i32,
        approx_cache_size: i64,
        max_undos: i32,
    ) -> BmResult<Bm> {
        let mut source: Option<BufferFile> = None;
        let mut index_provider = IndexProvider::new();
        let mut buffer_size = requested_buffer_size;
        let mut table_size = INITIAL_BUFFER_TABLE_SIZE;

        if let Some(p) = source_path {
            let src = BufferFile::open(p, true)?;
            let cnt = src.index_count();
            index_provider = IndexProvider::with_indexes(cnt, src.get_free_indexes());
            table_size = cnt + INITIAL_BUFFER_TABLE_SIZE;
            buffer_size = src.buffer_size() as i32;
            source = Some(src);
        } else {
            buffer_size = get_recommended_buffer_size(buffer_size);
        }

        // BufferMgr.java:220.
        let max_checkpoints = if max_undos < 1 {
            DEFAULT_CHECKPOINT_COUNT
        } else {
            max_undos + 1
        };
        // BufferMgr.java:223-225.
        let approx_cache_size = if approx_cache_size < MINIMUM_CACHE_SIZE {
            MINIMUM_CACHE_SIZE
        } else {
            approx_cache_size
        };
        let max_cache_size = if buffer_size > 0 {
            (approx_cache_size / buffer_size as i64) as i32
        } else {
            0
        };

        // Registered for `Bm::open`; `Bm::dispose` releases it (and `Drop`
        // releases it if the manager is never disposed).
        let share = source_path.map(PathShare::register);
        let mut bm = Bm {
            buffer_size,
            max_checkpoints,
            max_cache_size,
            index_provider,
            buffer_table: vec![None; table_size.max(0) as usize],
            nodes: Vec::new(),
            cache_head: 0,
            cache_tail: 0,
            cache_file: None,
            cache_file_path: PathBuf::new(),
            cache_index_provider: IndexProvider::new(),
            checkpoint_heads: Vec::new(),
            redo_checkpoint_heads: Vec::new(),
            baseline_checkpoint_head: 0,
            current_checkpoint_head: None,
            // JavaBufferMgr.java:67 — `private int currentCheckpoint = -1;`.
            // startCheckpoint() pre-increments (JavaBufferMgr.java:1250), so the
            // baseline installed by the constructor is checkpoint **0** and
            // isChanged()'s `currentCheckpoint != 0` test (JavaBufferMgr.java:1237)
            // reports false on a fresh manager.
            current_checkpoint: -1,
            lock_count: 0,
            pinned: HashMap::new(),
            pin_limit: 0,
            views: HashMap::new(),
            chained_handles: HashMap::new(),
            chained_epoch: 0,
            pin_epoch: 0,
            mod_count: 0,
            page_clock: 0,
            cache_size: 0,
            buffers_on_hand: 0,
            free_buffers: Vec::new(),
            pooled_planes: Vec::new(),
            pending_owned_plane: None,
            cache_hits: 0,
            cache_misses: 0,
            low_water_mark: 0,
            corrupted_state: false,
            modified_since_snapshot: false,
            has_non_undoable_changes: false,
            txn_depth: 0,
            txn_starting_mod_count: 0,
            txn_cached_changed: false,
            events: crate::db::events::EventQueue::new(),
            source,
            source_path: source_path.map(|p| p.to_path_buf()),
            share,
            disposed: false,
            #[cfg(test)]
            cache_write_fail_at: None,
            #[cfg(test)]
            recovery_cache_writes: 0,
            #[cfg(test)]
            fail_next_dirty_release_after_io: false,
            #[cfg(test)]
            fail_next_delete_after_io: false,
        };

        // JavaBufferMgr.java:234-237 — "Setup baseline - checkpoint 0":
        // startCheckpoint() pre-increments -1 to 0, then the head it installed
        // becomes the baseline and the current head is cleared.
        bm.start_checkpoint();
        let baseline = match bm.current_checkpoint_head {
            Some(h) => h,
            None => return Err(BmError::io("BufferMgr initialization failed")),
        };
        bm.baseline_checkpoint_head = baseline;
        bm.current_checkpoint_head = None;

        bm.initialize_cache()?;
        Ok(bm)
    }

    /// BufferMgr.java:237-274.
    fn initialize_cache(&mut self) -> BmResult<()> {
        if self.lock_count != 0 {
            return Err(BmError::io(
                "Unable to re-initialize buffer cache while in-use",
            ));
        }

        self.delete_cache_file();

        // Memory cache sentinels.
        self.cache_head = self.new_node(HEAD, -1);
        self.cache_tail = self.new_node(TAIL, -1);
        let (head, tail) = (self.cache_head, self.cache_tail);
        self.nodes[head].next_cached = Some(tail);
        self.nodes[tail].prev_cached = Some(head);

        self.cache_size = 0;
        self.buffers_on_hand = 0;

        // Disk cache file: `<temp>/ghidra<N>.cache`.
        self.cache_file_path = new_cache_path();
        self.cache_file = Some(BufferFile::create(&self.cache_file_path, self.buffer_size)?);
        self.cache_index_provider = IndexProvider::new();

        // BufferMgr.java:261-267 — parameters live in the cache file.
        let params: Vec<(String, i32)> = match &self.source {
            Some(src) => src
                .param_names()
                .into_iter()
                .filter_map(|n| src.get_param(&n).map(|v| (n, v)))
                .collect(),
            None => Vec::new(),
        };
        if !params.is_empty() {
            let cache = match self.cache_file.as_mut() {
                Some(c) => c,
                None => return Err(BmError::io("Cache file closed")),
            };
            for (name, value) in params {
                cache.set_param(&name, value)?;
            }
        }

        self.reset_cache_stats();
        Ok(())
    }

    /// `BufferMgr.dispose()` / `dispose(false)` — full teardown, idempotent.
    /// The cache file is always deleted (BufferMgr.java:414-430).
    ///
    /// A page still handed out as a zero-copy view is a caller bug: the plane
    /// lives in `views`, so tearing the manager down frees the memory the caller
    /// was given a pointer into. The teardown still runs — the cache file, the
    /// source handle and the `SHARED_PATHS` registration must be released even
    /// when the caller is faulty, and a `Drop` cannot report — but the misuse is
    /// *reported* instead of being swallowed, so an FFI caller sees
    /// `GN_E_ILLEGAL_STATE` rather than silently keeping a dangling
    /// `MemorySegment`. `corrupted_state` is left untouched and `lock_count`
    /// ends at zero, exactly like the ordinary teardown.
    pub fn try_dispose(&mut self) -> BmResult<()> {
        if self.disposed {
            return Ok(());
        }
        // `min()` keeps the reported id deterministic across runs; `HashMap`
        // iteration order would make the message (and any test asserting on it)
        // depend on the hasher seed.
        let unreleased_view = self.views.keys().copied().min();
        self.disposed = true;
        // A disposed manager is no longer open on its source file, so release
        // the SHARED_PATHS registration now instead of waiting for the `Bm` to
        // drop. Other owners keep a strong `Arc<Mutex<Bm>>` alive (the
        // thread-local OpJournal pool keeps the last manager used), and a
        // registration that outlives disposal makes the next manager opening
        // the same file see `shared_handle_count() > 1` — which makes
        // NativeTableStorage fall back to the Java table.
        self.share = None;
        self.has_non_undoable_changes = false;
        self.pinned.clear();
        self.pin_epoch = self.pin_epoch.wrapping_add(1);
        self.delete_cache_file();
        if let Some(mut src) = self.source.take() {
            if !src.is_read_only() {
                let _ = src.close();
            }
        }
        self.buffer_table.clear();
        self.checkpoint_heads.clear();
        self.redo_checkpoint_heads.clear();
        self.current_checkpoint_head = None;
        self.baseline_checkpoint_head = 0;
        // Open chained-buffer handles go with the nodes they point at. Unlike a
        // view there is nothing to report: a `ChainedBuffer` holds no raw
        // pointer, has no `Drop`, and every write it made already went through
        // `release_buffer`, so dropping the handles only frees their id tables.
        // A later `gn_chained_*` call on the same manager fails in `with_bm`
        // with `GN_E_CLOSED` before it can reach a stale id.
        self.chained_handles.clear();
        self.nodes.clear();
        self.pooled_planes.clear();
        // Views last: their planes are the only memory a caller was given a raw
        // pointer into, so they are released only after everything else is torn
        // down, and a live one is reported (see `unreleased_view`).
        self.views.clear();
        self.cache_head = 0;
        self.cache_tail = 0;
        self.lock_count = 0;
        match unreleased_view {
            Some(id) => Err(BmError::illegal_state(format!("Buffer in use: {}", id))),
            None => Ok(()),
        }
    }

    /// Infallible form of [`Bm::try_dispose`], used by `Drop` and by callers
    /// that cannot report. Misuse (a live zero-copy view) is not observable
    /// here; use `try_dispose` when the verdict matters.
    pub fn dispose(&mut self) {
        let _ = self.try_dispose();
    }
}

mod chained;

mod api;

mod cache;

mod buffers;

mod checkpoint;

mod recovery;

mod cleanup;
pub use cleanup::*;

#[cfg(test)]
mod tests;
