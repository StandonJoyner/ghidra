//! A11 mapped semantics at the kernel (T1 LS-1 C5a): byte/bit scheme codec,
//! forward/reverse offset mapping, LSB-first bit-mapped byte production, the
//! mapped-side runtime registration, and the `-20..-23` error vocabulary.
//!
//! The Java oracle is `ByteMappingScheme`
//! (`Ghidra/Framework/SoftwareModeling/src/main/java/ghidra/program/database/mem/ByteMappingScheme.java`)
//! plus `ByteMappedSubMemoryBlock` / `BitMappedSubMemoryBlock` under
//! `.../database/mem/sub/`. Design:
//! `docs/programdb/design/t1-ls1-c5-mapped-sink-design.md` §2.1–§2.6, §3.2.
//!
//! C5a scope (kernel skeleton only): schema/structure/codec/ABI surface and
//! the standalone mapped entry points (`gn_mem_mapped_*`). The read/write
//! paths of `ffi_mem` keep their existing outward behaviour — a mapped span
//! is still `-12` there until C5c wires the plans through this module.
//! Registered state is mirror state in `MemStore::mapped`: pushed by
//! `gn_mem_mapped_register` after the image arrives and cleared by
//! `put_image`/`detach` in `ffi_mem`, same generation rule as the other
//! mirror tables.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use super::ffi_bmgr::{ffi_body, with_bm};
use super::ffi_mem::{
    plan_read, plan_write, put_spans, put_spans_stack, stores, write_spans, write_spans_stack,
};
use super::mem_addr_index::find_block_for_read;
use super::mem_struct::{decode_byte_scheme, is_one_to_one_byte_scheme};
use crate::{set_err, GN_E_INTERNAL, GN_OK};

/* ------------------------------------------------------------------ *
 * Error vocabulary (append-only in the mem sub-code space; §2.6 / §3.1-6)
 * ------------------------------------------------------------------ */

/// The mapped capability is not registered on this manager, or this entry
/// point does not serve that mapped request (e.g. a reverse-mapped source
/// byte that belongs to no mapped view position — the oracle's `null`).
///
/// `-12` (`GN_MEM_NOT_IN_BLOCK`) remains the old path's "this entry never
/// serves mapped bytes"; `-20` is the new mapped surface saying this manager
/// has no mapped registration for the block (or no owner for that byte).
pub const GN_MEM_MAPPED_UNSUPPORTED: i32 = -20;
/// The resolution walked into a mapped cycle (a block whose mapped source
/// range resolves back into itself, directly or through other mapped blocks).
/// Oracle difference registered in §2.5: Java's `ByteMappedSubMemoryBlock`
/// constructs but never throws its "Cyclic Access" (the exception object is
/// created and dropped), `BitMappedSubMemoryBlock.getByte` does throw; the
/// native kernel reports `-21` uniformly (M-DEC-7).
pub const GN_MEM_MAPPED_CYCLE: i32 = -21;
/// The byte-mapping scheme (or the mapping kind) is not a valid `m:s` ratio:
/// `1 <= m <= s <= 127` is violated, an unknown kind arrived, or a kind
/// carries a field that belongs to the other kind (byte-mapped with
/// `length_bits`, bit-mapped with a scheme).
pub const GN_MEM_MAPPED_BAD_SCHEME: i32 = -22;
/// `addNoWrap` overflow or the forward map landed past the source block's
/// end (the oracle's `AddressOverflowException` / "No memory at address").
pub const GN_MEM_MAPPED_OVERFLOW: i32 = -23;

/// `GN_MEM_BAD_HANDLE` (`ffi_mem`): the handle does not resolve to a live
/// buffer manager. Mirrored here because `ffi_mem`'s constant is private.
const GN_MEM_BAD_HANDLE: i32 = -1;
/// `GN_MEM_ILLEGAL_ARG` (`ffi_mem`): an argument is illegal (bad count/pointer
/// pair, negative offset/length, ...).
const GN_MEM_ILLEGAL_ARG: i32 = -2;

/// `GN_MEM_MAPPED_UNSUPPORTED` with the reason published through
/// `gn_last_error`.
fn unsupported(msg: &str) -> i32 {
    set_err(msg, GN_MEM_MAPPED_UNSUPPORTED);
    GN_MEM_MAPPED_UNSUPPORTED
}

/// `GN_MEM_MAPPED_CYCLE` with the reason published through `gn_last_error`.
fn cycle(msg: &str) -> i32 {
    set_err(msg, GN_MEM_MAPPED_CYCLE);
    GN_MEM_MAPPED_CYCLE
}

/// `GN_MEM_MAPPED_BAD_SCHEME` with the reason published through `gn_last_error`.
fn bad_scheme(msg: &str) -> i32 {
    set_err(msg, GN_MEM_MAPPED_BAD_SCHEME);
    GN_MEM_MAPPED_BAD_SCHEME
}

/// `GN_MEM_MAPPED_OVERFLOW` with the reason published through
/// `gn_last_error`.
fn overflow(msg: &str) -> i32 {
    set_err(msg, GN_MEM_MAPPED_OVERFLOW);
    GN_MEM_MAPPED_OVERFLOW
}

/// `-2` with the reason published through `gn_last_error`.
fn illegal_arg(msg: &str) -> i32 {
    set_err(msg, GN_MEM_ILLEGAL_ARG);
    GN_MEM_ILLEGAL_ARG
}

/// `-1` with the reason published through `gn_last_error`.
fn bad_handle(bm: u64) -> i32 {
    set_err(
        &format!("invalid memory handle: {:#x}", bm),
        GN_MEM_BAD_HANDLE,
    );
    GN_MEM_BAD_HANDLE
}

/// Check that `bm` still names a live buffer manager — the `-1` gate, running
/// before anything else exactly as in `ffi_mem`.
fn check_handle(bm: u64) -> Result<(), i32> {
    match with_bm(bm, |_| Ok(())) {
        Ok(()) => Ok(()),
        Err(_) => Err(bad_handle(bm)),
    }
}

/* ------------------------------------------------------------------ *
 * ABI structure (design §3.2 table; append-only, never reshaped)
 * ------------------------------------------------------------------ */

/// One mapped sub-block as it crosses the ABI, laid out for a Java
/// `Arena`-allocated array of structs (`#[repr(C)]`: size 64, align 8).
///
/// Offsets, exactly the §3.2 table: `kind` u32 @0, `flags` u32 @4,
/// `block_id` i32 @8, `sub_index` i32 @12, `sub_offset` i64 @16,
/// `sub_length` i64 @24, `source_base` i64 @32, `source_space_id` u32 @40,
/// `mapping_scheme` u32 @44, `length_bits` i64 @48, `reserved` u64 @56.
/// Every member sits at its natural offset, so the struct has no implicit
/// padding beyond the one the table lays out.
///
/// `kind` is the persisted `V3_SUB_TYPE_COL` value (`0 = BitMapped`,
/// `1 = ByteMapped`, same order as `SubKind`'s discriminants); any other
/// value is refused with `-22` at registration instead of being guessed.
///
/// For a byte-mapped record, `mapping_scheme` is the persisted
/// `ByteMappingScheme` integer (`0` canonical 1:1, `129` the non-canonical
/// 1:1, otherwise `(m << 7) | s`), `sub_length` is the view length in bytes
/// and `length_bits` must be `0`. For a bit-mapped record,
/// `mapping_scheme` must be `0`, `sub_length` is the view length in bits
/// when `flags & 1` (`length_bits` set) is taken as "bits" and otherwise in
/// bytes, and `length_bits` carries the bit length when nonzero (which
/// wins over `sub_length * 8`). The effective bit length is resolved at use
/// time by [`bit_length`]; registration keeps the raw fields.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GnMemMappedSub {
    pub kind: u32,
    /// bit0 = `sub_length` is in bits (bit-mapped records). All other bits
    /// are reserved and ignored.
    pub flags: u32,
    /// Java's block id (`MemoryBlockDB` id) this sub-block belongs to.
    pub block_id: i32,
    /// Index of the sub-block within the block's sub-block list (the
    /// mirror-image position; kept for diagnostics and future ordering).
    pub sub_index: i32,
    /// View offset of the sub-block's first byte inside its block.
    pub sub_offset: i64,
    /// View length: bytes for byte-mapped, bits-or-bytes for bit-mapped
    /// (see [`GnMemMappedSub::flags`]).
    pub sub_length: i64,
    /// Space offset of the mapped source range's first byte (the oracle's
    /// `mappedAddress`/encoded base), in `source_space_id`.
    pub source_base: i64,
    /// Address space the source range lives in.
    pub source_space_id: u32,
    /// Persisted `ByteMappingScheme` integer. `0` for bit-mapped records.
    pub mapping_scheme: u32,
    /// Bit length of a bit-mapped view when nonzero; `0` for byte-mapped.
    pub length_bits: i64,
    /// Reserved; never read.
    pub reserved: u64,
}

/// `GnMemMappedSub::flags` bit0: `sub_length` is expressed in bits.
pub const GN_MEM_MAPPED_FLAG_LENGTH_BITS: u32 = 0x1;

/// Upper bound on the mapped records one block may register (1 Mi, the same
/// generous bound as `MAX_SUBS`, checked before the array is read).
const MAX_MAPPED_SUBS: usize = 1 << 20;

/// Hard depth bound on the resolution walk: real chains are one or two deep;
/// anything past this is a cycle the stack check somehow missed, refused as
/// `-21` rather than recursing forever.
const MAX_RESOLVE_DEPTH: usize = 64;

mod access;
mod bit;
mod records;
mod resolve;
mod scheme;
mod transfer;

pub use access::*;
pub(crate) use bit::*;
pub use records::*;
pub use resolve::*;
pub use scheme::*;
pub(crate) use transfer::*;
