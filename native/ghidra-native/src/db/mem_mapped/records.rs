use super::*;

/* ------------------------------------------------------------------ *
 * Registration store access (mirror state in `MemStore::mapped`)
 * ------------------------------------------------------------------ */

/// A block's registered mapped records, copied out so no registry lock is
/// held while chains are touched (the `block_file_bytes_chains` pattern).
pub(crate) fn mapped_records(bm: u64, block_id: i32) -> Vec<GnMemMappedSub> {
    let registry = stores();
    registry
        .get(&bm)
        .and_then(|store| store.mapped.get(&block_id))
        .cloned()
        .unwrap_or_default()
}

/// The registered record covering byte `offset` of `block_id`'s view, if any.
///
/// Records never overlap in a well-formed push; the first covering record in
/// `sub_offset` order wins, matching the image walk's ascending order.
pub(crate) fn covering_record(records: &[GnMemMappedSub], offset: i64) -> Option<GnMemMappedSub> {
    let mut covering: Option<GnMemMappedSub> = None;
    for record in records {
        let end = record.sub_offset.checked_add(record.sub_length);
        if let Some(end) = end {
            if offset >= record.sub_offset && offset < end {
                match covering {
                    None => covering = Some(*record),
                    Some(current) if record.sub_offset < current.sub_offset => {
                        covering = Some(*record)
                    }
                    _ => {}
                }
            }
        }
    }
    covering
}

/* ------------------------------------------------------------------ *
 * Registration
 * ------------------------------------------------------------------ */

/// Validate one record before it is stored. Shape faults are `-2`; scheme
/// and kind faults are `-22` (design §3.2).
pub(crate) fn validate_record(record: &GnMemMappedSub) -> Result<(), i32> {
    if record.kind != 0 && record.kind != 1 {
        return Err(bad_scheme(&format!(
            "unknown mapped kind {} (0=BitMapped, 1=ByteMapped)",
            record.kind
        )));
    }
    if record.sub_offset < 0 {
        return Err(illegal_arg(&format!(
            "negative mapped sub_offset {}",
            record.sub_offset
        )));
    }
    if record.sub_length <= 0 {
        return Err(illegal_arg(&format!(
            "non-positive mapped sub_length {}",
            record.sub_length
        )));
    }
    if record.kind == 1 {
        // Byte-mapped: a valid scheme and no bit length.
        if record.length_bits != 0 {
            return Err(bad_scheme(
                "byte-mapped record carries length_bits; byte-mapped sub_length is in bytes",
            ));
        }
        if decode_scheme(record.mapping_scheme).is_none() {
            return Err(bad_scheme(&format!(
                "invalid byte mapping ratio encoding: {}",
                record.mapping_scheme
            )));
        }
    } else {
        // Bit-mapped: no scheme; the length is a bit count (`length_bits`
        // when set, else `sub_length` per the flags bit).
        if record.mapping_scheme != 0 {
            return Err(bad_scheme(
                "bit-mapped record carries a byte-mapping scheme",
            ));
        }
        if record.length_bits < 0 {
            return Err(illegal_arg(&format!(
                "negative bit-mapped length_bits {}",
                record.length_bits
            )));
        }
    }
    Ok(())
}

/// Register (or replace) the mapped records of one block: identity is
/// `(block_id, sub_offset)`; re-registering the same key replaces the old
/// record, so a re-push after a structural change is a no-op success when
/// nothing changed and an update when it did.
///
/// The whole array is validated before anything is stored, so a refused
/// record leaves the previous registration untouched. `count == 0` with any
/// array pointer (including NULL) is the legal empty push: it clears the
/// block's registration, exactly like an image replace with no mapped
/// sub-blocks would. A dead handle is `-1` before anything else.
#[no_mangle]
pub extern "C" fn gn_mem_mapped_register(bm: u64, subs: *const GnMemMappedSub, count: i32) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if count < 0 {
            return illegal_arg("negative mapped sub-block count");
        }
        let count = count as usize;
        if count > MAX_MAPPED_SUBS {
            return illegal_arg(&format!(
                "mapped sub-block count {} exceeds the limit of {}",
                count, MAX_MAPPED_SUBS
            ));
        }
        if count == 0 {
            // Legal empty push — clears every registration of the handle.
            // (One call carries one block's records; an empty push cannot
            // name a block, so it clears the handle's whole mirror.)
            let mut registry = stores();
            match registry.get_mut(&bm) {
                Some(store) => store.mapped.clear(),
                None => {}
            }
            return GN_OK;
        }
        if subs.is_null() {
            return illegal_arg("null mapped sub-block array");
        }
        if subs as usize % std::mem::align_of::<GnMemMappedSub>() != 0 {
            return illegal_arg("misaligned mapped sub-block array");
        }
        // Safety: checked non-NULL, aligned, and count bounded above.
        let raw = unsafe { slice::from_raw_parts(subs, count) };
        for record in raw {
            if let Err(code) = validate_record(record) {
                return code;
            }
        }
        let mut registry = stores();
        let store = registry.entry(bm).or_default();
        for record in raw {
            let block_records = store.mapped.entry(record.block_id).or_default();
            // Identity is (block_id, sub_offset): replace in place.
            match block_records
                .iter_mut()
                .find(|existing| existing.sub_offset == record.sub_offset)
            {
                Some(existing) => *existing = *record,
                None => block_records.push(*record),
            }
        }
        GN_OK
    })
}
