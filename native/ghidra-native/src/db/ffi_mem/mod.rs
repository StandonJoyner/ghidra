//! `gn_mem_*` C ABI — LS-1 mem M1: the memory-block image mirror.
//!
//! `MemoryBlockDB` splits one block into an ordered run of sub-blocks, each
//! living at a within-block offset over its own chain ([`super::mem`]). At open
//! time — and after every structural change — Java pushes that image down here,
//! so the read path can resolve `(block, offset, len)` to `(chain, chain_offset,
//! len)` segments without Java ever walking the sub-block table again. This
//! module carries the image in, serves reads out of it ([`gn_mem_get_into`]), and
//! reports the `FileBytes` bytes it served ([`gn_mem_file_bytes_hits`]).
//!
//! # Handles
//!
//! The handle is the **full** `gn_bmgr` handle, `bm: u64` — the same argument
//! [`gn_chained_open`] takes, not a projection of it. Nothing here decomposes it:
//! validity is decided by the existing buffer-manager handle table through
//! `with_bm`, which refuses an unknown slot or a stale generation with
//! `GN_E_BAD_HANDLE`, a closed manager with `GN_E_CLOSED`, and a disposed one
//! (the tombstone left by `gn_bmgr_close`) with `GN_E_BAD_HANDLE` again
//! (`ffi_bmgr::lookup_cell`, `with_bm`). Every one of those refusals is this
//! module's `-1`, so the mem ABI never has to know how a handle is encoded and a
//! future change to the encoding cannot silently address the wrong manager.
//!
//! # Storage
//!
//! One [`MemStore`] per manager handle: the block images keyed by block id, plus
//! the `FileBytes` hit counter Task 3 publishes. The images live here rather than
//! in [`super::bmgr::Bm`] because the manager kernel is frozen for this milestone
//! (and must not learn about `MemoryBlockDB`'s layout), so the store is anchored
//! to the manager only through the handle it arrived on.
//!
//! The registry is keyed by the whole `u64` handle, and keys are never reused
//! because slots are not: `insert_bm` hands out `table.next_index` and increments
//! it monotonically (`ffi_bmgr.rs:180-199`), so a closed or disposed manager's
//! slot is never given to another manager. The generation half is the constant
//! `1` today (`ffi_bmgr.rs:184`), so key uniqueness rests on the slot alone;
//! **if slot reuse is ever introduced, the generation must start incrementing in
//! the same change**, otherwise two managers would share one store. Because
//! nothing is reclaimed, a store outlives its manager: the registry grows for the
//! life of the process, linearly in the number of `gn_bmgr_open` calls and, per
//! open, in the number of sub-blocks of the whole database
//! (`O(opens × sub-blocks)`). M1 accepts that growth because it is not a
//! cross-talk hazard — no key is ever reused, so a dead entry can only be garbage
//! that no later call can reach.
//!
//! # Chain ownership
//!
//! `Bm::with_chained` does **not** open a chain: it removes an entry from the
//! manager's handle table and fails with `IllegalState("Chained buffer not
//! open")` when there is none (`bmgr.rs:946-964`). A read therefore cannot rely
//! on the Java `ChainedBuffer` having opened its own handle first, so this store
//! owns what it is given (R14). On `attach`/`reload` it takes exactly one owner
//! reference per distinct chain id of the image — `Buffer` and `FileBytes` both
//! read through a chain the image names, so both are collected — `Bm::chained_ref`
//! (`bmgr.rs:863`) when a live handle already exists, otherwise
//! `ChainedBuffer::open` plus `Bm::chained_register` (`bmgr.rs:829`, which starts
//! the handle at `refs = 1`) — and records those ids in [`MemStore::owned`], so
//! `detach` and `reload` can drop exactly the references they took through
//! `Bm::chained_close` (`bmgr.rs:986`, idempotent). A chain it cannot open is
//! recorded in [`MemStore::unavailable`] instead: the image stays attached (Java
//! can still serve those bytes on its own path) but a read that would need that
//! chain is refused with `-13` before it writes, which makes the failure
//! deterministic instead of a mid-copy surprise (R15).
//!
//! Disposing the manager needs no hook here: the handle table lives in the `Bm`
//! and every chain registered in it dies with the manager, so the references
//! this store took go away with the rest. The only thing left behind is the
//! [`MemStore`] itself, which is unreachable garbage for the reason above.
//!
//! # Reads
//!
//! [`gn_mem_get_into`] is one call for a whole block-relative range: resolve it
//! into spans ([`BlockImage::resolve`]), decide whether every span can be served,
//! then copy span by span straight into the caller's buffer (no intermediate
//! `Vec<u8>` — the point of the slice is that the batch read costs one copy, the
//! same as Java's `ChainedBuffer` loop).
//!
//! * The block end clamps silently, like `MemoryBlockDB`'s `Math.min` (design D6):
//!   `offset >= block_len` writes nothing and returns `0`, and a request that
//!   overruns the end returns the tail length. Nothing here throws
//!   `IndexOutOfBoundsException`; Java synthesizes it from the short count when
//!   its own API promises one (R3).
//! * A `FileBytes` sub-block is served (ABI v1.1): its segment is copied from
//!   the layer's `originalBuffers[layer]` chain at `chain_base + within-block
//!   offset`, and the bytes produced that way are added to
//!   [`MemStore::file_bytes_hits`] (design D4: the counter is the only way "we
//!   think we covered it" stops being an assumption). A range that runs over two
//!   layers arrives as two segments with their own `chain_base`, so the read
//!   crosses them without knowing that layers exist.
//! * A read whose span set touches a mapped sub-block with **no
//!   registration** writes **nothing** and returns `-12` (R9, OQ-9①), without
//!   being counted, since mapped spans are not `FileBytes`. Since C5c a
//!   *registered* mapped span is served through its record (source read
//!   recurses into the source block's own plan); the `-12` gate is decided
//!   after the `FileBytes` accounting, so a request that touches both is
//!   counted for what it would have served and then refused whole.
//! * A read that needs a chain this store could not open when the image
//!   arrived ([`MemStore::unavailable`], R15) is `-13` and writes nothing: the
//!   bytes are this block's, native just cannot reach them right now, and a
//!   deterministic refusal is worth more than a mid-copy surprise.
//! * `-1`, `-2` and `-12` are all decided before the first byte moves, so none of
//!   those codes can come back with a half-written destination. `-13` is the one
//!   code that can: a chain that was openable when the image arrived may die
//!   before the copy reaches its span, and that is discovered span by span. The
//!   Java side treats `out` as undefined for `-13` and re-reads the range; the
//!   alternative (opening every chain before every call) would cost a second open
//!   per span and still not close the window, because the chain can die right
//!   after the check as well.
//! * Argument errors are decided before the clamp, so the `0` that
//!   `offset >= block_len` returns only happens once the arguments are legal — an
//!   unattached block id is `-2` even when the offset is past the block end.
//!
//! `out` must be 8-byte aligned (`align_of::<u64>()`) when `len > 0`: the count is
//! an `i64` and the destination the Java side passes is an `Arena` segment, so the
//! alignment is already there, and checking it turns a silently slow or UB-adjacent
//! copy into `-2`. Chain offsets are `i32` in both layers (R10): a span whose
//! `chain_offset` does not fit cannot be served by any `ChainedBuffer`, so it is
//! `-12` — the bytes are this block's, this path just cannot reach them — not a
//! truncated read and not a bad argument. That check runs after the `FileBytes`
//! accounting on purpose: otherwise a read of a block above 2 GiB would lose its
//! coverage count.
//!
//! There is a deliberate window between the two locks: [`check_handle`] releases
//! the manager (`with_bm`'s per-handle mutex) before [`stores`] is taken, so a
//! concurrent `gn_bmgr_close` can land in between and the image is then stored
//! under a handle that is already dead. That is harmless by construction — the
//! entry becomes unreachable garbage (see above) and can never serve a read for a
//! different manager — and it is why the "validate first, then store" order is
//! kept instead of holding both locks at once.
//!
//! # Error codes
//!
//! `0` success, `-1` invalid handle, `-2` illegal argument, `-12` the requested
//! bytes are not served by this path (a mapped sub-block, or a segment deeper
//! than `i32` can address), `-13` this manager cannot serve them right now (it is
//! closed, or the chain is not openable or died after the image arrived).
//! Postcondition: `-1`, `-2` and `-12` never touch the destination; `-13` may
//! leave a written prefix, so the Java side must treat `dst` as undefined for it
//! (R13).
//!
//! The handle is checked **first**, so a bad handle is never reported as a bad
//! argument. A Rust panic (which must not cross the boundary) still maps to the
//! crate-wide `GN_E_INTERNAL` (-101) through `ffi_body!`; that is the only other
//! code the lifecycle entry points can return. [`gn_mem_get_into`] returns a byte
//! count instead of `0`, and widens that same -101 into the count's `i64`.
//!
//! These codes are a namespace of their own and they collide by value with the
//! crate-wide table: `-1` is also `GN_E_IO`, `-2` is also `GN_E_EOF` and `-12` is
//! also `GN_E_NO_SUCH_ELEMENT` (`ffi_bmgr.rs:27-31`). The Java shell therefore
//! has to translate per entry point (`gn_mem_*` → "bad handle" / "bad argument" /
//! "not in this block" / "native cannot serve it right now") and must **not** run
//! `gn_last_error` through the generic `GN_E_IO` / `GN_E_EOF` description
//! mapping, which would report a stale manager as an I/O failure. `-13` happens
//! to be unused by the crate-wide table today, which is a convenience, not a
//! contract: the shell still translates by entry point. That is also why no crate
//! error code may leak out of this module: a chain that cannot serve its span is
//! reported as `-13`, never as the kernel's `GN_E_ILLEGAL_STATE`.

//!
//! An empty image (`count == 0`) is legal and describes a zero-length block,
//! which is what `MemoryBlockDB` creates for a block whose sub-block list is
//! empty; `subs` is ignored entirely in that case, so a non-NULL array with
//! `count == 0` is accepted and nothing is read. A `count > 0` with a NULL array,
//! an unparseable `kind`, or a layout [`BlockImage::new`] rejects (hole, overlap,
//! non-positive `byte_len`, first offset not 0) is `-2`. Three further arguments
//! are rejected as `-2` because this ABI cannot read them safely: a negative
//! `count` (only `0` is the legal empty image), a `count` above [`MAX_SUBS`]
//! (checked before the array is touched, so a corrupt count can never make this
//! module read past the caller's buffer), and an array address that is not a
//! multiple of [`GnMemSub`]'s alignment.

use std::collections::{BTreeSet, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;
use std::sync::{LazyLock, Mutex, MutexGuard};

use super::address_map;
use super::chained::ChainedBuffer;
use super::events::{
    encode_mem_address, GnMemEventDetail, GN_EVENT_NO_KEY, GN_EV_MEM_BYTES_CHANGED,
};
use super::ffi_bmgr::{ffi_body, with_bm};
use super::mem::{BlockImage, Span, SubBlock, SubKind};
use super::mem_mapped::{validate_record, GnMemMappedSub};
use super::table::{self, Bounds, Direction};
// `ffi_body!` expands to `catch_unwind` / `AssertUnwindSafe` / `set_err` /
// `GN_E_INTERNAL` at the *call* site, so this module names them itself.
use crate::{set_err, GN_E_INTERNAL, GN_OK};

/// The handle does not resolve to a live buffer manager.
const GN_MEM_BAD_HANDLE: i32 = -1;
/// An argument is illegal: bad count/pointer pair, unknown `kind`, bad layout.
const GN_MEM_ILLEGAL_ARG: i32 = -2;
/// The bytes are not served by this path: they live in a mapped sub-block, or in
/// a segment whose position is deeper than a `ChainedBuffer` offset can address
/// (R9, R10). Never written, and never counted as a coverage hit for mapped
/// spans.
///
/// Deliberately not `-3..-8`: those values are `GN_E_CLOSED`,
/// `GN_E_ILLEGAL_ARG`, `GN_E_NO_SUCH_ELEMENT`, `GN_E_CANCELLED`,
/// `GN_E_ILLEGAL_STATE` and `GN_E_FILE_NOT_FOUND` in the crate-wide table, and
/// the mem ABI's Java shell must not have to tell two meanings of `-5` apart.
const GN_MEM_NOT_IN_BLOCK: i32 = -12;
/// This manager cannot serve the request right now: it is closed, or a chain the
/// image names (`Buffer` or `FileBytes`) is not openable or has died since the
/// image arrived (R13).
///
/// Distinct from `-12` on purpose. `-12` means "this path does not serve those
/// bytes", which is a statement about the block and never writes; `-13` means
/// "they are this block's bytes but native cannot reach them at the moment",
/// which can only be discovered span by span and therefore may leave a written
/// prefix. Java re-reads the range on its own path for both, but it must not
/// report the second one as a mapped coverage hole — that would hide a real
/// "native is not serving what it should" failure inside the metric that is
/// supposed to prove the opposite.
const GN_MEM_UNAVAILABLE: i32 = -13;

/// Alignment the destination buffer must have for [`gn_mem_get_into`].
///
/// The ABI hands back an `i64` count and copies in machine words, and the Java
/// side passes an `Arena`-allocated segment (maximally aligned by construction),
/// so this rejects only a caller that spliced the destination out of something
/// else — the case where a torn or shifting pointer would go unnoticed.
const OUT_ALIGN: usize = std::mem::align_of::<u64>();

/// Upper bound on the sub-block count one block may push down (1 Mi entries, far
/// above any real block: the largest Java block is a few GB, i.e. at most a
/// handful of 4 GiB-sized spans). Checked before the array is read, so a corrupt
/// or hostile `count` cannot walk past the caller's buffer.
const MAX_SUBS: usize = 1 << 20;

/// One sub-block as it crosses the ABI, laid out for a Java `Arena`-allocated
/// array of structs (`#[repr(C)]`: size 32, align 8, `kind` at 0, `chain_id` at
/// 4, `byte_len` at 8, `block_offset` at 16 and `chain_base` at 24).
///
/// Every member sits at its natural offset, so the struct has no implicit
/// padding for the Java side to guess at — the ABI v1.1 (`0x00010001`) bump
/// widened `kind` from a `u8` plus three hand-written `pad` bytes to a `u32`,
/// which keeps `chain_id` at 4 without a pad field, and appended `chain_base`.
/// `byte_len` stays an `i64`: narrowing it to the `u32` the widening sketch
/// listed would cap one sub-block at 4 GiB and either truncate or refuse a
/// larger block's span, a semantic change this bump does not need.
///
/// `kind` is the persisted `V3_SUB_TYPE_COL` value — `0 = BitMapped`,
/// `1 = ByteMapped`, `2 = Buffer`, `3 = Uninitialized`, `4 = FileBytes`
/// (`MemoryMapDBAdapterV3.java:54-58`), the same order as [`SubKind`]'s
/// discriminants. A value outside `0..=4` is refused by the decoder instead of
/// being truncated to a byte first.
///
/// `chain_base` is where this sub-block's window starts inside the chain it
/// names: `0` for a `Buffer` or `Uninitialized` sub-block, the `fileBytesOffset`
/// for a `FileBytes` segment (Java cuts a range that spans layers into one
/// segment per layer, and each segment restarts at its own offset), and the
/// mapped block's own offset for the mapped kinds. [`BlockImage::resolve`]
/// re-bases every span onto it, so a reader only ever sees
/// `chain_offset = chain_base + (block offset - block_offset)`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnMemSub {
    pub kind: u32,
    pub chain_id: i32,
    pub byte_len: i64,
    pub block_offset: u64,
    pub chain_base: u64,
}

/// One `FileBytes` layer as it crosses the ABI (U5), laid out for a Java
/// `Arena`-allocated array of structs (`#[repr(C)]`: size 24, align 8, `layer`
/// at 0, `original_chain_id` at 4, `layered_chain_id` at 8, `layer_size` at 16 —
/// the four bytes at 12..16 are implicit padding, never read, and what the Java
/// side zeroes along with the rest of its `Arena` segment).
///
/// `original_chain_id` is the id the block image names for that layer's segments
/// (the chain the read path serves from, and the one a layered write must never
/// touch); `layered_chain_id` is the chain a write goes to; `layer_size` is the
/// layer length — the length of both chains, and the window a segment's
/// `chain_base + len` must fit inside (Java `FileBytes` layers are all equal to
/// `buffers[0].length()`, `FileBytesAdapterV0.java:153-159`).
///
/// The records are **mirror state**, not image state: they are pushed after
/// [`gn_mem_attach`] and dropped by a replace/detach of the image. A block whose
/// shell has not pushed them keeps refusing `FileBytes` writes with `-12`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GnMemFileBytesChain {
    pub layer: i32,
    pub original_chain_id: i32,
    pub layered_chain_id: i32,
    pub layer_size: i64,
}

/// Upper bound on the layer records one block may carry: 65536 layers, far
/// above the handful a program database has, checked before the array is read so
/// a corrupt `count` cannot walk past the caller's buffer.
const MAX_FILE_BYTES_LAYERS: usize = 1 << 16;

/// The block images one manager handle carries.
///
/// `images` is keyed by Java's block id (`MemoryBlockDB` id); [`gn_mem_attach`]
/// and [`gn_mem_reload`] replace an existing entry rather than accumulating one.
/// `file_bytes_hits` counts the bytes that fell on a `FileBytes` sub-block; only
/// the read path (Task 3) touches it, and it is per handle because the Java
/// counter `memFileBytesHits` is per program database.
///
/// `owned` and `unavailable` are the chain bookkeeping from R14/R15, also keyed
/// by block id so a `detach`/`reload` can give back exactly what that block's
/// image took: `owned` is the set of chain ids (`Buffer` and `FileBytes` alike)
/// this store holds one owner reference for, `unavailable` the set it could not
/// open. Both are empty for most blocks — only images that name a chain acquire
/// anything, and a store whose chains are all openable carries no `unavailable`
/// entry at all.
/// Kernel-side sources for the mirror metadata the Java shell no longer
/// pushes (C2h): the sub-block V3 table root, the `FileBytes` table root, an
/// address-map snapshot and the rank/space-id pairing that turns decoded
/// addresses into Java space ids.
///
/// The roots are read through the kernel's own table engine on the same
/// buffer manager. They are roots (not handles) so the read also works when
/// the Java shell is on its Java table backend; only the buffer manager has to
/// be the native one for the rows to be visible here.
#[derive(Debug, Clone)]
pub struct MemSources {
    pub subs_root: i32,
    pub file_bytes_root: i32,
    pub address_map: Option<super::address_map::Store>,
    pub space_ids: Vec<i32>,
    pub special_ids: [i32; 7],
}

#[derive(Debug, Default)]
pub struct MemStore {
    pub images: HashMap<i32, BlockImage>,
    pub file_bytes_hits: u64,
    pub owned: HashMap<i32, BTreeSet<i32>>,
    pub unavailable: HashMap<i32, BTreeSet<i32>>,
    /// Monotonic counter bumped by every mirror mutation (attach, reload,
    /// detach of an attached block, and the initialized-projection pushes
    /// below). The initialized-projection reader compares it across a
    /// count/fetch pair and retries when it moved, the same pattern the
    /// table engine's `view_epoch` uses for `gn_table_mod_count` (DA114).
    pub generation: u64,
    /// Per-block address facts for the initialized projection (DA123 route C):
    /// the space and base offset Java pushes with `gn_mem_set_block_addr`.
    pub block_addr: HashMap<i32, BlockAddrInfo>,
    /// Per-block opaque long-key ranges, one `(key_lo, key_hi)` pair per
    /// sub-block entry, aligned with the image's block-offset order. Java
    /// computes them with its single `AddressMapDB` implementation; the
    /// kernel only stores, sorts and compares them, never derives a key.
    /// Cleared whenever `put_image`/`detach` replaces or drops the image, so
    /// a block whose keys were not re-pushed is absent from the projection
    /// rather than served with stale ranges.
    pub span_keys: HashMap<i32, Vec<(i64, i64)>>,
    /// Per-block `FileBytes` chain records (U5): one entry per layer, in
    /// ascending layer order, pushed by the shell with
    /// [`gn_mem_set_file_bytes_chains`] after the image arrives. An entry pairs
    /// the layer's *original* chain (the one the image names and the read path
    /// shadows) with its *layered* chain (where a write lands) and the layer
    /// length both are validated against. Absent for any block whose shell has
    /// not pushed records: every `FileBytes` write there stays `-12` (R2), and a
    /// read stays served from the original chain alone.
    ///
    /// Cleared by `put_image` and `detach`, so a block whose image was replaced
    /// never writes through a record that described the old layout.
    pub file_bytes_chains: HashMap<i32, Vec<GnMemFileBytesChain>>,
    /// Per-block mapped sub-block registrations (T1 LS-1 C5a): the A11 mapped
    /// semantics the shell pushes with `gn_mem_mapped_register` after the
    /// image arrives, one record per mapped sub-block in the block's list.
    /// Mirror state like `file_bytes_chains`: cleared by `put_image` and
    /// `detach`, so a block whose image was replaced never resolves through a
    /// registration that described the old layout. This module only stores
    /// the records; `db::mem_mapped` owns the mapping arithmetic.
    pub mapped: HashMap<i32, Vec<crate::db::mem_mapped::GnMemMappedSub>>,
    /// Sources used to derive the mirror records at image commit time.
    /// `None` until the shell binds them; an unbound store keeps every
    /// pre-C2h refusal and never invents metadata.
    pub sources: Option<MemSources>,
    /// Per-block stamp of the current image, plus the counter that hands one
    /// out. A derivation runs outside the registry lock (it reads tables and
    /// opens chains), so it carries the stamp of the image it read and the
    /// apply step refuses to write records for an image that was replaced in
    /// the meantime.
    pub image_epoch: HashMap<i32, u64>,
    pub next_image_epoch: u64,
}

/// Address facts of one block for [`gn_mem_initialized_iter`]: which space
/// the block lives in, the space offset of its first byte, and its
/// permissions packed as `read=1 | write=2 | execute=4`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockAddrInfo {
    pub space_id: u32,
    pub base_offset: i64,
    pub perm: u8,
}

/// The stores, one per live manager handle (keyed by the whole `u64` handle).
///
/// Process-wide, like the buffer-manager handle table: the Java side holds one
/// manager for the life of a program database and its block images must outlive
/// every individual call.
static STORES: LazyLock<Mutex<HashMap<u64, MemStore>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Take the store registry, recovering from a poisoned mutex (a panic in one
/// call must not brick the images of every other block).
pub(crate) fn stores() -> MutexGuard<'static, HashMap<u64, MemStore>> {
    STORES.lock().unwrap_or_else(|error| error.into_inner())
}

/* ------------------------------------------------------------------ *
 * Argument and handle validation
 * ------------------------------------------------------------------ */

/// `GN_MEM_ILLEGAL_ARG` with the reason published through `gn_last_error`.
fn illegal_arg(msg: &str) -> i32 {
    set_err(msg, GN_MEM_ILLEGAL_ARG);
    GN_MEM_ILLEGAL_ARG
}

/// `GN_MEM_BAD_HANDLE` with the reason published through `gn_last_error`.
fn bad_handle(bm: u64) -> i32 {
    set_err(
        &format!("invalid memory handle: {:#x}", bm),
        GN_MEM_BAD_HANDLE,
    );
    GN_MEM_BAD_HANDLE
}

/// `GN_MEM_NOT_IN_BLOCK` with the reason published through `gn_last_error`.
fn not_in_block(msg: &str) -> i32 {
    set_err(msg, GN_MEM_NOT_IN_BLOCK);
    GN_MEM_NOT_IN_BLOCK
}

/// `GN_MEM_UNAVAILABLE` with the reason published through `gn_last_error`.
fn unavailable(msg: &str) -> i32 {
    set_err(msg, GN_MEM_UNAVAILABLE);
    GN_MEM_UNAVAILABLE
}

/// `GN_MEM_UNAVAILABLE` for the case where the manager itself refused the call
/// (`with_bm` found it closed, disposed or busy).
///
/// The message says what happened to the manager, not what happened to a chain:
/// `with_bm` failing means no chain was even reached, and claiming otherwise
/// would send the Java side looking for a chain bug that does not exist.
fn manager_unavailable(bm: u64) -> i32 {
    unavailable(&format!(
        "buffer manager {:#x} is closed or unavailable to this call",
        bm
    ))
}

/// Check that `bm` still names a live buffer manager.
///
/// This is the `-1` gate and it runs before anything else in every entry point,
/// so the argument codes never mask a dead handle. The lookup is the one every
/// `gn_chained_*` entry point performs — `with_bm` → `lookup_cell`, which checks
/// the slot, the generation, the closed flag and the disposed tombstone — and its
/// refusal codes are collapsed into this ABI's single `-1`.
///
/// The store is deliberately not evicted here: it is keyed by the whole handle,
/// so a dead one can never be confused with a live one, and the only cost of
/// leaving it is the bounded per-open entry the module docs describe.
fn check_handle(bm: u64) -> Result<(), i32> {
    match with_bm(bm, |_| Ok(())) {
        Ok(()) => Ok(()),
        Err(_) => Err(bad_handle(bm)),
    }
}

/// Decode the caller's `GnMemSub` array into a validated [`BlockImage`].
///
/// `count == 0` is a legal empty image, and the only case in which `subs` may be
/// NULL; `count > 0` with a NULL or misaligned array is `-2`. Each `kind` is
/// decoded with [`SubKind::from_u8`] — the persisted value is the discriminant,
/// so there is exactly one encoding table in the crate and this module does not
/// carry a second, reverse copy of it. The layout invariants (start at 0,
/// contiguous, positive lengths) are [`BlockImage::new`]'s, and its refusal text
/// is published as this module's `-2` message.
///
/// # Safety
///
/// The caller must pass `count` readable `GnMemSub` values at `subs`, or a NULL
/// `subs` with `count == 0`; both are checked here before any read.
fn decode_image(subs: *const GnMemSub, count: i32) -> Result<BlockImage, i32> {
    if count < 0 {
        return Err(illegal_arg("negative sub-block count"));
    }
    let count = count as usize;
    if count > MAX_SUBS {
        // Bounded *before* the slice exists, so an absurd count is a refusal
        // rather than a walk past the caller's array.
        return Err(illegal_arg(&format!(
            "sub-block count {} exceeds the limit of {}",
            count, MAX_SUBS
        )));
    }
    if count == 0 {
        // Zero-length block: no entries to tile, which `BlockImage::new`
        // accepts as the empty image. `subs` is ignored here.
        return BlockImage::new(Vec::new()).map_err(|message| illegal_arg(&message));
    }
    if subs.is_null() {
        return Err(illegal_arg("null sub-block array"));
    }
    if subs as usize % std::mem::align_of::<GnMemSub>() != 0 {
        return Err(illegal_arg("misaligned sub-block array"));
    }
    // Safety: `subs` was checked non-NULL and aligned, and `count` is in
    // `1..=MAX_SUBS`, so the caller's contract is `count` initialised
    // `GnMemSub` values.
    let raw = unsafe { slice::from_raw_parts(subs, count) };
    let mut entries = Vec::with_capacity(raw.len());
    for (index, sub) in raw.iter().enumerate() {
        // The ABI carries `kind` as a `u32`; a value the persisted encoding does
        // not define is refused rather than narrowed to a byte and guessed at.
        let kind = match u8::try_from(sub.kind).ok().and_then(SubKind::from_u8) {
            Some(kind) => kind,
            None => {
                return Err(illegal_arg(&format!(
                    "sub-block {} has unknown kind {}",
                    index, sub.kind
                )))
            }
        };
        // `block_offset` and `chain_base` are `u64` on the wire and `i64` here;
        // a value past `i64::MAX` is an illegal argument, not a wrapped offset.
        let block_offset = match i64::try_from(sub.block_offset) {
            Ok(value) => value,
            Err(_) => {
                return Err(illegal_arg(&format!(
                    "sub-block {} has block offset {} beyond the i64 range",
                    index, sub.block_offset
                )))
            }
        };
        let chain_base = match i64::try_from(sub.chain_base) {
            Ok(value) => value,
            Err(_) => {
                return Err(illegal_arg(&format!(
                    "sub-block {} has chain base {} beyond the i64 range",
                    index, sub.chain_base
                )))
            }
        };
        entries.push(SubBlock {
            kind,
            chain_id: sub.chain_id,
            byte_len: sub.byte_len,
            block_offset,
            chain_base,
        });
    }
    BlockImage::new(entries).map_err(|message| illegal_arg(&message))
}

/// The distinct chain ids of `image`: the chains a read of that block may need
/// to open.
///
/// `Buffer`, `FileBytes` and `FileBytesLive` all read through a chain the
/// image names, so they are collected: a plain `FileBytes` segment's bytes
/// live in the layer's `originalBuffers[layer]` chain, and a live segment
/// (kind 6) names that same original chain even though its bytes come from
/// the layered chain found through the layer record. Keeping the original
/// chain opened is required both as the prefill source for a layered write
/// and to keep the chain alive; an image whose only spans are file-bytes
/// must still take its owner reference or the read would be `-13`.
/// `Uninitialized` names no chain, and the mapped kinds are never served by
/// this ABI, so neither contributes.
///
/// A set, because two sub-blocks may name the same chain and one owner reference
/// must cover both (`chained_ref` is per handle, not per use).
fn image_chain_ids(image: &BlockImage) -> BTreeSet<i32> {
    image
        .sub_blocks()
        .iter()
        .filter(|sub| {
            matches!(
                sub.kind,
                SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive
            )
        })
        .map(|sub| sub.chain_id)
        .collect()
}

/// Take one owner reference for every id in `ids`, opening the chain when the
/// manager has no live handle for it (R14).
///
/// Returns the ids this call now holds a reference for, and the ids it could not
/// open at all (R15). `Bm::chained_ref` is tried first: a live handle is shared
/// by adding one owner, which is exactly what a second Java `ChainedBuffer` over
/// one id does; otherwise the chain is rebuilt from its pages
/// (`ChainedBuffer::open`) and registered with `refs = 1`
/// (`Bm::chained_register`). A chain that cannot even be rebuilt is recorded as
/// unavailable rather than failing the attach: Java keeps serving that range on
/// its own path, and the read path reports `-13` if it is ever asked for it.
///
/// Runs inside `with_bm`, i.e. never while the store registry lock is held, so
/// the two locks are always taken in the same order (manager, then registry) and
/// cannot deadlock against the read path.
fn open_chains(bm: u64, ids: &BTreeSet<i32>) -> Result<(BTreeSet<i32>, BTreeSet<i32>), i32> {
    let mut owned = BTreeSet::new();
    let mut unavailable_ids = BTreeSet::new();
    let outcome = with_bm(bm, |m| {
        for id in ids {
            let acquired = if m.chained_ref(*id) {
                Ok(())
            } else {
                match ChainedBuffer::open(m, *id) {
                    Ok(chained) => m.chained_register(chained).map(|_| ()),
                    Err(error) => Err(error),
                }
            };
            match acquired {
                Ok(()) => {
                    owned.insert(*id);
                }
                Err(_) => {
                    unavailable_ids.insert(*id);
                }
            }
        }
        Ok(())
    });
    match outcome {
        Ok(()) => Ok((owned, unavailable_ids)),
        // `with_bm` refused: the manager is closed, disposed or gone. Nothing was
        // opened, so there is nothing to roll back.
        Err(_) => Err(manager_unavailable(bm)),
    }
}

/// Give back one owner reference for every id in `ids`
/// (`Bm::chained_close`, idempotent and a no-op for an already-dropped handle).
///
/// A manager that is itself unavailable needs no release: the handle table lives
/// in the `Bm`, so the chains and every reference to them die with it.
fn release_chains(bm: u64, ids: &BTreeSet<i32>) {
    if ids.is_empty() {
        return;
    }
    let _ = with_bm(bm, |m| {
        for id in ids {
            m.chained_close(*id);
        }
        Ok(())
    });
}

mod image_sources;
pub(crate) use image_sources::*;

mod attach;
pub use attach::*;

mod rw;
pub use rw::*;

mod init_segments;
pub use init_segments::*;

mod crossblock;
pub use crossblock::*;

#[cfg(test)]
mod tests;

mod file_bytes;
pub use file_bytes::*;
