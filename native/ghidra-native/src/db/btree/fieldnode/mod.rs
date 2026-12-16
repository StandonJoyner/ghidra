//! Read-only accessors for Ghidra's non-long-key nodes (`FixedKey*` and `VarKey*`).
//!
//! Layouts (all big-endian, offsets relative to the node buffer start):
//!
//! ```text
//! fixed-key interior (5): [type:1][keyCount:4]                 [Key(keySize)][Child:4]*
//! fixed-key leaf,varrec (6): [type:1][keyCount:4][prev:4][next:4]
//!                                                 [Key(keySize)][RecOff:4][Ind:1]*
//! fixed-key leaf,fixedrec (7): [type:1][keyCount:4][prev:4][next:4]
//!                                                 [Key(keySize)][Record(recLen)]*
//! var-key interior (3): [type:1][keyType:1][keyCount:4]        [KeyOff:4][Child:4]*
//! var-key leaf (4): [type:1][keyType:1][keyCount:4][prev:4][next:4]
//!                                                 [KeyOff:4][Ind:1]*
//! ```
//!
//! Variable-length keys grow downward from the end of the buffer; a fixed-record leaf
//! stores its records inline in the entries, and records in the two varrec families are
//! packed against the end of the buffer, so their lengths come from neighbouring offsets
//! (`db/VarKeyRecordNode.java:466-477`, same rule as `leaf_var.rs:98-105`).
//!
//! Nothing here mutates the node: this module only reads. Writes for the var-key leaf and
//! the fixed-key fixed-record leaf live in `engine.rs` (G7, DA173); the fixed-key var-record
//! family (6) stays read-only until an index table needs it.

use super::fieldkey::{
    is_var_key_family, key_count_offset, leaf_header_size, node_family, var_key_len, KeyShape,
    NodeFamily, FIXED_HEADER_SIZE, LEAF_LINKS_SIZE, VARKEY_HEADER_SIZE,
};
use crate::db::table::{compare_keys, KeyOrder};
use crate::{set_err, GN_E_INTERNAL};

/// Where a record body lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecordSlot {
    /// Body bytes inside this node image.
    Inline { offset: usize, length: usize },
    /// 4-byte buffer id at `offset` names a ChainedBuffer holding the body.
    Indirect { chain: i32 },
}

fn internal(message: &str) -> i32 {
    set_err(message, GN_E_INTERNAL);
    GN_E_INTERNAL
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<usize, i32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| internal("node offset overflow"))?;
    bytes
        .get(offset..end)
        .map(|slice| u32::from_be_bytes(slice.try_into().unwrap()) as usize)
        .ok_or_else(|| internal("node access out of bounds"))
}

fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, i32> {
    read_u32(bytes, offset).map(|value| value as u32 as i32)
}

/// Why a single-leaf var-key mutation was refused.
#[allow(dead_code)] // probe scope: engine integration lands in Phase 3
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeafWriteError {
    /// No room in this leaf (Java would split or append a leaf).
    Full,
    /// A row with this key already exists (Java updates in place).
    Exists,
    /// No row with this key exists.
    NotFound,
    /// Body exceeds the inline limit (Java would use a chained buffer).
    TooLarge,
    /// The existing row lives in a chained buffer (probe scope).
    Indirect,
    /// Not a var-key leaf image, or offsets/counts are inconsistent.
    Corrupt,
    /// The order is not the variable-string family.
    Unsupported,
}

mod fixed_write;
mod interior;
mod leaf;
mod var_leaf;
mod var_split;

pub(crate) use fixed_write::*;
pub(crate) use interior::*;
pub(crate) use leaf::*;
pub(crate) use var_leaf::*;
pub(crate) use var_split::*;

#[cfg(test)]
mod tests;
