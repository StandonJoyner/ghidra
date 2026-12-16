use super::*;

pub(crate) fn resolve_key(key: KeyRef, pool: &[i64]) -> Option<i64> {
    match key {
        KeyRef::Existing(value) => Some(value),
        KeyRef::Fresh(index) => pool.get(index as usize).copied(),
    }
}

/// The committed id of an event column: `0` for "not applicable", the fresh
/// block's committed key when the plan created it.
pub(crate) fn event_id(block: EventBlock, fresh: Option<i32>) -> i64 {
    match block {
        EventBlock::None => 0,
        EventBlock::Block(id) => i64::from(id),
        EventBlock::Fresh => fresh.map(i64::from).unwrap_or(0),
    }
}

/// The encoded address of an event column (design §4.3). The caller's block
/// must carry the address facts Java pushed with `gn_mem_set_block_addr`;
/// without them the kernel knows no address and reports `GN_EVENT_NO_KEY`
/// rather than guessing one. `EventBlock::Fresh` never resolves here: a fresh
/// block's start is expressed as the original block plus an offset instead.
pub(crate) fn event_addr(bm: u64, block: EventBlock, offset: i64, fresh: Option<i32>) -> i64 {
    let block_id = match block {
        EventBlock::None => return GN_EVENT_NO_KEY,
        EventBlock::Block(id) => id,
        EventBlock::Fresh => match fresh {
            Some(id) => id,
            None => return GN_EVENT_NO_KEY,
        },
    };
    ffi_mem::mem_event_address(bm, block_id, offset).unwrap_or(GN_EVENT_NO_KEY)
}

/// U7 (A14/A15) design §4.4: publish the plan's memory-domain events once the
/// commit has written every row, swapped/reloaded the images and freed the
/// dropped chains — so the ids and addresses are the committed ones and an
/// event never describes a structure that then fails to land.
///
/// Emission is infallible: the event queue is `push`-only (no cap, no drop),
/// so a full or disabled queue records the event as invisible instead of
/// failing the commit, exactly like the G6 events. Nothing here can change the
/// returned code.
pub(crate) fn publish_mem_events(bm: u64, resolved: &[(i32, i64, i64, i32, GnMemEventDetail)]) {
    if resolved.is_empty() {
        return;
    }
    let _ = with_bm(bm, |m| {
        for (kind, table_num, key, len, detail) in resolved {
            m.record_event_detailed(*kind, *table_num, *key, *len, *detail);
        }
        Ok(())
    });
}

/// Resolve the plan's memory events against the address facts as they stand
/// *before* the commit's image swap: `gn_mem_reload`/`gn_mem_detach` drop the
/// block's pushed address facts (the replacement image invalidates them), so a
/// resolution after the mirror step would lose the addresses the Java listener
/// needs. The facts are the ones the caller pushed for the operation's blocks;
/// the actual id/address assignment of a SPLIT fresh half is the committed
/// row's key and the original address plus the split offset.
pub(crate) fn resolve_mem_events(
    bm: u64,
    plan: &Plan,
    block_keys: &[i64],
) -> Vec<(i32, i64, i64, i32, GnMemEventDetail)> {
    if plan.mem_events.is_empty() {
        return Vec::new();
    }
    let fresh = plan
        .new_block_fresh
        .and_then(|index| block_keys.get(index as usize))
        .and_then(|key| i32::try_from(*key).ok());
    plan.mem_events
        .iter()
        .map(|event| {
            (
                event.kind,
                event_id(event.table, fresh),
                event_addr(bm, event.key, event.key_off, fresh),
                event.len,
                GnMemEventDetail {
                    addr1: event_addr(bm, event.addr1, event.addr1_off, fresh),
                    addr2: event_addr(bm, event.addr2, event.addr2_off, fresh),
                    block_id_old: event_id(event.block_id_old, fresh),
                    block_id_new: event_id(event.block_id_new, fresh),
                    ..GnMemEventDetail::default()
                },
            )
        })
        .collect()
}

pub(crate) fn block_id_of(parent: ParentRef, pool: &[i64]) -> Option<i64> {
    match parent {
        ParentRef::Existing(id) => Some(id),
        ParentRef::Fresh(index) => pool.get(index as usize).copied(),
    }
}

pub(crate) fn image_subs(plan: &Plan, parent: ParentRef) -> Vec<GnMemSub> {
    let mut rows: Vec<&PlannedSub> = plan
        .subs
        .iter()
        .filter(|sub| sub.parent == parent)
        .collect();
    rows.sort_by_key(|sub| sub.row.start_offset);
    rows.into_iter()
        .map(|sub| {
            let row = sub.row;
            let (chain_id, chain_base) = match row.kind {
                KIND_BUFFER => (row.data1, 0u64),
                KIND_FILE_BYTES => (sub.fb_chain.unwrap_or(-1), row.data2.max(0) as u64),
                _ => (-1, 0u64),
            };
            GnMemSub {
                kind: row.kind as u32,
                chain_id,
                byte_len: row.length,
                block_offset: row.start_offset.max(0) as u64,
                chain_base,
            }
        })
        .collect()
}
