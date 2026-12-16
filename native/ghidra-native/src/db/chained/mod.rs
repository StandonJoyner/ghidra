//! Ghidra `ChainedBuffer` disk-layout codecs and buffer-manager I/O.
//!
//! Small buffers use one non-indexed data node. Large buffers eagerly allocate
//! an index-node chain, while data nodes are allocated zero-filled on first
//! write. Indexed data uses Ghidra's XOR mask, reset at each data node.

use std::collections::HashSet;

use super::bmgr::{Bm, BmError, BmErrorKind};

/// Index-node marker (`NodeMgr.CHAINED_BUFFER_INDEX_NODE`).
pub const NODE_TYPE_INDEX: u8 = 8;
/// Data-node marker (`NodeMgr.CHAINED_BUFFER_DATA_NODE`).
pub const NODE_TYPE_DATA: u8 = 9;

/// Byte offset of the one-byte node type.
pub const NODE_TYPE_OFFSET: usize = 0;
/// Byte offset of the big-endian obfuscation/data-length field.
pub const DATA_LENGTH_OFFSET: usize = 1;
/// Byte offset of the next index-buffer id.
pub const NEXT_INDEX_ID_OFFSET: usize = 5;
/// Byte offset of the first data-buffer id in an index node.
pub const INDEX_BASE_OFFSET: usize = 9;
/// Data payload offset in a non-indexed data node.
pub const DATA_BASE_OFFSET_NONINDEXED: usize = 5;
/// Data payload offset in an indexed data node.
pub const DATA_BASE_OFFSET_INDEXED: usize = 1;

/// Ghidra's fixed 128-byte XOR mask (`ChainedBuffer.java:62-80`).
pub const XOR_MASK_BYTES: [u8; 128] = [
    0x59, 0xea, 0x67, 0x23, 0xda, 0xb8, 0x00, 0xb8, 0xc3, 0x48, 0xdd, 0x8b, 0x21, 0xd6, 0x94, 0x78,
    0x35, 0xab, 0x2b, 0x7e, 0xb2, 0x4f, 0x82, 0x4e, 0x0e, 0x16, 0xc4, 0x57, 0x12, 0x8e, 0x7e, 0xe6,
    0xb6, 0xbd, 0x56, 0x91, 0x57, 0x72, 0xe6, 0x91, 0xdc, 0x52, 0x2e, 0xf2, 0x1a, 0xb7, 0xd6, 0x6f,
    0xda, 0xde, 0xe8, 0x48, 0xb1, 0xbb, 0x50, 0x6f, 0xf4, 0xdd, 0x11, 0xee, 0xf2, 0x67, 0xfe, 0x48,
    0x8d, 0xae, 0x69, 0x1a, 0xe0, 0x26, 0x8c, 0x24, 0x8e, 0x17, 0x76, 0x51, 0xe2, 0x60, 0xd7, 0xe6,
    0x83, 0x65, 0xd5, 0xf0, 0x7f, 0xf2, 0xa0, 0xd6, 0x4b, 0xbd, 0x24, 0xd8, 0xab, 0xea, 0x9e, 0xa6,
    0x48, 0x94, 0x3e, 0x7b, 0x2c, 0xf4, 0xce, 0xdc, 0x69, 0x11, 0xf8, 0x3c, 0xa7, 0x3f, 0x5d, 0x77,
    0x94, 0x3f, 0xe4, 0x8e, 0x48, 0x20, 0xdb, 0x56, 0x32, 0xc1, 0x87, 0x01, 0x2e, 0xe3, 0x7f, 0x40,
];

/// Decoded fixed node metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeHeader {
    /// Node type, either [`NODE_TYPE_INDEX`] or [`NODE_TYPE_DATA`].
    pub node_type: u8,
    /// Logical chained-buffer length with the XOR flag removed.
    pub data_length: i32,
    /// Whether payload bytes use [`XOR_MASK_BYTES`].
    pub use_xor_mask: bool,
    /// Next index-buffer id; absent on data nodes.
    pub next_index_id: Option<i32>,
}

/// Read a Ghidra big-endian 32-bit integer.
pub fn read_i32(bytes: &[u8], offset: usize) -> Result<i32, BmError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| BmError::io("ChainedBuffer integer offset overflow"))?;
    let field = bytes
        .get(offset..end)
        .ok_or_else(|| BmError::io("Truncated ChainedBuffer integer"))?;
    Ok(i32::from_be_bytes(
        field.try_into().expect("four-byte field"),
    ))
}

/// Write a Ghidra big-endian 32-bit integer.
pub fn write_i32(bytes: &mut [u8], offset: usize, value: i32) -> Result<(), BmError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| BmError::io("ChainedBuffer integer offset overflow"))?;
    let field = bytes
        .get_mut(offset..end)
        .ok_or_else(|| BmError::io("Truncated ChainedBuffer integer"))?;
    field.copy_from_slice(&value.to_be_bytes());
    Ok(())
}

/// Encode the data-length field, whose MSB selects XOR obfuscation.
pub const fn encode_data_length(size: i32, use_xor_mask: bool) -> i32 {
    size | if use_xor_mask { i32::MIN } else { 0 }
}

fn invalid_buffer() -> BmError {
    BmError::io("Invalid Buffer")
}

fn cancelled_or(cancel: &dyn Fn() -> bool, error: BmError) -> BmError {
    if error.kind() == BmErrorKind::Cancelled || cancel() {
        BmError::cancelled()
    } else {
        error
    }
}

fn release_open_buffer(
    mgr: &mut Bm,
    id: i32,
    bytes: &[u8],
    cancel: &dyn Fn() -> bool,
) -> Result<(), BmError> {
    mgr.release_buffer(id, bytes, false, false)
        .map_err(|error| cancelled_or(cancel, error))
}

fn index_layout(buffer_size: usize, size: i32) -> Result<(i32, i32, usize, usize), BmError> {
    let data_space = buffer_size as i32 - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (buffer_size as i32 - INDEX_BASE_OFFSET as i32) / 4;
    if size <= 0 || data_space <= 0 || indexes_per_buffer <= 0 {
        return Err(invalid_buffer());
    }
    let index_count = ((size - 1) / data_space + 1) as usize;
    let index_buffer_count = (index_count - 1) / indexes_per_buffer as usize + 1;
    Ok((
        data_space,
        indexes_per_buffer,
        index_count,
        index_buffer_count,
    ))
}

/// Decode the fixed metadata at the start of a node.
pub fn decode_node_header(bytes: &[u8]) -> Result<NodeHeader, BmError> {
    let node_type = *bytes.first().ok_or_else(invalid_buffer)?;
    let raw_length = read_i32(bytes, DATA_LENGTH_OFFSET)?;
    let use_xor_mask = raw_length < 0;
    let data_length = raw_length & i32::MAX;
    match node_type {
        NODE_TYPE_INDEX => Ok(NodeHeader {
            node_type,
            data_length,
            use_xor_mask,
            next_index_id: Some(read_i32(bytes, NEXT_INDEX_ID_OFFSET)?),
        }),
        NODE_TYPE_DATA => Ok(NodeHeader {
            node_type,
            data_length,
            use_xor_mask,
            next_index_id: None,
        }),
        _ => Err(invalid_buffer()),
    }
}

/// A chained byte buffer over the native buffer manager.
///
/// Both non-indexed and indexed layouts retain Java's on-disk node sizes,
/// big-endian fields, `-1` lazy-data sentinel, and per-data-node XOR mask.
#[derive(Debug)]
pub struct ChainedBuffer {
    size: i32,
    first_buffer_id: i32,
    use_xor_mask: bool,
    index_buffer_id_table: Vec<i32>,
    data_buffer_id_table: Vec<i32>,
    indexes_per_buffer: i32,
    data_base_offset: usize,
    data_space: i32,
}

/// Read-only view of a chain's layout, mirrored by the Java shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainedShape {
    /// Total chain length.
    pub size: i32,
    /// Payload bytes per data node.
    pub data_space: i32,
    /// Payload offset inside a data node.
    pub data_base_offset: i32,
    /// Number of entries in the data-node table.
    pub data_count: i32,
    /// Number of entries in the index-node table (zero when non-indexed).
    pub index_count: i32,
    /// Index slots per index node.
    pub indexes_per_buffer: i32,
}

mod create;
mod io;
mod resize;
mod shape;

#[cfg(test)]
mod tests;
