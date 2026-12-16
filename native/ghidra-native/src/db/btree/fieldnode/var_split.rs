use super::*;

/* ---- var-key split/interior image manipulation (DA133) ---- *
 *
 * Pure byte-image ports of Java's VarKeyRecordNode.splitData and
 * VarKeyInteriorNode.insertEntry/updateKey/moveKeysRight: records and
 * keys pack from the buffer tail in reverse index order, entry tables
 * shift in place, separators are each child's first key. Splits choose
 * their index by the same byte-halfway rule (`getSplitIndex` /
 * `getOffsetIndex`), so tree shapes track Java's choices. Link fields
 * (prev/next leaf) are the caller's/engine's business, not these fns'.
 */

pub(crate) const VAR_INTERIOR_HEADER: usize = 6; // type + keyType + count
pub(crate) const VAR_INTERIOR_ENTRY: usize = 8; // [keyOffset:4][childId:4]

pub(crate) fn var_interior_count(bytes: &[u8]) -> Result<usize, LeafWriteError> {
    if bytes.len() < VAR_INTERIOR_HEADER || bytes[0] != 3 {
        return Err(LeafWriteError::Corrupt);
    }
    Ok(u32::from_be_bytes(bytes[2..6].try_into().unwrap()) as usize)
}

pub(crate) fn var_interior_key_offset(bytes: &[u8], index: usize) -> Result<usize, LeafWriteError> {
    let at = VAR_INTERIOR_HEADER + index * VAR_INTERIOR_ENTRY;
    let raw = bytes.get(at..at + 4).ok_or(LeafWriteError::Corrupt)?;
    Ok(u32::from_be_bytes(raw.try_into().unwrap()) as usize)
}

pub(crate) fn var_interior_stored_key<'a>(
    bytes: &'a [u8],
    pk_len: usize,
    index: usize,
) -> Result<&'a [u8], LeafWriteError> {
    let offset = var_interior_key_offset(bytes, index)?;
    let len = var_key_len(Some(pk_len), bytes, offset).map_err(|_| LeafWriteError::Corrupt)?;
    bytes
        .get(offset..offset + len)
        .ok_or(LeafWriteError::Corrupt)
}

pub(crate) fn var_interior_free(bytes: &[u8], pk_len: usize) -> Result<usize, LeafWriteError> {
    let count = var_interior_count(bytes)?;
    let data_end = if count == 0 {
        bytes.len()
    } else {
        var_interior_key_offset(bytes, count - 1)?
    };
    let _ = pk_len;
    data_end
        .checked_sub(VAR_INTERIOR_HEADER + count * VAR_INTERIOR_ENTRY)
        .ok_or(LeafWriteError::Corrupt)
}

/// Java `VarKeyRecordNode.getSplitIndex`: binary search over descending
/// key offsets for the halfway byte of the data region.
pub(crate) fn var_leaf_split_index(bytes: &[u8], count: usize) -> Result<usize, LeafWriteError> {
    let halfway = ((if count == 0 {
        bytes.len()
    } else {
        var_leaf_key_offset(bytes, count - 1)?
    } + bytes.len())
        / 2) as i64;
    let (mut min, mut max) = (0i64, count as i64 - 1);
    while min <= max {
        let i = ((min + max) / 2) as usize;
        let offset = var_leaf_key_offset(bytes, i)? as i64;
        if offset == halfway {
            return Ok(i);
        } else if offset < halfway {
            max = i as i64 - 1;
        } else {
            min = i as i64 + 1;
        }
    }
    Ok(min as usize)
}

/// Java `VarKeyInteriorNode.getOffsetIndex`: same search over interior
/// key offsets.
pub(crate) fn var_offset_index(bytes: &[u8], pk_len: usize, offset: usize) -> Result<usize, LeafWriteError> {
    let count = var_interior_count(bytes)?;
    let _ = pk_len;
    let (mut min, mut max) = (0i64, count as i64 - 1);
    while min <= max {
        let i = ((min + max) / 2) as usize;
        let key_off = var_interior_key_offset(bytes, i)? as i64;
        if key_off == offset as i64 {
            return Ok(i);
        } else if key_off < offset as i64 {
            max = i as i64 - 1;
        } else {
            min = i as i64 + 1;
        }
    }
    Ok(min as usize)
}

/// Java `splitData`: move the right half of `left` into the prepared empty
/// leaf `right` (caller zeroed it and set type/key-type/link headers).
/// Returns the split index (first index now living in `right`).
#[allow(dead_code)] // engine integration follows below in this batch
pub(crate) fn split_var_leaf(
    left: &mut [u8],
    right: &mut [u8],
    pk_len: usize,
) -> Result<usize, LeafWriteError> {
    let count = var_leaf_count(left)?;
    if count == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let split_index = var_leaf_split_index(left, count)?;
    let right_count = count - split_index;
    if right_count == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let start = var_leaf_key_offset(left, count - 1)?;
    let end = if split_index == 0 {
        left.len()
    } else {
        var_leaf_key_offset(left, split_index - 1)?
    };
    let len = end - start;
    if len > right.len() {
        return Err(LeafWriteError::Full);
    }
    let right_off = right.len() - len;
    right[right_off..right_off + len].copy_from_slice(&left[start..end]);
    right[VAR_LEAF_HEADER..VAR_LEAF_HEADER + right_count * VAR_LEAF_ENTRY].copy_from_slice(
        &left[VAR_LEAF_HEADER + split_index * VAR_LEAF_ENTRY
            ..VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY],
    );
    let correction = right.len() as i64 - end as i64;
    for i in 0..right_count {
        let at = VAR_LEAF_HEADER + i * VAR_LEAF_ENTRY;
        let raw = u32::from_be_bytes(right[at..at + 4].try_into().unwrap()) as i64;
        right[at..at + 4].copy_from_slice(&((raw + correction) as u32).to_be_bytes());
    }
    left[2..6].copy_from_slice(&(split_index as u32).to_be_bytes());
    right[2..6].copy_from_slice(&(right_count as u32).to_be_bytes());
    Ok(split_index)
}

/// Java interior `moveKeys` (data-region shift shared by insert/update).
pub(crate) fn var_move_keys(
    bytes: &mut [u8],
    pk_len: usize,
    index: usize,
    offset: i32,
) -> Result<usize, LeafWriteError> {
    let count = var_interior_count(bytes)?;
    if index == count {
        let base = if index == 0 {
            bytes.len() as i64
        } else {
            var_interior_key_offset(bytes, count - 1)? as i64
        };
        return Ok((base + offset as i64) as usize);
    }
    if index > count {
        return Err(LeafWriteError::Corrupt);
    }
    let start = var_interior_key_offset(bytes, count - 1)?;
    let end = if index == 0 {
        bytes.len()
    } else {
        var_interior_key_offset(bytes, index - 1)?
    };
    let dst = (start as i64 + offset as i64) as usize;
    if dst > end {
        return Err(LeafWriteError::Corrupt);
    }
    bytes.copy_within(start..end, dst);
    for i in index..count {
        let at = VAR_INTERIOR_HEADER + i * VAR_INTERIOR_ENTRY;
        let current = var_interior_key_offset(bytes, i)? as i64;
        bytes[at..at + 4].copy_from_slice(&((current + offset as i64) as u32).to_be_bytes());
    }
    let _ = pk_len;
    Ok((end as i64 + offset as i64) as usize)
}

/// Java `VarKeyInteriorNode.insertEntry` (caller has checked free space
/// the way `insert` does; refused here as `Full` when it does not fit).
#[allow(dead_code)]
pub(crate) fn insert_var_interior_entry(
    bytes: &mut [u8],
    pk_len: usize,
    index: usize,
    key: &[u8],
    child: i32,
) -> Result<(), LeafWriteError> {
    let count = var_interior_count(bytes)?;
    if index > count {
        return Err(LeafWriteError::Corrupt);
    }
    if key.len() + VAR_INTERIOR_ENTRY > var_interior_free(bytes, pk_len)? {
        return Err(LeafWriteError::Full);
    }
    let offset = var_move_keys(bytes, pk_len, index, -(key.len() as i32))?;
    let start = VAR_INTERIOR_HEADER + index * VAR_INTERIOR_ENTRY;
    bytes.copy_within(
        start..VAR_INTERIOR_HEADER + count * VAR_INTERIOR_ENTRY,
        start + VAR_INTERIOR_ENTRY,
    );
    bytes[start..start + 4].copy_from_slice(&(offset as u32).to_be_bytes());
    bytes[start + 4..start + 8].copy_from_slice(&child.to_be_bytes());
    bytes[offset..offset + key.len()].copy_from_slice(key);
    bytes[2..6].copy_from_slice(&((count + 1) as u32).to_be_bytes());
    Ok(())
}

/// Java `VarKeyInteriorNode.updateKey`: replace the separator at `index`,
/// shifting the data region by the length delta.
#[allow(dead_code)]
pub(crate) fn update_var_interior_key(
    bytes: &mut [u8],
    pk_len: usize,
    index: usize,
    new_key: &[u8],
) -> Result<(), LeafWriteError> {
    let count = var_interior_count(bytes)?;
    if index >= count {
        return Err(LeafWriteError::Corrupt);
    }
    let old_len = var_interior_stored_key(bytes, pk_len, index)?.len();
    if new_key.len() > old_len + var_interior_free(bytes, pk_len)? {
        return Err(LeafWriteError::Full);
    }
    let delta = old_len as i32 - new_key.len() as i32;
    let offset = var_move_keys(bytes, pk_len, index + 1, delta)?;
    bytes[offset..offset + new_key.len()].copy_from_slice(new_key);
    let at = VAR_INTERIOR_HEADER + index * VAR_INTERIOR_ENTRY;
    bytes[at..at + 4].copy_from_slice(&(offset as u32).to_be_bytes());
    Ok(())
}

/// Java `moveKeysRight` half of interior `split`: move the last
/// `count - split_index` entries of `left` into the prepared empty
/// interior `right`. Returns the split index.
#[allow(dead_code)]
pub(crate) fn split_var_interior(
    left: &mut [u8],
    right: &mut [u8],
    pk_len: usize,
) -> Result<usize, LeafWriteError> {
    let count = var_interior_count(left)?;
    if count == 0 || var_interior_count(right)? != 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let halfway = ((var_interior_key_offset(left, count - 1)? + left.len()) / 2) as i64;
    let split_index = var_offset_index(left, pk_len, halfway as usize)?;
    let right_count = count - split_index;
    if right_count == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    let left_offset = var_interior_key_offset(left, count - 1)?;
    let len = var_interior_key_offset(left, split_index - 1)? - left_offset;
    let right_offset = var_move_keys(right, pk_len, 0, -(len as i32))?;
    right[right_offset..right_offset + len].copy_from_slice(&left[left_offset..left_offset + len]);
    let entry_at = VAR_INTERIOR_HEADER + split_index * VAR_INTERIOR_ENTRY;
    right[VAR_INTERIOR_HEADER..VAR_INTERIOR_HEADER + right_count * VAR_INTERIOR_ENTRY]
        .copy_from_slice(&left[entry_at..entry_at + right_count * VAR_INTERIOR_ENTRY]);
    let correction = right_offset as i64 - left_offset as i64;
    for i in 0..right_count {
        let at = VAR_INTERIOR_HEADER + i * VAR_INTERIOR_ENTRY;
        let raw = u32::from_be_bytes(right[at..at + 4].try_into().unwrap()) as i64;
        right[at..at + 4].copy_from_slice(&((raw + correction) as u32).to_be_bytes());
    }
    left[2..6].copy_from_slice(&(split_index as u32).to_be_bytes());
    right[2..6].copy_from_slice(&(right_count as u32).to_be_bytes());
    Ok(split_index)
}

/// Build a fresh var interior image from `(separator, child)` entries
/// (Java `VarKeyInteriorNode` two-child constructor generalized):
/// header `[3][keyType][count]`, entries from offset 6, keys packed
/// from the tail in reverse index order. `bytes` is fully overwritten.
#[allow(dead_code)]
pub(crate) fn build_var_interior(
    bytes: &mut [u8],
    key_type: u8,
    entries: &[(Vec<u8>, i32)],
) -> Result<(), LeafWriteError> {
    bytes.fill(0);
    if VAR_INTERIOR_HEADER + entries.len() * VAR_INTERIOR_ENTRY > bytes.len() {
        return Err(LeafWriteError::Full);
    }
    bytes[0] = 3;
    bytes[1] = key_type;
    bytes[2..6].copy_from_slice(&(entries.len() as u32).to_be_bytes());
    let mut cursor = bytes.len();
    for (index, (key, child)) in entries.iter().enumerate() {
        cursor = cursor.checked_sub(key.len()).ok_or(LeafWriteError::Full)?;
        if cursor < VAR_INTERIOR_HEADER + (index + 1) * VAR_INTERIOR_ENTRY {
            return Err(LeafWriteError::Full);
        }
        bytes[cursor..cursor + key.len()].copy_from_slice(key);
        let at = VAR_INTERIOR_HEADER + index * VAR_INTERIOR_ENTRY;
        bytes[at..at + 4].copy_from_slice(&(cursor as u32).to_be_bytes());
        bytes[at + 4..at + 8].copy_from_slice(&child.to_be_bytes());
    }
    Ok(())
}

/// First separator index whose key is greater than `key` -- the insertion
/// point for a new sibling entry (Java `getKeyIndex` negation).
#[allow(dead_code)]
pub(crate) fn var_interior_lower_bound(
    bytes: &[u8],
    pk_len: usize,
    pk_signed: bool,
    key: &[u8],
) -> Result<usize, LeafWriteError> {
    let count = var_interior_count(bytes)?;
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let sep = var_interior_stored_key(bytes, pk_len, mid)?;
        match crate::db::btree::fieldkey::compare_var_keys(sep, key, pk_len, pk_signed) {
            core::cmp::Ordering::Less | core::cmp::Ordering::Equal => lo = mid + 1,
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    Ok(lo)
}
