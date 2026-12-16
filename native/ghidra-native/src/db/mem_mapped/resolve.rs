use super::*;

/* ------------------------------------------------------------------ *
 * Resolution (forward map + source-block walk + cycle detection)
 * ------------------------------------------------------------------ */

/// One step of the resolution walk: resolve `(block_id, offset)` — a view
/// offset inside `block_id` — to the terminal `(space_id, address)` that no
/// registered mapped record farther resolves.
///
/// `stack` holds every block id already entered on this walk (starting with
/// the queried block); re-entering one is [`GN_MEM_MAPPED_CYCLE`]. When the
/// forward-mapped address lands inside a source block that itself carries a
/// registered mapped record covering that address, the walk continues into
/// that record; anything else is terminal, subject to the source existing.
pub(crate) fn resolve_inner(
    bm: u64,
    block_id: i32,
    offset: i64,
    stack: &mut Vec<i32>,
) -> Result<(u32, i64), i32> {
    if stack.len() > MAX_RESOLVE_DEPTH {
        return Err(cycle("mapped resolution depth exceeded"));
    }
    let records = mapped_records(bm, block_id);
    let record = match covering_record(&records, offset) {
        Some(record) => record,
        None => {
            if records.is_empty() {
                return Err(unsupported(&format!(
                    "block {} has no mapped registration",
                    block_id
                )));
            }
            return Err(overflow(&format!(
                "mapped offset {} is outside every registered view of block {}",
                block_id, offset
            )));
        }
    };
    let offset_in_view = offset - record.sub_offset;
    // Forward map to a source-space address.
    let (space_id, address) = if record.kind == 0 {
        // Bit-mapped: view bit -> source byte, then the oracle's
        // `getBitOverlayByte` address arithmetic
        // (`mappedAddress.addNoWrap(blockOffset / 8)`).
        let byte_off = offset_in_view
            .checked_div(8)
            .ok_or_else(|| overflow("bit-mapped source offset overflow"))?;
        (
            record.source_space_id,
            add_no_wrap(record.source_base, byte_off)?,
        )
    } else {
        let source_off = map_offset(&record, offset_in_view)?;
        (
            record.source_space_id,
            add_no_wrap(record.source_base, source_off)?,
        )
    };
    // The terminal address must exist in a pushed source block: a mapped
    // address no block contains is the oracle's "No memory at address".
    let hit = match find_block_for_read(bm, space_id, address) {
        Some(hit) => hit,
        None => {
            return Err(overflow(&format!(
                "mapped address {} in space {} is outside every source block",
                address, space_id
            )))
        }
    };
    // Continue the walk only when the source block carries a mapped record
    // covering this address — the kernel-side mirror of Java recursing into
    // the source block's mapped sub-block (`checkMemoryWriteMappedBlock`).
    if let Some(next) = covering_record(&mapped_records(bm, hit.block_id), hit.block_offset) {
        let _ = next;
        if stack.contains(&hit.block_id) {
            return Err(cycle(&format!(
                "cyclic mapped access through block {}",
                hit.block_id
            )));
        }
        stack.push(hit.block_id);
        // The next offset is the address's offset inside the *view* of the
        // source block's mapped record. `hit.block_offset` is block-relative,
        // and the record's `sub_offset` is too, so the recursion's
        // `covering_record` finds it again; pass the block offset along.
        let resolved = resolve_inner(bm, hit.block_id, hit.block_offset, stack);
        stack.pop();
        return resolved;
    }
    Ok((space_id, address))
}

/* ------------------------------------------------------------------ *
 * Resolve / unmap (standalone entry points)
 * ------------------------------------------------------------------ */

/// Resolve a mapped view offset to its terminal source address.
///
/// `block_id`/`offset` name the view byte; on success `*out_addr` /
/// `*out_space` receive the fully resolved source address (through any
/// mapped chain, cycle-checked). Unregistered is `-20`, an out-of-view or
/// overflowing map is `-23`, a cycle is `-21`; failures write nothing.
#[no_mangle]
pub extern "C" fn gn_mem_mapped_resolve(
    bm: u64,
    block_id: i32,
    offset: i64,
    out_addr: *mut i64,
    out_space: *mut u32,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if offset < 0 {
            return illegal_arg(&format!("negative mapped offset {}", offset));
        }
        if out_addr.is_null() || out_space.is_null() {
            return illegal_arg("null resolve output");
        }
        let mut stack = vec![block_id];
        let (space_id, address) = match resolve_inner(bm, block_id, offset, &mut stack) {
            Ok(pair) => pair,
            Err(code) => return code,
        };
        // Safety: both outputs were checked non-NULL above.
        unsafe {
            *out_addr = address;
            *out_space = space_id;
        }
        GN_OK
    })
}

/// Reverse-map a source byte back to its view position inside `block_id`'s
/// mapped record (`skip_back` is the oracle's flag).
///
/// `src_offset` is relative to the record's source range start (the offset
/// the oracle's `getMappedAddress` consumes). A source byte with no view
/// owner — a skipped copy at the view tail — is `-20` and writes nothing;
/// negative offsets are `-2`; an unregistered block is `-20`.
#[no_mangle]
pub extern "C" fn gn_mem_mapped_unmap(
    bm: u64,
    block_id: i32,
    src_offset: i64,
    skip_back: i32,
    out_block_offset: *mut i64,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if src_offset < 0 {
            return illegal_arg(&format!("negative mapped source offset {}", src_offset));
        }
        if out_block_offset.is_null() {
            return illegal_arg("null unmap output");
        }
        let records = mapped_records(bm, block_id);
        if records.is_empty() {
            return unsupported(&format!("block {} has no mapped registration", block_id));
        }
        // The record whose source range owns this byte: the first (lowest
        // sub_offset) byte-mapped record satisfied by the reverse map. For
        // the single-record blocks this ABI serves today that is the only
        // record; multiple records are tried in view order and the first
        // that accepts the byte wins.
        let mut ordered: Vec<GnMemMappedSub> = records.clone();
        ordered.sort_by_key(|record| record.sub_offset);
        let mut last_err: i32 = GN_MEM_MAPPED_UNSUPPORTED;
        for record in &ordered {
            if record.kind != 1 {
                continue;
            }
            match unmap_offset(record, src_offset, skip_back != 0) {
                Ok(view_off) => {
                    let block_offset = record.sub_offset + view_off;
                    // Safety: checked non-NULL above.
                    unsafe { *out_block_offset = block_offset };
                    return GN_OK;
                }
                Err(code) => last_err = code,
            }
        }
        last_err
    })
}
