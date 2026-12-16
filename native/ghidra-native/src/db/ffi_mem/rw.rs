use super::*;

/* ------------------------------------------------------------------ *
 * Read path
 * ------------------------------------------------------------------ */

/// Resolve a block-relative read and decide, before a byte moves, whether it can
/// be served at all (R9, R15).
///
/// The returned span vector is owned, so the registry lock is gone by the time
/// the copy runs; a read therefore never holds two locks, and the span set and
/// [`MemStore::file_bytes_hits`] always move together.
///
/// * An unattached `block_id` is `-2`: a block id the manager never pushed is an
///   illegal argument, not "these bytes are elsewhere". `offset >= block_len`
///   never reaches here as an error — [`BlockImage::resolve`] clamps it to an
///   empty span set, which the caller turns into a count of `0` (R3).
/// * Every `FileBytes` span is **served** (ABI v1.1): its length is added to the
///   handle's `file_bytes_hits` and the span is copied from its layer's chain at
///   `chain_base + local`, exactly like a `Buffer` span. The counter no longer
///   measures a hole — it measures how much of the read the kernel produced from
///   `FileBytes` bytes, which is what the Java-side coverage assertion compares
///   against its own path.
/// * Any mapped span: `-12` without counting (R9). Checked after the
///   `FileBytes` accounting, so a request that touches both is counted for the
///   `FileBytes` part and then refused whole — never silently half-served.
/// * A span naming a chain this store recorded as unopenable when the image
///   arrived: `-13` before the write (R15), after the `-12` checks, because
///   "not this block's bytes" describes the block itself and must keep counting.
///   `Buffer` and `FileBytes` spans both have a chain and both are checked.
/// * A span whose chain offset does not fit `i32` is `-12` (R10: Java's
///   `ChainedBuffer` addresses with `int`, so 2 GiB is an existing invariant of
///   both layers, not a limit this ABI invents). It is a `-12` and not a `-2`
///   because the bytes really are this block's: no chain in either layer can
///   reach them, which is precisely "this path cannot serve them, Java must".
///   Checked last, after the `FileBytes` accounting, so a >2 GiB block's
///   coverage count is never lost to the refusal.
pub(crate) fn plan_spans(
    bm: u64,
    block_id: i32,
    offset: i64,
    len: i64,
    count_file_bytes: bool,
) -> Result<Vec<Span>, i32> {
    let mut registry = stores();
    let store = match registry.get_mut(&bm) {
        Some(store) => store,
        None => return Err(illegal_arg(&format!("block {} is not attached", block_id))),
    };
    let spans = match store.images.get(&block_id) {
        Some(image) => image
            .resolve(offset, len)
            .map_err(|message| illegal_arg(&message))?,
        None => return Err(illegal_arg(&format!("block {} is not attached", block_id))),
    };
    let file_bytes: i64 = spans
        .iter()
        .filter(|span| matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive))
        .map(|span| span.len)
        .sum();
    if count_file_bytes && file_bytes > 0 {
        // Saturating: the counter is a diagnostic, so wrapping it around in a
        // long-lived program would be the one way it could lie.
        store.file_bytes_hits = store.file_bytes_hits.saturating_add(file_bytes as u64);
    }
    // T1 LS-1 C5c: a mapped span is served when its block carries a registered
    // mapped record covering the span (the registration was pushed after the
    // image arrived, same generation). Without that registration the old
    // single-block answer stays `-12` (OQ-9): the shell's existing fail-closed
    // path still hands these bytes back to Java. Checked after the FileBytes
    // accounting so a window touching both still counts its FileBytes part.
    for span in spans
        .iter()
        .filter(|span| matches!(span.kind, SubKind::BitMapped | SubKind::ByteMapped))
    {
        // Same-lock coverage check (T1 LS-1 C5c): the registry lock is
        // already held, so this must NOT go through
        // `mapped_span_covered`, which would re-lock and deadlock. The
        // predicate is the same one: a byte-mapped record covers
        // `sub_length` view bytes, a bit-mapped record covers
        // `bit_length` view bits, and the span must lie inside one record.
        let covered = store
            .mapped
            .get(&block_id)
            .map(|records| {
                records.iter().any(|record| {
                    let width = if record.kind == 0 {
                        crate::db::mem_mapped::mapped_record_width(record)
                    } else {
                        record.sub_length
                    };
                    span.block_offset >= record.sub_offset
                        && span
                            .block_offset
                            .checked_add(span.len)
                            .is_some_and(|end| end <= record.sub_offset + width)
                })
            })
            .unwrap_or(false);
        if !covered {
            return Err(not_in_block(&format!(
                "block {} offset {} is a {:?} sub-block with no mapped registration; \
                 its mapped bytes are not this block's bytes on this path",
                block_id, offset, span.kind
            )));
        }
    }
    if spans.iter().any(|span| span.kind == SubKind::Unrouted) {
        return Err(not_in_block(&format!(
            "block {} offset {} is an unrouted sub-block: the shell could name no \
             chain window for it, so this entry only tiles the image and the kernel \
             must never answer its bytes",
            block_id, offset
        )));
    }
    // T1 LS-1 C2d: a *written* FileBytes layer (kind 6) is only answerable
    // through the layered chain. Without a chain record the kernel must not
    // fall back to the original chain it names — that would resurrect the
    // pre-write bytes instead of reporting "not served" (DA187 D-5).
    if spans.iter().any(|span| {
        span.kind == SubKind::FileBytesLive
            && !store
                .file_bytes_chains
                .get(&block_id)
                .is_some_and(|records| {
                    records.iter().any(|record| {
                        record.original_chain_id == span.chain_id
                            && span
                                .chain_offset
                                .checked_add(span.len)
                                .is_some_and(|end| end <= record.layer_size)
                    })
                })
    }) {
        return Err(not_in_block(&format!(
            "block {} offset {} needs a layered chain record for its file-bytes layer; \
             the written layer has no record, so this kernel cannot serve its bytes",
            block_id, offset
        )));
    }
    if let Some(closed) = store.unavailable.get(&block_id).and_then(|ids| {
        spans.iter().find(|span| {
            matches!(
                span.kind,
                SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive
            ) && ids.contains(&span.chain_id)
        })
    }) {
        return Err(unavailable(&format!(
            "block {} offset {} needs chain {}, which could not be opened when the block \
             was attached",
            block_id, offset, closed.chain_id
        )));
    }
    // Mapped spans carry no chain offset of their own (the source block's
    // plan resolves it); C5c serves them through the registration, so the
    // 32-bit chain-offset gate below applies to chain spans only.
    for span in spans
        .iter()
        .filter(|span| !matches!(span.kind, SubKind::BitMapped | SubKind::ByteMapped))
    {
        if i32::try_from(span.chain_offset).is_err() {
            return Err(not_in_block(&format!(
                "block {} offset {} needs chain {} at offset {}, which does not fit the \
                 32-bit ChainedBuffer offsets",
                block_id, offset, span.chain_id, span.chain_offset
            )));
        }
    }
    Ok(spans)
}

/// Plan a read: the resolver's spans, with the mapped kinds and the chains
/// that could not be opened refused, and the file-bytes hit counter bumped.
pub(crate) fn plan_read(bm: u64, block_id: i32, offset: i64, len: i64) -> Result<Vec<Span>, i32> {
    plan_spans(bm, block_id, offset, len, true)
}

/// Plan a write: the reader's plan, without its read-only diagnostics, and
/// with the spans that store nothing refused here so the writer never has to
/// create the storage a block is missing.
///
/// `Uninitialized` bytes are one refusal that is a *policy* rather than a
/// limit: writing them would mean giving the block a chain, which is a
/// structural change the Java shell owns (`MemoryMapDB` allocates the buffer
/// and rewrites the sub-block table). Writing zero bytes into the hole is not
/// the same thing as the block becoming backed, so refusing is the honest
/// answer instead of a silent no-op.
///
/// `FileBytes` bytes are the second policy refusal — unless the shell has pushed
/// a chain record covering that layer (U5, [`gn_mem_set_file_bytes_chains`]).
/// Without a record the image names the segment's *original* chain, because that
/// is the chain the read path serves from, while Java writes every `FileBytes`
/// byte into the segment's *layered* chain and leaves the original untouched
/// (`FileBytes.putByte/putBytes`): a write that followed the image would
/// overwrite the original chain — silently diverging from what Java reads back
/// through the layered chain. Such a write is `-12`: corrupting the original is
/// not a service the kernel may perform, and refusing is a gap the caller falls
/// back across. With a record the span is redirected to the layered chain and
/// marked as shadowed ([`WriteTarget::shadow`]) so the writer prefills the layer
/// nodes it allocates from the original.
pub(crate) fn plan_write(
    bm: u64,
    block_id: i32,
    offset: i64,
    len: i64,
) -> Result<Vec<WriteTarget>, i32> {
    let spans = plan_spans(bm, block_id, offset, len, false)?;
    if let Some(span) = spans
        .iter()
        .find(|span| span.kind == SubKind::Uninitialized)
    {
        return Err(not_in_block(&format!(
            "block {} offset {} is uninitialized for {} byte(s); giving the block \
             storage a chain is a structural change the shell owns",
            block_id, offset, span.len
        )));
    }
    let records = block_file_bytes_chains(bm, block_id);
    let mut targets = Vec::with_capacity(spans.len());
    for span in spans {
        let shadow = if matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive) {
            // The record is keyed by the *original* chain the image names; a
            // layer with no record is the U4 refusal (kind 4) or was already
            // refused by `plan_spans` (kind 6).
            match records
                .iter()
                .find(|record| record.original_chain_id == span.chain_id)
            {
                Some(record) => Some(ShadowSource {
                    original_chain_id: record.original_chain_id,
                    layered_chain_id: record.layered_chain_id,
                    layer_size: record.layer_size,
                }),
                None => {
                    return Err(not_in_block(&format!(
                        "block {} offset {} is a file-bytes segment for {} byte(s); its image \
                         names the original chain, but the shell writes that segment to its \
                         layered chain, so writing through this image would corrupt the \
                         original bytes (no layered chain record for {})",
                        block_id,
                        offset,
                        span.len,
                        if span.kind == SubKind::FileBytesLive {
                            "a written layer"
                        } else {
                            "this layer"
                        }
                    )))
                }
            }
        } else {
            None
        };
        targets.push(WriteTarget { span, shadow });
    }
    Ok(targets)
}

/// Plan a write prefix: like [`plan_write`], except an `Uninitialized` span
/// truncates the plan instead of refusing the whole window.
///
/// `put_spans` stops at the first span it cannot write, so a window that
/// runs into an `Uninitialized` span has a writable prefix the oracle
/// (`MemoryBlockDB.putBytes` → `UninitializedSubMemoryBlock.putBytes`
/// throws at the span) writes before it throws. `plan_write` refuses that
/// whole window `-12` before writing anything, which is the right answer for
/// the single-block entrance (`gn_mem_put_into` never writes a partial
/// block). The cross-block write (T1 LS-1 C2e) stops *in* blocks, so it
/// needs the writable prefix and the stop reason separately: the returned
/// targets are exactly the spans before the first `Uninitialized` span (empty
/// when the window starts on one), and `Some(WriteStop::Uninitialized)`
/// marks the stop. A window with no `Uninitialized` span returns the same
/// targets [`plan_write`] would, with `None`.
///
/// Everything else refuses exactly as [`plan_write`] does — `Unrouted` spans (or
/// unregistered mapped spans, since C5c)
/// spans, a `FileBytes` span without a chain record, an unavailable chain
/// (`-13`), a chain offset past `i32` — including when the refusal sits
/// *after* the `Uninitialized` span: spans are resolved over the whole
/// window first ([`plan_spans`]), so a window the reader would refuse stays
/// refused here rather than silently stopping at the hole.
pub(crate) fn plan_write_prefix(
    bm: u64,
    block_id: i32,
    offset: i64,
    len: i64,
) -> Result<(Vec<WriteTarget>, Option<WriteStop>), i32> {
    let spans = plan_spans(bm, block_id, offset, len, false)?;
    let (kept, stop) = match spans
        .iter()
        .position(|span| span.kind == SubKind::Uninitialized)
    {
        Some(index) => (spans[..index].to_vec(), Some(WriteStop::Uninitialized)),
        None => (spans, None),
    };
    let records = block_file_bytes_chains(bm, block_id);
    let mut targets = Vec::with_capacity(kept.len());
    for span in kept {
        let shadow = if matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive) {
            // Same record rule as `plan_write`: the record is keyed by the
            // *original* chain the image names; a layer with no record is the
            // U4 refusal (kind 4) or was already refused by `plan_spans`
            // (kind 6).
            match records
                .iter()
                .find(|record| record.original_chain_id == span.chain_id)
            {
                Some(record) => Some(ShadowSource {
                    original_chain_id: record.original_chain_id,
                    layered_chain_id: record.layered_chain_id,
                    layer_size: record.layer_size,
                }),
                None => {
                    return Err(not_in_block(&format!(
                        "block {} offset {} is a file-bytes segment for {} byte(s); its image \
                         names the original chain, but the shell writes that segment to its \
                         layered chain, so writing through this image would corrupt the \
                         original bytes (no layered chain record for {})",
                        block_id,
                        offset,
                        span.len,
                        if span.kind == SubKind::FileBytesLive {
                            "a written layer"
                        } else {
                            "this layer"
                        }
                    )))
                }
            }
        } else {
            None
        };
        targets.push(WriteTarget { span, shadow });
    }
    Ok((targets, stop))
}

/// Write `src` into `targets`, in block order.
///
/// The mirror of [`write_spans`]: each span goes to its own chain at its own
/// chain offset, so a write that straddles a seam lands in two chains. A
/// `FileBytes` target whose layer has a chain record goes to the layer's
/// *layered* chain and prefills the nodes it allocates ([`put_layered`]); one
/// without a record never reaches here ([`plan_write`] refuses it, R2).
///
/// A chain that refuses is `-13`, the same story the reader tells: the bytes
/// are this block's, native just cannot reach them right now. Spans before the
/// failing one are already written, and the caller is told the count it stored
/// only on full success — a partial write returns the code, not a short count,
/// so the Java side can treat "some bytes changed" as a failed operation.
pub(crate) fn put_spans(
    bm: u64,
    block_id: i32,
    targets: &[WriteTarget],
    src: &[u8],
) -> Result<(), i32> {
    let mut stack: Vec<(i32, i64)> = Vec::new();
    put_spans_stack(bm, block_id, targets, src, &mut stack)
}

/// [`put_spans`] with the caller-held mapped cycle stack (T1 LS-1 C5c).
///
/// A mapped target copies through the registered record (`mem_mapped`); the
/// source write recurses into the source block's own write path with the same
/// stack, so a cycle through mapped blocks is detected at `(block_id,
/// sub_offset)` granularity and refused `-21`.
pub(crate) fn put_spans_stack(
    bm: u64,
    block_id: i32,
    targets: &[WriteTarget],
    src: &[u8],
    stack: &mut Vec<(i32, i64)>,
) -> Result<(), i32> {
    let mut position = 0usize;
    for target in targets {
        let span = &target.span;
        let end = position + span.len as usize;
        let piece = &src[position..end];
        if matches!(span.kind, SubKind::BitMapped | SubKind::ByteMapped) {
            let served = crate::db::mem_mapped::mapped_write_from(
                bm,
                block_id,
                span.block_offset,
                piece,
                stack,
            )?;
            if served != span.len {
                return Err(unavailable(&format!(
                    "block {} mapped span at offset {} stored {} of {} byte(s)",
                    block_id, span.block_offset, served, span.len
                )));
            }
            position = end;
            continue;
        }
        match target.shadow {
            Some(shadow) => put_layered(bm, span, shadow, piece)?,
            None => {
                let offset = span.chain_offset as i32;
                let mut reason = String::new();
                let outcome = with_bm(bm, |m| {
                    m.with_chained(span.chain_id, |m, chained| chained.put(m, offset, piece))
                        .map_err(|error| {
                            reason = error.message().to_string();
                            GN_MEM_UNAVAILABLE
                        })
                });
                if outcome.is_err() {
                    return Err(unavailable(&format!(
                        "chain {} could not take {} byte(s) at chain offset {}: this manager \
                         cannot write it right now ({})",
                        span.chain_id,
                        span.len,
                        span.chain_offset,
                        if reason.is_empty() {
                            "manager closed or unavailable"
                        } else {
                            reason.as_str()
                        }
                    )));
                }
            }
        }
        position = end;
    }
    Ok(())
}

/// Write a block-relative range from the caller's buffer, returning the number
/// of bytes stored (`>= 0`) or a negative code.
///
/// The write mirror of [`gn_mem_get_into`]: one call resolves the sub-block
/// spans and copies each one into its own chain. The clamp is the reader's, so
/// a write past the block end stores the tail that fits and returns that count;
/// a read of the same range returns what was stored.
///
/// Three spans are refused rather than written: `Uninitialized` bytes have no
/// chain to write (`-12`), `BitMapped`/`ByteMapped` bytes belong to another
/// block (`-12`), and `FileBytes` bytes are refused when the shell has not
/// pushed a chain record for their layer (`-12`, see [`plan_write`]). A
/// `FileBytes` layer that does carry a record is written into its *layered*
/// chain, with every node the write allocates prefilled from the original
/// (U5, [`gn_mem_set_file_bytes_chains`]) so a read through the layer still
/// sees the whole block. `-13` means the chain could not be opened or written
/// right now.
///
/// `src` must be either NULL with `len == 0`, or point at `len` readable bytes;
/// both are checked before any slice is formed. Unlike the read path there is
/// no alignment requirement, because a byte copy has none.
#[no_mangle]
pub extern "C" fn gn_mem_put_into(
    bm: u64,
    block_id: i32,
    offset: i64,
    src: *const u8,
    len: i64,
) -> i64 {
    // Same shape as `gn_mem_get_into`: the success type is the `i64` count, so
    // `ffi_body!` cannot wrap it and the internal code is widened by hand.
    match catch_unwind(AssertUnwindSafe(|| {
        put_into_checked(bm, block_id, offset, src, len)
    })) {
        Ok(count) => count,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            GN_E_INTERNAL as i64
        }
    }
}

/// Body of [`gn_mem_put_into`], inside the panic guard.
pub(crate) fn put_into_checked(bm: u64, block_id: i32, offset: i64, src: *const u8, len: i64) -> i64 {
    // The handle gate runs first, so a dead handle is `-1` even when the
    // arguments are illegal too — the reader's rule, kept here on purpose.
    if let Err(code) = check_handle(bm) {
        return code as i64;
    }
    if offset < 0 {
        return illegal_arg(&format!("negative write offset {}", offset)) as i64;
    }
    if len < 0 {
        return illegal_arg(&format!("negative write length {}", len)) as i64;
    }
    if len > 0 && src.is_null() {
        return illegal_arg("null source buffer") as i64;
    }
    let targets = match plan_write(bm, block_id, offset, len) {
        Ok(targets) => targets,
        Err(code) => return code as i64,
    };
    let total: i64 = targets.iter().map(|target| target.span.len).sum();
    if total == 0 {
        // `len == 0`, or `offset` at/past the block end: nothing to store, and
        // `src` is not even dereferenced (it may be NULL here).
        return 0;
    }
    debug_assert!(
        total <= len,
        "resolved {} byte(s) for a {}-byte write",
        total,
        len
    );
    // Safety: `total > 0` means `len > 0` (the spans clamp to it), so `src` was
    // checked non-NULL above and the caller promised `len >= total` readable
    // bytes; the span offsets cannot run past the slice's end.
    let source = unsafe { slice::from_raw_parts(src, total as usize) };
    match put_spans(bm, block_id, &targets, source) {
        Ok(()) => {
            // U7 (A14/A15) design §4.4: `fireBytesChanged` after the bytes are
            // actually stored and before the count is returned; the addresses
            // are the block's pushed facts, never the Java offset guessed.
            emit_bytes_changed(bm, block_id, offset, total);
            total
        }
        Err(code) => code as i64,
    }
}

/// U7: publish `GN_EV_MEM_BYTES_CHANGED` for the write [`put_into_checked`]
/// just completed — `n = total` is the number of bytes actually stored, so a
/// clamped write (past the block end) reports the clamp, not the request
/// (design §4.1/§4.4, R7).
///
/// `key`/`addr1` are the encoded start address, `addr2` the encoded last byte
/// (`start + n - 1`); `table_num` is `0` because no block id is part of the
/// Java event. Without address facts the three addresses are
/// `GN_EVENT_NO_KEY` — never an unencoded offset. The event is queued through
/// the manager's own `EventQueue`, so it takes the same `seq`/txn/visibility
/// mechanism as every G6 event and does not disturb the returned count.
pub(crate) fn emit_bytes_changed(bm: u64, block_id: i32, offset: i64, n: i64) {
    let start = mem_event_address(bm, block_id, offset);
    let end = n
        .checked_sub(1)
        .and_then(|last| offset.checked_add(last))
        .and_then(|last| mem_event_address(bm, block_id, last));
    let (key, addr1, addr2) = match (start, end) {
        (Some(first), Some(last)) => (first, first, last),
        _ => (GN_EVENT_NO_KEY, GN_EVENT_NO_KEY, GN_EVENT_NO_KEY),
    };
    let len = i32::try_from(n).unwrap_or(i32::MAX);
    let detail = GnMemEventDetail {
        addr1,
        addr2,
        ..GnMemEventDetail::default()
    };
    // A closed manager mid-call simply records nothing: the events live in the
    // manager, and by the time it is gone no shell can poll them anyway.
    let _ = with_bm(bm, |m| {
        m.record_event_detailed(GN_EV_MEM_BYTES_CHANGED, 0, key, len, detail);
        Ok(())
    });
}

/// Copy `spans` into `dst`, in block order.
///
/// `dst` is exactly the resolved length, so `position` always lands on a span
/// boundary. A `Buffer` span is read through its own chain handle —
/// `Bm::with_chained` takes the handle out of the registry and puts it back on
/// every path, so a failed read cannot leave a chain open or a page locked, and
/// this function never owns a handle it has to remember to release. A
/// `FileBytes` span is the same read: its `chain_offset` already includes the
/// segment's `chain_base`, so the only difference between the two kinds is which
/// chain they name and where inside it the window starts. When the shell pushed
/// a chain record for that layer (U5, [`gn_mem_set_file_bytes_chains`]) the
/// span is read node by node instead: an allocated data node from the layer's
/// *layered* chain, an unallocated one from the *original*, which is how Java's
/// `ChainedBuffer` shadow reads back ([`read_file_bytes_layer`]).
/// `Uninitialized` is filled with zeros, which is its actual content rather than
/// a placeholder for something missing — at the kernel storage layer. The Java
/// shell never routes such a span here (`canRouteToNative`) and throws
/// `MemoryAccessException` instead; that policy stays in the shell (DA74).
/// The mapped kinds are served through their registration since C5c
/// ([`write_spans_stack`]); `Unrouted` never reaches here because
/// [`plan_read`] refuses it.
///
/// A chain that cannot be read — gone, expired, or the manager itself refused the
/// call — is `-13`, never `-12`: the bytes belong to this block, native just
/// cannot reach them at the moment (R13). It is also the one refusal that can
/// arrive after earlier spans were copied, which is why the Java side must treat
/// `dst` as undefined for `-13`. No crate error code may leak out here either:
/// the mem namespace is closed over `{0, -1, -2, -12, -13}` (R8, R13) and a Java
/// caller that got `-5` would read it as `GN_E_ILLEGAL_STATE` from another table.
pub(crate) fn write_spans(
    bm: u64,
    block_id: i32,
    spans: &[Span],
    dst: &mut [u8],
) -> Result<(), i32> {
    let mut stack: Vec<(i32, i64)> = Vec::new();
    write_spans_stack(bm, block_id, spans, dst, &mut stack)
}

/// [`write_spans`] with the caller-held mapped cycle stack (T1 LS-1 C5c).
///
/// A mapped span is produced through the registered record
/// (`mem_mapped::mapped_read_into`); the source read recurses into the source
/// block's own `plan_read`/`write_spans_stack` with the same stack, so a cycle
/// through mapped blocks is refused `-21` and the destination keeps whatever
/// the earlier spans already produced.
pub(crate) fn write_spans_stack(
    bm: u64,
    block_id: i32,
    spans: &[Span],
    dst: &mut [u8],
    stack: &mut Vec<(i32, i64)>,
) -> Result<(), i32> {
    let mut position = 0usize;
    for span in spans {
        let end = position + span.len as usize;
        match span.kind {
            SubKind::BitMapped | SubKind::ByteMapped => {
                let piece = &mut dst[position..end];
                let served = crate::db::mem_mapped::mapped_read_into(
                    bm,
                    block_id,
                    span.block_offset,
                    piece,
                    stack,
                )?;
                if served != span.len {
                    return Err(unavailable(&format!(
                        "block {} mapped span at offset {} served {} of {} byte(s)",
                        block_id, span.block_offset, served, span.len
                    )));
                }
            }
            SubKind::Buffer | SubKind::FileBytes | SubKind::FileBytesLive => {
                let offset = span.chain_offset as i32;
                let piece = &mut dst[position..end];
                let shadow = if matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive) {
                    shadow_source(bm, block_id, span.chain_id)
                } else {
                    None
                };
                // T1 LS-1 C2d: a written layer must be answered through its
                // layered chain; `plan_spans` already refused it when the
                // record is absent, so None here is impossible for kind 6.
                let written_layer = span.kind == SubKind::FileBytesLive;
                if let Some(shadow) = shadow {
                    // A FileBytes span whose layer carries a chain record reads
                    // through the layered chain node by node: an allocated node
                    // from the layered chain, an unallocated one from the
                    // original (U5, R3/R4). Java's layered read is exactly
                    // this: `ChainedBuffer.getBuffer` answers a missing node
                    // from the shadow without allocating it.
                    read_file_bytes_layer(bm, span, shadow, piece)?;
                    position = end;
                    continue;
                }
                if written_layer {
                    return Err(not_in_block(&format!(
                        "block {} offset {} has no layered chain record for its written file-bytes layer",
                        block_id, offset
                    )));
                }
                let mut reason = String::new();
                let outcome = with_bm(bm, |m| {
                    m.with_chained(span.chain_id, |m, chained| {
                        chained.get_into(m, offset, piece)
                    })
                    .map_err(|error| {
                        reason = error.message().to_string();
                        GN_MEM_UNAVAILABLE
                    })
                });
                if outcome.is_err() {
                    // The chain was openable when the image arrived and is not
                    // any more, or the manager went away between the handle
                    // check and this span: the bytes are this block's, but
                    // native cannot produce them right now. `-13`, and the
                    // prefix of the earlier spans may already be in `dst`.
                    return Err(unavailable(&format!(
                        "chain {} could not serve {} byte(s) at chain offset {}: this manager \
                         cannot read it right now ({})",
                        span.chain_id,
                        span.len,
                        span.chain_offset,
                        if reason.is_empty() {
                            "manager closed or unavailable"
                        } else {
                            &reason
                        }
                    )));
                }
            }
            SubKind::Uninitialized => dst[position..end].fill(0),
            // OQ-6: only Unrouted keeps the unreachable arm — `plan_read`
            // refuses it, so the kernel must never answer its bytes. (The
            // mapped kinds are served by the arm above since C5c.)
            SubKind::Unrouted => {
                unreachable!("plan_read produces no Unrouted spans")
            }
        }
        position = end;
    }
    Ok(())
}

/// Read a block-relative range straight into the caller's buffer, returning the
/// number of bytes written (`>= 0`) or a negative code.
///
/// This is the batch primitive the slice exists for (design D6): one call
/// resolves the sub-block spans and copies each one from its own chain into
/// `out`. The clamp is Java's silent `Math.min` (see the module docs), a read
/// past the block end returns `0`, and the codes `-1`, `-2` and `-12` are all
/// decided before the destination is touched. `-13` is the exception the module
/// docs describe: the bytes are this block's but cannot be reached right now, so
/// `out` is undefined and Java re-reads the range.
///
/// # Safety
///
/// `out` must be either NULL with `len == 0`, or point at `len` writable bytes
/// that are 8-byte aligned. Both are checked here before any slice is formed,
/// and no more than `len` bytes are ever written (the resolved length is clamped
/// to it).
#[no_mangle]
pub extern "C" fn gn_mem_get_into(
    bm: u64,
    block_id: i32,
    offset: i64,
    out: *mut u8,
    len: i64,
) -> i64 {
    // `ffi_body!` cannot wrap this one: its panic arm returns the `i32`
    // `GN_E_INTERNAL` while the success type here is the `i64` byte count, so the
    // guard is spelled out and the internal code is widened. The value stays the
    // crate-wide -101, which the Java side treats as "native call failed, fall
    // back" exactly like an unexpected negative.
    match catch_unwind(AssertUnwindSafe(|| {
        get_into_checked(bm, block_id, offset, out, len)
    })) {
        Ok(count) => count,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            GN_E_INTERNAL as i64
        }
    }
}

/// Body of [`gn_mem_get_into`], inside the panic guard.
pub(crate) fn get_into_checked(bm: u64, block_id: i32, offset: i64, out: *mut u8, len: i64) -> i64 {
    // The handle gate runs first, so a dead handle is `-1` even when the
    // arguments are illegal too.
    if let Err(code) = check_handle(bm) {
        return code as i64;
    }
    if offset < 0 {
        return illegal_arg(&format!("negative read offset {}", offset)) as i64;
    }
    if len < 0 {
        return illegal_arg(&format!("negative read length {}", len)) as i64;
    }
    if len > 0 && out.is_null() {
        return illegal_arg("null destination buffer") as i64;
    }
    if len > 0 && out as usize % OUT_ALIGN != 0 {
        return illegal_arg(&format!(
            "destination buffer {:#x} is not {}-byte aligned",
            out as usize, OUT_ALIGN
        )) as i64;
    }
    let spans = match plan_read(bm, block_id, offset, len) {
        Ok(spans) => spans,
        Err(code) => return code as i64,
    };
    let total: i64 = spans.iter().map(|span| span.len).sum();
    if total == 0 {
        // `len == 0`, or `offset` at/past the block end: nothing to serve, and
        // `out` is not even dereferenced (it may be NULL here).
        return 0;
    }
    // The clamp is `BlockImage::resolve`'s, i.e. `total <= len`; asserted here so
    // a future resolver change cannot hand this function a slice longer than the
    // caller's buffer.
    debug_assert!(
        total <= len,
        "resolved {} byte(s) for a {}-byte read",
        total,
        len
    );
    // Safety: `total > 0` means `len > 0` (the spans clamp to it), so `out` was
    // checked non-NULL and aligned above, and the caller promised `len >= total`
    // writable bytes. The slice is exactly the resolved length, so the span
    // offsets cannot run past its end.
    let dst = unsafe { slice::from_raw_parts_mut(out, total as usize) };
    match write_spans(bm, block_id, &spans, dst) {
        Ok(()) => total,
        Err(code) => code as i64,
    }
}

/// Bytes that reads of this handle took from `FileBytes` sub-blocks (Java
/// `memFileBytesHits`, design D4).
///
/// Cumulative for the life of the store, and per manager handle because the Java
/// counter is per program database. Since ABI v1.1 the kernel serves `FileBytes`
/// bytes, so this counts the bytes a read actually produced from them: the number
/// the Java side compares with its own path to prove the kernel is not silently
/// returning something else, not a count of a hole.
///
/// An unknown handle reads as `0` rather than an error: this is a query, not an
/// operation, and one counter is not worth a second return type that the Java
/// side would have to check on every call.
#[no_mangle]
pub extern "C" fn gn_mem_file_bytes_hits(bm: u64) -> u64 {
    match catch_unwind(AssertUnwindSafe(|| {
        if with_bm(bm, |_| Ok(())).is_err() {
            return 0;
        }
        stores().get(&bm).map_or(0, |store| store.file_bytes_hits)
    })) {
        Ok(hits) => hits,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            0
        }
    }
}
