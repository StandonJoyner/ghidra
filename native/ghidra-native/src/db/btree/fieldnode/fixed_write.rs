use super::*;

/// Overwrite the body of an existing fixed-record entry (Java
/// `FixedKeyFixedRecNode.updateRecord:146-150`).
pub(crate) fn update_fixed_key(
    bytes: &mut [u8],
    key_size: usize,
    record_length: usize,
    order: crate::db::table::KeyOrder,
    key: &[u8],
    body: &[u8],
) -> Result<(), LeafWriteError> {
    if key.len() != key_size || body.len() != record_length {
        return Err(LeafWriteError::Corrupt);
    }
    let stride = key_size + record_length;
    let count = fixed_leaf_count(bytes)?;
    let (index, exists) =
        fixed_leaf_lower_bound(bytes, key_size, record_length, order, key, count)?;
    if !exists {
        return Err(LeafWriteError::NotFound);
    }
    let at = FIXED_LEAF_HEADER + index * stride;
    bytes[at + key_size..at + stride].copy_from_slice(body);
    Ok(())
}
/* ---- fixed-key leaf/interior mutation (LS-3 T2 Phase 3, DA135) ---- *
 *
 * Type 7 leaves (`FixedKeyFixedRecNode`): entries packed from the header
 * at a fixed stride of `key_size + record_length` (key inline, then the
 * fixed-length body); type 5 interiors: entries `[key][childId]` at a
 * fixed stride from offset 5. Insert/remove shift whole entries;
 * splits copy the tail entries verbatim (no data tail exists). Mirrors
 * Java's `shiftRecords`/`splitData` (split index = count/2).
 */

pub(crate) const FIXED_LEAF_HEADER: usize = 13; // FIXEDKEY_NODE_HEADER_SIZE (5) + LEAF_LINKS (8)
pub(crate) const FIXED_INTERIOR_HEADER: usize = 5;

pub(crate) fn fixed_leaf_count(bytes: &[u8]) -> Result<usize, LeafWriteError> {
    if bytes.len() < FIXED_LEAF_HEADER || bytes[0] != 7 {
        return Err(LeafWriteError::Corrupt);
    }
    Ok(u32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize)
}

pub(crate) fn fixed_leaf_lower_bound(
    bytes: &[u8],
    key_size: usize,
    record_length: usize,
    order: crate::db::table::KeyOrder,
    key: &[u8],
    count: usize,
) -> Result<(usize, bool), LeafWriteError> {
    let stride = key_size + record_length;
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = FIXED_LEAF_HEADER + mid * stride;
        let existing = bytes
            .get(at..at + key_size)
            .ok_or(LeafWriteError::Corrupt)?;
        match crate::db::table::compare_keys(existing, key, order) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Equal => return Ok((mid, true)),
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    Ok((lo, false))
}

/// Insert `(key, body)` into a type-7 fixed leaf image.
#[allow(dead_code)] // engine integration in this batch
pub(crate) fn insert_fixed_key(
    bytes: &mut [u8],
    key_size: usize,
    record_length: usize,
    order: crate::db::table::KeyOrder,
    key: &[u8],
    body: &[u8],
) -> Result<(), LeafWriteError> {
    if key.len() != key_size || body.len() != record_length {
        return Err(LeafWriteError::Corrupt);
    }
    let stride = key_size + record_length;
    let count = fixed_leaf_count(bytes)?;
    if FIXED_LEAF_HEADER + (count + 1) * stride > bytes.len() {
        return Err(LeafWriteError::Full);
    }
    let (index, exists) =
        fixed_leaf_lower_bound(bytes, key_size, record_length, order, key, count)?;
    if exists {
        return Err(LeafWriteError::Exists);
    }
    let at = FIXED_LEAF_HEADER + index * stride;
    bytes.copy_within(at..FIXED_LEAF_HEADER + count * stride, at + stride);
    bytes[at..at + key_size].copy_from_slice(key);
    bytes[at + key_size..at + stride].copy_from_slice(body);
    bytes[1..5].copy_from_slice(&((count + 1) as u32).to_be_bytes());
    Ok(())
}

/// Delete `key` from a type-7 fixed leaf image.
#[allow(dead_code)]
pub(crate) fn delete_fixed_key(
    bytes: &mut [u8],
    key_size: usize,
    record_length: usize,
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<(), LeafWriteError> {
    let stride = key_size + record_length;
    let count = fixed_leaf_count(bytes)?;
    let (index, exists) =
        fixed_leaf_lower_bound(bytes, key_size, record_length, order, key, count)?;
    if !exists {
        return Err(LeafWriteError::NotFound);
    }
    let at = FIXED_LEAF_HEADER + index * stride;
    bytes.copy_within(at + stride..FIXED_LEAF_HEADER + count * stride, at);
    bytes[1..5].copy_from_slice(&((count - 1) as u32).to_be_bytes());
    Ok(())
}

/// Java `FixedKeyFixedRecNode.splitData`: copy the tail entries into the
/// prepared empty right leaf; split index is `count / 2`.
#[allow(dead_code)]
pub(crate) fn split_fixed_leaf(
    left: &mut [u8],
    right: &mut [u8],
    key_size: usize,
    record_length: usize,
) -> Result<usize, LeafWriteError> {
    let stride = key_size + record_length;
    let count = fixed_leaf_count(left)?;
    let split_index = count / 2;
    let right_count = count - split_index;
    if right_count == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let start = FIXED_LEAF_HEADER + split_index * stride;
    let end = FIXED_LEAF_HEADER + count * stride;
    if end - start > right.len() - FIXED_LEAF_HEADER {
        return Err(LeafWriteError::Full);
    }
    right[FIXED_LEAF_HEADER..FIXED_LEAF_HEADER + (end - start)].copy_from_slice(&left[start..end]);
    left[1..5].copy_from_slice(&(split_index as u32).to_be_bytes());
    right[1..5].copy_from_slice(&(right_count as u32).to_be_bytes());
    Ok(split_index)
}

pub(crate) fn fixed_interior_count(bytes: &[u8]) -> Result<usize, LeafWriteError> {
    if bytes.len() < FIXED_INTERIOR_HEADER || bytes[0] != 5 {
        return Err(LeafWriteError::Corrupt);
    }
    Ok(u32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize)
}

pub(crate) fn fixed_interior_free(bytes: &[u8], key_size: usize) -> Result<usize, LeafWriteError> {
    let count = fixed_interior_count(bytes)?;
    let stride = key_size + 4;
    bytes
        .len()
        .checked_sub(FIXED_INTERIOR_HEADER + count * stride)
        .ok_or(LeafWriteError::Corrupt)
}

/// Insert `(key, child)` into a type-5 fixed interior image at `index`.
#[allow(dead_code)]
pub(crate) fn insert_fixed_interior_entry(
    bytes: &mut [u8],
    key_size: usize,
    index: usize,
    key: &[u8],
    child: i32,
) -> Result<(), LeafWriteError> {
    if key.len() != key_size {
        return Err(LeafWriteError::Corrupt);
    }
    let stride = key_size + 4;
    let count = fixed_interior_count(bytes)?;
    if index > count {
        return Err(LeafWriteError::Corrupt);
    }
    if stride > fixed_interior_free(bytes, key_size)? {
        return Err(LeafWriteError::Full);
    }
    let at = FIXED_INTERIOR_HEADER + index * stride;
    bytes.copy_within(at..FIXED_INTERIOR_HEADER + count * stride, at + stride);
    bytes[at..at + key_size].copy_from_slice(key);
    bytes[at + key_size..at + stride].copy_from_slice(&child.to_be_bytes());
    bytes[1..5].copy_from_slice(&((count + 1) as u32).to_be_bytes());
    Ok(())
}

/// Java fixed interior `splitData` analogue: split index is `count / 2`,
/// tail entries copy verbatim into the prepared empty right interior.
#[allow(dead_code)]
pub(crate) fn split_fixed_interior(
    left: &mut [u8],
    right: &mut [u8],
    key_size: usize,
) -> Result<usize, LeafWriteError> {
    let stride = key_size + 4;
    let count = fixed_interior_count(left)?;
    let split_index = count / 2;
    let right_count = count - split_index;
    if right_count == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let start = FIXED_INTERIOR_HEADER + split_index * stride;
    let end = FIXED_INTERIOR_HEADER + count * stride;
    if end - start > right.len() - FIXED_INTERIOR_HEADER {
        return Err(LeafWriteError::Full);
    }
    right[FIXED_INTERIOR_HEADER..FIXED_INTERIOR_HEADER + (end - start)]
        .copy_from_slice(&left[start..end]);
    left[1..5].copy_from_slice(&(split_index as u32).to_be_bytes());
    right[1..5].copy_from_slice(&(right_count as u32).to_be_bytes());
    Ok(split_index)
}

/// Build a fresh type-5 fixed interior image from `(key, child)` entries.
#[allow(dead_code)]
pub(crate) fn build_fixed_interior(
    bytes: &mut [u8],
    key_size: usize,
    entries: &[(Vec<u8>, i32)],
) -> Result<(), LeafWriteError> {
    bytes.fill(0);
    let stride = key_size + 4;
    if FIXED_INTERIOR_HEADER + entries.len() * stride > bytes.len() {
        return Err(LeafWriteError::Full);
    }
    bytes[0] = 5;
    bytes[1..5].copy_from_slice(&(entries.len() as u32).to_be_bytes());
    for (index, (key, child)) in entries.iter().enumerate() {
        if key.len() != key_size {
            return Err(LeafWriteError::Corrupt);
        }
        let at = FIXED_INTERIOR_HEADER + index * stride;
        bytes[at..at + key_size].copy_from_slice(key);
        bytes[at + key_size..at + stride].copy_from_slice(&child.to_be_bytes());
    }
    Ok(())
}

/// Lower-bound insertion index for fixed interior separators.
#[allow(dead_code)]
pub(crate) fn fixed_interior_lower_bound(
    bytes: &[u8],
    key_size: usize,
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<usize, LeafWriteError> {
    let stride = key_size + 4;
    let count = fixed_interior_count(bytes)?;
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let at = FIXED_INTERIOR_HEADER + mid * stride;
        let sep = bytes
            .get(at..at + key_size)
            .ok_or(LeafWriteError::Corrupt)?;
        match crate::db::table::compare_keys(sep, key, order) {
            core::cmp::Ordering::Less | core::cmp::Ordering::Equal => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    Ok(lo)
}
