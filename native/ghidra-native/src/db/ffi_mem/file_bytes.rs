use super::*;

/* ------------------------------------------------------------------ *
 * T1 LS-1 U4 (A12): read-only mirror queries for the structure planner
 * ------------------------------------------------------------------ */

/// U4: the attached image of `block_id` in wire form, or `None` when the block
/// has no image in this manager.
///
/// The V3 rows do not persist a `FileBytes` segment's *chain* (only the
/// fileBytes id and the offset inside the layer chain), so the structure
/// planner reads the chain id back from the image the shell already attached
/// instead of inventing one. Read-only: it never opens a chain, never takes an
/// owner reference and never changes the store generation.
pub(crate) fn struct_image_subs(bm: u64, block_id: i32) -> Option<Vec<GnMemSub>> {
    let mut registry = stores();
    let store = registry.get_mut(&bm)?;
    let image = store.images.get(&block_id)?;
    Some(
        image
            .sub_blocks()
            .iter()
            .map(|sub| GnMemSub {
                kind: sub.kind as u8 as u32,
                chain_id: sub.chain_id,
                byte_len: sub.byte_len,
                block_offset: sub.block_offset as u64,
                chain_base: sub.chain_base as u64,
            })
            .collect(),
    )
}

/// U4: every block id that currently has an attached image in this manager.
///
/// `initializeBlocks` (`gn_mem_rebuild_from_tables`) uses it to detach the
/// images whose block row the tables no longer carry, so the mirror never keeps
/// a block the tables dropped.
pub(crate) fn struct_attached_blocks(bm: u64) -> Vec<i32> {
    let mut registry = stores();
    match registry.get_mut(&bm) {
        Some(store) => store.images.keys().copied().collect(),
        None => Vec::new(),
    }
}

/* ------------------------------------------------------------------ *
 * FileBytes layered write (U5, A14/A15)
 * ------------------------------------------------------------------ */

/// One write target: the resolved span, plus — for a `FileBytes` span whose
/// layer carries a chain record — the original chain it shadows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WriteTarget {
    pub(crate) span: Span,
    pub(crate) shadow: Option<ShadowSource>,
}

/// The layered chain a `FileBytes` write lands in and the original chain it
/// prefills from, with the layer length that bounds both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShadowSource {
    pub(crate) original_chain_id: i32,
    pub(crate) layered_chain_id: i32,
    pub(crate) layer_size: i64,
}

/// The layer record of `block_id` whose *original* chain is `chain_id`.
///
/// `None` means no record covers that layer: its `FileBytes` writes stay `-12`
/// and its reads stay served from the original chain alone.
pub(crate) fn shadow_source(bm: u64, block_id: i32, chain_id: i32) -> Option<ShadowSource> {
    let registry = stores();
    registry
        .get(&bm)
        .and_then(|store| store.file_bytes_chains.get(&block_id))
        .and_then(|records| {
            records
                .iter()
                .find(|record| record.original_chain_id == chain_id)
        })
        .map(|record| ShadowSource {
            original_chain_id: record.original_chain_id,
            layered_chain_id: record.layered_chain_id,
            layer_size: record.layer_size,
        })
}

/// The layer records of `block_id`, copied out so no registry lock is held
/// while the chains are used. Empty for an unattached block, or one with no
/// records.
pub(crate) fn block_file_bytes_chains(bm: u64, block_id: i32) -> Vec<GnMemFileBytesChain> {
    let registry = stores();
    registry
        .get(&bm)
        .and_then(|store| store.file_bytes_chains.get(&block_id))
        .cloned()
        .unwrap_or_default()
}

/// The real length of chain `id` in `bm`, or why it cannot be asked.
///
/// Used only by the record push: it takes no reference and opens nothing, so a
/// chain the image does not own stays untouched.
pub(crate) fn chain_length(bm: u64, id: i32) -> Result<i64, String> {
    let mut reason = String::new();
    let outcome = with_bm(bm, |m| {
        m.with_chained(id, |_, chained| Ok(i64::from(chained.length())))
            .map_err(|error| {
                reason = error.message().to_string();
                GN_MEM_UNAVAILABLE
            })
    });
    match outcome {
        Ok(length) => Ok(length),
        Err(_) => Err(if reason.is_empty() {
            format!("chain {} is not open in this manager", id)
        } else {
            reason
        }),
    }
}

/// The data nodes `[start, end)` touches in a layer of `layer_size` bytes with
/// `data_space` payload bytes per node, as `(node index, node start, node end)`
/// in layer offsets. `node end` is clamped to `layer_size`, because the last
/// node of a layer is a partial node (Java's `ChainedBuffer` clamps the same
/// way: `Math.min(size, dataSpace * (index + 1))` via its length check).
pub(crate) fn layer_nodes(start: i64, end: i64, data_space: i64, layer_size: i64) -> Vec<(i64, i64, i64)> {
    let mut nodes = Vec::new();
    if end <= start || data_space <= 0 {
        return nodes;
    }
    let first = start / data_space;
    let last = (end - 1) / data_space;
    for node in first..=last {
        let node_start = node * data_space;
        if node_start >= layer_size {
            break;
        }
        let node_end = ((node + 1) * data_space).min(layer_size);
        if node_end > node_start {
            nodes.push((node, node_start, node_end));
        }
    }
    nodes
}

/// The layered chain's payload-per-node geometry, checked against the record.
///
/// The record's `layer_size` must still be the chain's real length: a chain
/// that shrank or grew since the push would make the node windows and the
/// prefill extents describe bytes that are not the layer's. Out of range is
/// `-13` (the chain is not the layer this block writes to right now), never a
/// silent write into a chain of another shape.
pub(crate) fn layer_data_space(bm: u64, layered: i32, layer_size: i64) -> Result<i64, String> {
    let mut reason = String::new();
    let outcome = with_bm(bm, |m| {
        m.with_chained(layered, |_, chained| Ok(chained.shape()))
            .map_err(|error| {
                reason = error.message().to_string();
                GN_MEM_UNAVAILABLE
            })
    });
    match outcome {
        Ok(shape) => {
            if i64::from(shape.size) != layer_size || shape.data_space <= 0 {
                Err(format!(
                    "layered chain {} is {} byte(s) with {} byte(s) per node, but its \
                     layer record says {}",
                    layered, shape.size, shape.data_space, layer_size
                ))
            } else {
                Ok(i64::from(shape.data_space))
            }
        }
        Err(_) => Err(if reason.is_empty() {
            format!("chain {} is not open in this manager", layered)
        } else {
            reason
        }),
    }
}

/// The allocation state of the nodes `nodes` names: one `data_table` slot per
/// node, `>= 0` when the node is allocated. A slot past the table is reported
/// as unallocated (`-1`), which is what the `put`/`get` that follows then
/// refuses or serves from the original — the geometry check above makes that
/// case unreachable for a chain of the recorded length.
pub(crate) fn layer_slots(bm: u64, layered: i32, nodes: &[(i64, i64, i64)]) -> Result<Vec<i32>, String> {
    let first = match nodes.first() {
        Some(node) => node.0 as usize,
        None => return Ok(Vec::new()),
    };
    let last = match nodes.last() {
        Some(node) => node.0 as usize,
        None => return Ok(Vec::new()),
    };
    let mut reason = String::new();
    let outcome = with_bm(bm, |m| {
        m.with_chained(layered, |_, chained| {
            let table = chained.data_table();
            Ok((first..=last)
                .map(|index| table.get(index).copied().unwrap_or(-1))
                .collect::<Vec<i32>>())
        })
        .map_err(|error| {
            reason = error.message().to_string();
            GN_MEM_UNAVAILABLE
        })
    });
    match outcome {
        Ok(slots) => Ok(slots),
        Err(_) => Err(if reason.is_empty() {
            format!("chain {} is not open in this manager", layered)
        } else {
            reason
        }),
    }
}

/// Write `piece` into the *layered* chain of `span`, prefilling every data node
/// it touches that is still unallocated from the layer's original chain (U5,
/// R3).
///
/// Java allocates a missing data node on write inside
/// `ChainedBuffer.getBuffer(index)`, and for a `FileBytes` layer the new node is
/// initialized from the original chain over the node's **whole** extent
/// (`FileBytesAdapterV0.initializeAllocatedBuffer`, `FileBytesAdapterV0.java:
/// 116-136`). Byte-granular shadowing would give the same bytes for the written
/// piece but zeros — or stale bytes — for the rest of the node, so the prefill
/// is node-granular on purpose.
///
/// The chain is never written through the original id: that chain is shared,
/// read-only state of the file, and a write there would be visible outside the
/// `FileBytes`. A layered chain that cannot be read, is not the recorded length,
/// or is not open is `-13` — the bytes are this block's but native cannot reach
/// the layer (R15).
pub(crate) fn put_layered(bm: u64, span: &Span, shadow: ShadowSource, piece: &[u8]) -> Result<(), i32> {
    let layered = shadow.layered_chain_id;
    let original = shadow.original_chain_id;
    let layer_size = shadow.layer_size;
    let start = span.chain_offset;
    let end = start + span.len;
    let data_space = match layer_data_space(bm, layered, layer_size) {
        Ok(data_space) => data_space,
        Err(reason) => {
            return Err(unavailable(&format!(
                "layered chain {} could not take {} byte(s) at chain offset {}: {}",
                layered, span.len, start, reason
            )))
        }
    };
    let nodes = layer_nodes(start, end, data_space, layer_size);
    let slots = match layer_slots(bm, layered, &nodes) {
        Ok(slots) => slots,
        Err(reason) => {
            return Err(unavailable(&format!(
                "layered chain {} could not take {} byte(s) at chain offset {}: {}",
                layered, span.len, start, reason
            )))
        }
    };
    // The prefill extents, one per node that is still unallocated. Computed
    // before the write so the allocation decision and the write are one step.
    let prefills: Vec<(i64, i64)> = nodes
        .iter()
        .zip(&slots)
        .filter(|(_, slot)| **slot < 0)
        .map(|((_, node_start, node_end), _)| (*node_start, *node_end))
        .collect();
    let mut reason = String::new();
    let outcome = with_bm(bm, |m| {
        for (node_start, node_end) in &prefills {
            let mut shadow_bytes = vec![0u8; (*node_end - *node_start) as usize];
            m.with_chained(original, |m, source| {
                source.get_into(m, *node_start as i32, &mut shadow_bytes)
            })
            .map_err(|error| {
                reason = error.message().to_string();
                GN_MEM_UNAVAILABLE
            })?;
            m.with_chained(layered, |m, target| {
                target.put(m, *node_start as i32, &shadow_bytes)
            })
            .map_err(|error| {
                reason = error.message().to_string();
                GN_MEM_UNAVAILABLE
            })?;
        }
        m.with_chained(layered, |m, target| target.put(m, start as i32, piece))
            .map_err(|error| {
                reason = error.message().to_string();
                GN_MEM_UNAVAILABLE
            })?;
        Ok(())
    });
    match outcome {
        Ok(()) => Ok(()),
        Err(_) => Err(unavailable(&format!(
            "layered chain {} could not take {} byte(s) at chain offset {} (original chain \
             {}): {}",
            layered,
            span.len,
            start,
            original,
            if reason.is_empty() {
                "manager closed or unavailable"
            } else {
                reason.as_str()
            }
        ))),
    }
}

/// Read `piece` from the layered chain of `span`, node by node: an allocated
/// node is answered by the layered chain, an unallocated one by the original
/// chain at the same layer offset (U5, R4).
///
/// Java's `ChainedBuffer.getBuffer(index)` answers a missing node from its
/// shadow `DataSource` for exactly the requested range and does not allocate it
/// (`getBuffer` returns the shadow buffer, no `addBuffer`), so a read never
/// turns a sparse layer into an allocated one. The node split here is the same
/// one the write path uses; a layered chain that is not open or no longer has
/// the recorded length is `-13`, never a silent read of the original (a layered
/// chain is the only place a write could have landed, so "cannot read the
/// layered chain" is not the same statement as "the bytes are the original's").
pub(crate) fn read_file_bytes_layer(
    bm: u64,
    span: &Span,
    shadow: ShadowSource,
    piece: &mut [u8],
) -> Result<(), i32> {
    let layered = shadow.layered_chain_id;
    let original = shadow.original_chain_id;
    let layer_size = shadow.layer_size;
    let start = span.chain_offset;
    let end = start + span.len;
    let data_space = match layer_data_space(bm, layered, layer_size) {
        Ok(data_space) => data_space,
        Err(reason) => {
            return Err(unavailable(&format!(
                "layered chain {} could not serve {} byte(s) at chain offset {}: {}",
                layered, span.len, start, reason
            )))
        }
    };
    let nodes = layer_nodes(start, end, data_space, layer_size);
    let slots = match layer_slots(bm, layered, &nodes) {
        Ok(slots) => slots,
        Err(reason) => {
            return Err(unavailable(&format!(
                "layered chain {} could not serve {} byte(s) at chain offset {}: {}",
                layered, span.len, start, reason
            )))
        }
    };
    let mut reason = String::new();
    let outcome = with_bm(bm, |m| {
        for ((_, node_start, node_end), slot) in nodes.iter().zip(&slots) {
            let low = start.max(*node_start);
            let high = end.min(*node_end);
            if low >= high {
                continue;
            }
            let range = (low - start) as usize..(high - start) as usize;
            if *slot >= 0 {
                m.with_chained(layered, |m, chained| {
                    chained.get_into(m, low as i32, &mut piece[range])
                })
                .map_err(|error| {
                    reason = error.message().to_string();
                    GN_MEM_UNAVAILABLE
                })?;
            } else {
                m.with_chained(original, |m, source| {
                    source.get_into(m, low as i32, &mut piece[range])
                })
                .map_err(|error| {
                    reason = error.message().to_string();
                    GN_MEM_UNAVAILABLE
                })?;
            }
        }
        Ok(())
    });
    match outcome {
        Ok(()) => Ok(()),
        Err(_) => Err(unavailable(&format!(
            "layered chain {} could not serve {} byte(s) at chain offset {} (original chain \
             {}): {}",
            layered,
            span.len,
            start,
            original,
            if reason.is_empty() {
                "manager closed or unavailable"
            } else {
                reason.as_str()
            }
        ))),
    }
}

/// Body of [`gn_mem_set_file_bytes_chains`], inside the panic guard.
pub(crate) fn set_file_bytes_chains_at(
    bm: u64,
    block_id: i32,
    chains: *const GnMemFileBytesChain,
    count: i32,
    expected_epoch: Option<u64>,
) -> i32 {
    if let Err(code) = check_handle(bm) {
        return code;
    }
    if count < 0 {
        return illegal_arg(&format!("negative layer count {}", count));
    }
    let count = count as usize;
    if count > MAX_FILE_BYTES_LAYERS {
        // Bounded before the slice exists, like `decode_image` does for sub-blocks.
        return illegal_arg(&format!(
            "layer count {} exceeds the limit of {}",
            count, MAX_FILE_BYTES_LAYERS
        ));
    }
    if count == 0 {
        // A push of no layers clears the block's records. Always safe: clearing
        // only narrows writes back to `-12` and reads back to the original.
        let mut registry = stores();
        let store = registry.entry(bm).or_default();
        if store.file_bytes_chains.remove(&block_id).is_some() {
            store.generation = store.generation.wrapping_add(1);
        }
        return GN_OK;
    }
    if chains.is_null() {
        return illegal_arg("null layer array");
    }
    if chains as usize % std::mem::align_of::<GnMemFileBytesChain>() != 0 {
        return illegal_arg("misaligned layer array");
    }
    // Safety: `chains` was checked non-NULL and aligned and `count` is in
    // `1..=MAX_FILE_BYTES_LAYERS`, so the caller's contract is `count`
    // initialised records.
    let raw = unsafe { slice::from_raw_parts(chains, count) };
    let mut records: Vec<GnMemFileBytesChain> = Vec::with_capacity(raw.len());
    let mut seen: BTreeSet<i32> = BTreeSet::new();
    for (index, entry) in raw.iter().enumerate() {
        if entry.layer < 0 {
            return illegal_arg(&format!(
                "layer record {} has negative layer {}",
                index, entry.layer
            ));
        }
        if let Some(last) = records.last() {
            if entry.layer <= last.layer {
                return illegal_arg(&format!(
                    "layer record {} names layer {}, which is not after the previous layer {}",
                    index, entry.layer, last.layer
                ));
            }
        }
        if entry.original_chain_id < 0 || entry.layered_chain_id < 0 {
            return illegal_arg(&format!(
                "layer record {} names a negative chain id (original {}, layered {})",
                index, entry.original_chain_id, entry.layered_chain_id
            ));
        }
        if entry.original_chain_id == entry.layered_chain_id {
            return illegal_arg(&format!(
                "layer record {} uses chain {} as both its original and its layered chain",
                index, entry.original_chain_id
            ));
        }
        if entry.layer_size <= 0 || entry.layer_size > i64::from(i32::MAX) {
            return illegal_arg(&format!(
                "layer record {} has layer size {}, which is not a positive ChainedBuffer length",
                index, entry.layer_size
            ));
        }
        if !seen.insert(entry.original_chain_id) || !seen.insert(entry.layered_chain_id) {
            return illegal_arg(&format!(
                "layer record {} reuses a chain id: a chain belongs to exactly one layer role",
                index
            ));
        }
        records.push(*entry);
    }
    // The records must describe the image that is attached right now: the block
    // must have one at all, and every `FileBytes` segment must lie inside the
    // layer its record names. A segment whose layer has no record is left alone
    // (it keeps refusing with `-12`); a segment that runs past its layer's
    // record would be written where the layer has no bytes.
    {
        let registry = stores();
        let store = match registry.get(&bm) {
            Some(store) => store,
            None => return illegal_arg(&format!("block {} is not attached", block_id)),
        };
        let image = match store.images.get(&block_id) {
            Some(image) => image,
            None => return illegal_arg(&format!("block {} is not attached", block_id)),
        };
        for span in image
            .sub_blocks()
            .iter()
            .filter(|span| matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive))
        {
            let record = match records
                .iter()
                .find(|record| record.original_chain_id == span.chain_id)
            {
                Some(record) => record,
                None => continue,
            };
            // A FileBytes sub-block's window in its layer chain starts at
            // `chain_base` (resolve re-bases to `chain_base + local`, and a
            // segment's first byte is local 0), so that is what must fit.
            let fits = span
                .chain_base
                .checked_add(span.byte_len)
                .is_some_and(|end| end <= record.layer_size);
            if !fits {
                return illegal_arg(&format!(
                    "block {} file-bytes segment at chain offset {} for {} byte(s) does not \
                     fit layer {} (original chain {}) of {} byte(s)",
                    block_id,
                    span.chain_base,
                    span.byte_len,
                    record.layer,
                    record.original_chain_id,
                    record.layer_size
                ));
            }
        }
    }
    // Take one owner reference per layered chain first. The original chains are
    // already owned by the image; the layered ones are new to the store, so they
    // must stay open for as long as the records do (a detach or a replaced image
    // releases them through `owned`). Opening first also means a layered chain
    // the shell has closed can be rebuilt from its pages, exactly like a chain
    // the image names.
    let layered_ids: BTreeSet<i32> = records
        .iter()
        .map(|record| record.layered_chain_id)
        .collect();
    let (owned, unavailable_ids) = match open_chains(bm, &layered_ids) {
        Ok(sets) => sets,
        Err(code) => return code,
    };
    if let Some(missing) = unavailable_ids.iter().next() {
        // Nothing was kept: every ref this call took is given back, and the
        // records are not stored, so a half-configured layer set never applies.
        release_chains(bm, &owned);
        return illegal_arg(&format!("layered chain {} could not be opened", missing));
    }
    // Both chains of every record must be readable and really as long as the
    // record says: a write prefills from the original and lands in the layered
    // chain over exactly `layer_size` bytes, so a chain of another length would
    // put the layer's tail in the wrong place.
    for record in &records {
        for (id, named) in [
            (record.original_chain_id, "original"),
            (record.layered_chain_id, "layered"),
        ] {
            match chain_length(bm, id) {
                Ok(length) if length == record.layer_size => {}
                Ok(length) => {
                    release_chains(bm, &owned);
                    return illegal_arg(&format!(
                        "layer {} {} chain {} is {} byte(s), but its record says {}",
                        record.layer, named, id, length, record.layer_size
                    ));
                }
                Err(reason) => {
                    release_chains(bm, &owned);
                    return illegal_arg(&format!(
                        "layer {} {} chain {} cannot be read: {}",
                        record.layer, named, id, reason
                    ));
                }
            }
        }
    }
    let stored = {
        let mut registry = stores();
        let store = registry.entry(bm).or_default();
        if !store.images.contains_key(&block_id)
            || expected_epoch.is_some_and(|epoch| store.image_epoch.get(&block_id) != Some(&epoch))
        {
            // The image went away (or was replaced) between validation and
            // here; `detach`/the replace would have removed the records anyway.
            false
        } else {
            store
                .owned
                .entry(block_id)
                .or_default()
                .extend(owned.iter().copied());
            store.file_bytes_chains.insert(block_id, records);
            store.generation = store.generation.wrapping_add(1);
            true
        }
    };
    if !stored {
        release_chains(bm, &owned);
        return illegal_arg(&format!("block {} is not attached", block_id));
    }
    GN_OK
}

/// Push (or clear) the `FileBytes` layer records of `block_id` (U5).
///
/// `chains[0..count]` is the block's layers, in strictly ascending `layer`
/// order; each record pairs the layer's original chain (what the image names and
/// the read path shadows) with its layered chain (where a write lands) and the
/// layer length both chains must have. The array is copied: the caller's
/// storage is not held after the call.
///
/// `count == 0` clears the block's records (writes fall back to `-12`, reads to
/// the original alone); any `count` is accepted for an attached block whose
/// older records it replaces. A block that is not attached, a negative `count`,
/// a misaligned or NULL array, a record with a negative layer or chain id, a
/// repeated layer, a non-ascending layer, a chain id used twice, a non-positive
/// or over-`i32` layer size, a segment that does not fit its layer's record, or
/// a chain whose length differs from the record is `-2` and leaves the previous
/// records in place. A layered chain that cannot be opened is `-2` too.
///
/// This is mirror state: it is dropped by the next [`gn_mem_attach`] /
/// [`gn_mem_reload`] of the block, by [`gn_mem_detach`], and by a later call
/// with `count == 0`.
#[no_mangle]
pub extern "C" fn gn_mem_set_file_bytes_chains(
    bm: u64,
    block_id: i32,
    chains: *const GnMemFileBytesChain,
    count: i32,
) -> i32 {
    ffi_body!({ set_file_bytes_chains_at(bm, block_id, chains, count, None) })
}

/// Whether `block_id` currently carries `FileBytes` layer records (U5).
///
/// `1` when at least one record is stored, `0` when it is not (including a block
/// with no image), and `-1` for a handle that does not resolve. A probe, not a
/// guarantee: the shell compares it with its own
/// `canRouteFileBytesWrite` state to know whether a write can be routed at all.
#[no_mangle]
pub extern "C" fn gn_mem_has_file_bytes_chains(bm: u64, block_id: i32) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        let present = stores().get(&bm).is_some_and(|store| {
            store
                .file_bytes_chains
                .get(&block_id)
                .is_some_and(|records| !records.is_empty())
        });
        if present {
            1
        } else {
            0
        }
    })
}
