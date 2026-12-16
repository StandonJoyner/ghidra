use super::*;

/* ---- var-key leaf mutation (LS-3 T2 Phase 3 probe, DA131) ---- *
 *
 * Single-leaf insert/delete on the raw node image, mirroring Java
 * `VarKeyRecordNode.insertRecord`/`remove` byte-for-byte: records pack
 * from the buffer tail in reverse index order, the entry table shifts
 * in place, and all offsets are absolute. Deliberate probe scope limits:
 * no splits (a full leaf is an error, never a new node), no indirect
 * chained bodies, no update-in-place. The engine integration that owns
 * splits/appends is the Phase 3 main batch; this proves the on-disk
 * write format matches Java's by byte equality against a captured leaf.
 */
#[allow(dead_code)] // probe scope: engine integration lands in Phase 3
pub(crate) const VAR_LEAF_HEADER: usize = 14; // VARKEY_HEADER_SIZE (6) + LEAF_LINKS_SIZE (8)
#[allow(dead_code)]
pub(crate) const VAR_LEAF_ENTRY: usize = 5; // [keyOffset:4][indirect flag:1]

#[allow(dead_code)]
pub(crate) fn var_leaf_count(bytes: &[u8]) -> Result<usize, LeafWriteError> {
    if bytes.len() < VAR_LEAF_HEADER || bytes[0] != 4 {
        return Err(LeafWriteError::Corrupt);
    }
    Ok(u32::from_be_bytes(bytes[2..6].try_into().unwrap()) as usize)
}

#[allow(dead_code)]
pub(crate) fn var_leaf_key_offset(bytes: &[u8], index: usize) -> Result<usize, LeafWriteError> {
    let at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    let raw = bytes.get(at..at + 4).ok_or(LeafWriteError::Corrupt)?;
    Ok(u32::from_be_bytes(raw.try_into().unwrap()) as usize)
}

#[allow(dead_code)]
pub(crate) fn var_leaf_stored_key<'a>(
    bytes: &'a [u8],
    pk_len: usize,
    index: usize,
) -> Result<&'a [u8], LeafWriteError> {
    let offset = var_leaf_key_offset(bytes, index)?;
    let len = var_key_len(Some(pk_len), bytes, offset).map_err(|_| LeafWriteError::Corrupt)?;
    bytes
        .get(offset..offset + len)
        .ok_or(LeafWriteError::Corrupt)
}

/// Lower-bound index of `key` among the leaf's rows (Java `getKeyIndex`
/// insertion point): Ok(index) or Err(Exists) via the returned flag.
#[allow(dead_code)]
pub(crate) fn var_leaf_lower_bound(
    bytes: &[u8],
    pk_len: usize,
    pk_signed: bool,
    key: &[u8],
    count: usize,
) -> Result<(usize, bool), LeafWriteError> {
    let (mut lo, mut hi) = (0usize, count);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let existing = var_leaf_stored_key(bytes, pk_len, mid)?;
        match crate::db::btree::fieldkey::compare_var_keys(existing, key, pk_len, pk_signed) {
            core::cmp::Ordering::Less => lo = mid + 1,
            core::cmp::Ordering::Equal => return Ok((mid, true)),
            core::cmp::Ordering::Greater => hi = mid,
        }
    }
    Ok((lo, false))
}

/// Insert `(key, body)` into a var-key leaf image, Java `insertRecord`
/// semantics for the inline case. `order` must be the variable-string
/// order for the table's key type (`for_key_type(0x34 | 0x84)`).
#[allow(dead_code)] // probe scope: engine integration lands in Phase 3
pub(crate) fn insert_var_key(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
    body: &[u8],
) -> Result<(), LeafWriteError> {
    let Some((pk_len, pk_signed)) = order.var_pk() else {
        return Err(LeafWriteError::Unsupported);
    };
    let count = var_leaf_count(bytes)?;
    if VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY > bytes.len() {
        return Err(LeafWriteError::Corrupt);
    }
    let (index, exists) = var_leaf_lower_bound(bytes, pk_len, pk_signed, key, count)?;
    if exists {
        return Err(LeafWriteError::Exists);
    }
    // Java's inline ceiling: bodies that cannot leave at least four
    // records per node go indirect (chained) -- out of probe scope.
    let max_record =
        ((bytes.len() - VAR_LEAF_HEADER) >> 2).saturating_sub(VAR_LEAF_ENTRY + key.len());
    if body.len() > max_record {
        return Err(LeafWriteError::TooLarge);
    }
    let data_end = if count == 0 {
        bytes.len()
    } else {
        var_leaf_key_offset(bytes, count - 1)?
    };
    let free = data_end
        .checked_sub(VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY)
        .ok_or(LeafWriteError::Corrupt)?;
    let total = key.len() + body.len();
    if total + VAR_LEAF_ENTRY > free {
        return Err(LeafWriteError::Full);
    }
    // moveRecords(index, -(total)): shift records index..count down by
    // `total`, opening the gap the new record lands in.
    let insert_offset = if index == count {
        data_end - total
    } else {
        let start = var_leaf_key_offset(bytes, count - 1)?;
        let end = if index == 0 {
            bytes.len()
        } else {
            var_leaf_key_offset(bytes, index - 1)?
        };
        bytes.copy_within(start..end, start - total);
        for i in index..count {
            let off = var_leaf_key_offset(bytes, i)? - total;
            let at = VAR_LEAF_HEADER + i * VAR_LEAF_ENTRY;
            bytes[at..at + 4].copy_from_slice(&(off as u32).to_be_bytes());
        }
        end - total
    };
    // Entry-table shift, then the new entry itself.
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    bytes.copy_within(
        entry_at..VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY,
        entry_at + VAR_LEAF_ENTRY,
    );
    bytes[entry_at..entry_at + 4].copy_from_slice(&(insert_offset as u32).to_be_bytes());
    bytes[entry_at + 4] = 0;
    bytes[2..6].copy_from_slice(&((count + 1) as u32).to_be_bytes());
    bytes[insert_offset..insert_offset + key.len()].copy_from_slice(key);
    bytes[insert_offset + key.len()..insert_offset + total].copy_from_slice(body);
    Ok(())
}

/// Delete the row with `key` from a var-key leaf image (Java `remove`).
///
/// An indirect entry's chained body is *not* touched here: the caller owns
/// that buffer (see [`var_leaf_chain_id`]) and must release it.
#[allow(dead_code)] // probe scope: engine integration lands in Phase 3
pub(crate) fn delete_var_key(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<(), LeafWriteError> {
    let Some((pk_len, pk_signed)) = order.var_pk() else {
        return Err(LeafWriteError::Unsupported);
    };
    let count = var_leaf_count(bytes)?;
    let (index, exists) = var_leaf_lower_bound(bytes, pk_len, pk_signed, key, count)?;
    if !exists {
        return Err(LeafWriteError::NotFound);
    }
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    let off = var_leaf_key_offset(bytes, index)?;
    let full_len = if index == 0 {
        bytes.len() - off
    } else {
        var_leaf_key_offset(bytes, index - 1)? - off
    };
    // moveRecords(index + 1, +full_len): pull later records up over the gap.
    if index + 1 < count {
        let start = var_leaf_key_offset(bytes, count - 1)?;
        let end = off;
        bytes.copy_within(start..end, start + full_len);
        for i in (index + 1)..count {
            let shifted = var_leaf_key_offset(bytes, i)? + full_len;
            let at = VAR_LEAF_HEADER + i * VAR_LEAF_ENTRY;
            bytes[at..at + 4].copy_from_slice(&(shifted as u32).to_be_bytes());
        }
    }
    bytes.copy_within(
        entry_at + VAR_LEAF_ENTRY..VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY,
        entry_at,
    );
    bytes[2..6].copy_from_slice(&((count - 1) as u32).to_be_bytes());
    Ok(())
}

/* ---- var-key record update / chained body write (G7) ---- *
 *
 * Java semantics ported here (`db/VarKeyRecordNode.java`):
 *   - `putRecord` on an existing key calls `updateRecord`, which rewrites the
 *     record in place and only falls back to delete+reinsert when the grown
 *     record does not fit (`updateRecord:723-725`);
 *   - bodies longer than `maxRecordLength` (`:682`, `:745`) leave a 4 byte
 *     chained buffer id in the record and set the entry's indirect flag
 *     (`:504-515`, id written at `offset + keyLen`, `:771`).
 * The chained buffer itself is owned by `db/chained.rs` (contract §2, L0);
 * these helpers only decide what the leaf image looks like.
 */

/// Java `VarKeyRecordNode.maxRecordLength`: the inline body ceiling that
/// keeps at least four records per node.
pub(crate) fn var_leaf_inline_max(bytes_len: usize, key_len: usize) -> usize {
    ((bytes_len - VAR_LEAF_HEADER) >> 2).saturating_sub(VAR_LEAF_ENTRY + key_len)
}

/// What a var-key leaf currently holds for `key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VarLeafEntry {
    /// Body stored inline; `body_len` is its length in the leaf image.
    Inline { body_len: usize },
    /// Body stored in a chained buffer; the leaf holds only the id.
    Indirect { chain_id: i32 },
}

pub(crate) fn var_leaf_entry_parts(
    bytes: &[u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<(usize, usize, usize), LeafWriteError> {
    let Some((pk_len, pk_signed)) = order.var_pk() else {
        return Err(LeafWriteError::Unsupported);
    };
    let count = var_leaf_count(bytes)?;
    let (index, exists) = var_leaf_lower_bound(bytes, pk_len, pk_signed, key, count)?;
    if !exists {
        return Err(LeafWriteError::NotFound);
    }
    let off = var_leaf_key_offset(bytes, index)?;
    let full_len = if index == 0 {
        bytes
            .len()
            .checked_sub(off)
            .ok_or(LeafWriteError::Corrupt)?
    } else {
        var_leaf_key_offset(bytes, index - 1)?
            .checked_sub(off)
            .ok_or(LeafWriteError::Corrupt)?
    };
    Ok((index, off, full_len))
}

/// Inspect the entry for `key`: `None` when the key is absent.
pub(crate) fn var_leaf_entry_state(
    bytes: &[u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<Option<VarLeafEntry>, LeafWriteError> {
    let (index, off, full_len) = match var_leaf_entry_parts(bytes, order, key) {
        Ok(parts) => parts,
        Err(LeafWriteError::NotFound) => return Ok(None),
        Err(error) => return Err(error),
    };
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    if bytes.get(entry_at + 4).copied().unwrap_or(0) != 0 {
        let at = off + key.len();
        let raw = bytes.get(at..at + 4).ok_or(LeafWriteError::Corrupt)?;
        return Ok(Some(VarLeafEntry::Indirect {
            chain_id: i32::from_be_bytes(raw.try_into().unwrap()),
        }));
    }
    Ok(Some(VarLeafEntry::Inline {
        body_len: full_len
            .checked_sub(key.len())
            .ok_or(LeafWriteError::Corrupt)?,
    }))
}

/// Chain id of the entry for `key`, when it stores its body indirectly.
pub(crate) fn var_leaf_chain_id(
    bytes: &[u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
) -> Result<Option<i32>, LeafWriteError> {
    match var_leaf_entry_state(bytes, order, key)? {
        Some(VarLeafEntry::Indirect { chain_id }) => Ok(Some(chain_id)),
        _ => Ok(None),
    }
}

/// Free bytes between the entry table and the lowest record (Java
/// `VarKeyRecordNode.getFreeSpace`).
pub(crate) fn var_leaf_free(bytes: &[u8], count: usize) -> Result<usize, LeafWriteError> {
    let data_end = if count == 0 {
        bytes.len()
    } else {
        var_leaf_key_offset(bytes, count - 1)?
    };
    data_end
        .checked_sub(VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY)
        .ok_or(LeafWriteError::Corrupt)
}

/// Move records `from..count` by `delta` bytes (positive = toward the buffer
/// tail) and rewrite their entry offsets (Java `VarKeyRecordNode.moveRecords`).
/// Returns the byte offset `end + delta` Java uses as the insertion offset of
/// the new record (Java `moveRecords:543-568`).
pub(crate) fn var_leaf_move_records(
    bytes: &mut [u8],
    count: usize,
    from: usize,
    delta: isize,
) -> Result<usize, LeafWriteError> {
    if from > count {
        return Err(LeafWriteError::Corrupt);
    }
    // Appended record: nothing to move, the new record lands after the tail.
    if from == count {
        let end = if count == 0 {
            bytes.len()
        } else {
            var_leaf_key_offset(bytes, count - 1)?
        };
        return (end as isize)
            .checked_add(delta)
            .map(|offset| offset as usize)
            .ok_or(LeafWriteError::Corrupt);
    }
    // The moved block runs from the lowest record up to the record before
    // `from`; for `from == 0` it runs to the leaf tail.
    let start = var_leaf_key_offset(bytes, count - 1)?;
    let end = if from == 0 {
        bytes.len()
    } else {
        var_leaf_key_offset(bytes, from - 1)?
    };
    if delta != 0 {
        let target = (start as isize)
            .checked_add(delta)
            .ok_or(LeafWriteError::Corrupt)? as usize;
        bytes.copy_within(start..end, target);
        for i in from..count {
            let shifted = (var_leaf_key_offset(bytes, i)? as isize)
                .checked_add(delta)
                .ok_or(LeafWriteError::Corrupt)? as usize;
            let at = VAR_LEAF_HEADER + i * VAR_LEAF_ENTRY;
            bytes[at..at + 4].copy_from_slice(&(shifted as u32).to_be_bytes());
        }
    }
    (end as isize)
        .checked_add(delta)
        .map(|offset| offset as usize)
        .ok_or(LeafWriteError::Corrupt)
}

/// Write `key` + `body` at `offset` and point entry `index` at it.
pub(crate) fn var_leaf_write_record(
    bytes: &mut [u8],
    index: usize,
    offset: usize,
    key: &[u8],
    body: &[u8],
    indirect: bool,
) -> Result<(), LeafWriteError> {
    let end = offset
        .checked_add(key.len() + body.len())
        .ok_or(LeafWriteError::Corrupt)?;
    if end > bytes.len() {
        return Err(LeafWriteError::Full);
    }
    bytes[offset..offset + key.len()].copy_from_slice(key);
    bytes[offset + key.len()..end].copy_from_slice(body);
    let at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    bytes[at..at + 4].copy_from_slice(&(offset as u32).to_be_bytes());
    bytes[at + 4] = u8::from(indirect);
    Ok(())
}

/// Rewrite the body of an existing inline entry in place (Java
/// `VarKeyRecordNode.updateRecord`). `Ok(false)` means the grown record does
/// not fit next to its neighbours and the caller must fall back to
/// delete+reinsert (`updateRecord:723-725`).
pub(crate) fn update_var_key_inline(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
    body: &[u8],
) -> Result<bool, LeafWriteError> {
    let (index, off, full_len) = var_leaf_entry_parts(bytes, order, key)?;
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    if bytes.get(entry_at + 4).copied().unwrap_or(0) != 0 {
        return Err(LeafWriteError::Indirect);
    }
    if body.len() > var_leaf_inline_max(bytes.len(), key.len()) {
        return Err(LeafWriteError::TooLarge);
    }
    let count = var_leaf_count(bytes)?;
    let old_body = full_len
        .checked_sub(key.len())
        .ok_or(LeafWriteError::Corrupt)?;
    let shift = old_body as isize - body.len() as isize;
    if shift < 0 {
        let free = var_leaf_free(bytes, count)?;
        if body.len() > old_body.saturating_add(free) {
            return Ok(false);
        }
    }
    var_leaf_move_records(bytes, count, index + 1, shift)?;
    let new_off = (off as isize)
        .checked_add(shift)
        .ok_or(LeafWriteError::Corrupt)? as usize;
    var_leaf_write_record(bytes, index, new_off, key, body, false)?;
    Ok(true)
}

/// Turn an existing inline entry into an indirect one, keeping only the
/// chain id (Java `updateRecord:682-701`).
pub(crate) fn update_var_key_to_indirect(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
    chain_id: i32,
) -> Result<(), LeafWriteError> {
    let (index, off, full_len) = var_leaf_entry_parts(bytes, order, key)?;
    let count = var_leaf_count(bytes)?;
    let old_body = full_len
        .checked_sub(key.len())
        .ok_or(LeafWriteError::Corrupt)?;
    // Java writes the id over the old body tail and then shifts by
    // `oldLen - 4`; both steps require the body to be longer than the id.
    if old_body < 4 {
        return Err(LeafWriteError::Corrupt);
    }
    let shift = old_body as isize - 4;
    var_leaf_move_records(bytes, count, index + 1, shift)?;
    let new_off = (off as isize)
        .checked_add(shift)
        .ok_or(LeafWriteError::Corrupt)? as usize;
    var_leaf_write_record(bytes, index, new_off, key, &chain_id.to_be_bytes(), true)?;
    Ok(())
}

/// Turn an existing indirect entry back into an inline one (Java
/// `updateRecord:702-704`). `Ok(false)` when the body does not fit.
pub(crate) fn update_var_key_to_inline(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
    body: &[u8],
) -> Result<bool, LeafWriteError> {
    let (index, off, full_len) = var_leaf_entry_parts(bytes, order, key)?;
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    if bytes.get(entry_at + 4).copied().unwrap_or(0) == 0 {
        return Err(LeafWriteError::Corrupt);
    }
    if body.len() > var_leaf_inline_max(bytes.len(), key.len()) {
        return Err(LeafWriteError::TooLarge);
    }
    let count = var_leaf_count(bytes)?;
    let old_body = full_len
        .checked_sub(key.len())
        .ok_or(LeafWriteError::Corrupt)?;
    let shift = old_body as isize - body.len() as isize;
    if shift < 0 {
        let free = var_leaf_free(bytes, count)?;
        if body.len() > old_body.saturating_add(free) {
            return Ok(false);
        }
    }
    var_leaf_move_records(bytes, count, index + 1, shift)?;
    let new_off = (off as isize)
        .checked_add(shift)
        .ok_or(LeafWriteError::Corrupt)? as usize;
    var_leaf_write_record(bytes, index, new_off, key, body, false)?;
    Ok(true)
}

/// Insert a new entry whose body lives in a chained buffer (Java
/// `insertRecord` indirect branch, `:745-777`).
pub(crate) fn insert_var_key_indirect(
    bytes: &mut [u8],
    order: crate::db::table::KeyOrder,
    key: &[u8],
    chain_id: i32,
) -> Result<(), LeafWriteError> {
    let Some((pk_len, pk_signed)) = order.var_pk() else {
        return Err(LeafWriteError::Unsupported);
    };
    let count = var_leaf_count(bytes)?;
    let (index, exists) = var_leaf_lower_bound(bytes, pk_len, pk_signed, key, count)?;
    if exists {
        return Err(LeafWriteError::Exists);
    }
    let body = chain_id.to_be_bytes();
    let total = key.len() + body.len();
    let free = var_leaf_free(bytes, count)?;
    if total + VAR_LEAF_ENTRY > free {
        return Err(LeafWriteError::Full);
    }
    let insert_offset = var_leaf_move_records(bytes, count, index, -(total as isize))?;
    let entry_at = VAR_LEAF_HEADER + index * VAR_LEAF_ENTRY;
    bytes.copy_within(
        entry_at..VAR_LEAF_HEADER + count * VAR_LEAF_ENTRY,
        entry_at + VAR_LEAF_ENTRY,
    );
    bytes[2..6].copy_from_slice(&((count + 1) as u32).to_be_bytes());
    var_leaf_write_record(bytes, index, insert_offset, key, &body, true)?;
    Ok(())
}
