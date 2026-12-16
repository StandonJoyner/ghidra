use super::*;

/// Open a read-only ascending iterator over a raw-key table.
///
/// This is the only entry point that accepts a non-long key type: it validates
/// the key against `fieldkey`, resolves the leaf layout once, and then streams
/// `[key][body]` rows. Writes and the record APIs stay rejected on the same
/// handle, so the two interpretations can never be mixed.
pub(crate) fn raw_iter_open(table: u64) -> Result<u64, i32> {
    open_raw_iter(table, None, None, false)
}

/// Open a read-only descending iterator over a raw-key table.
///
/// Mirrors [`raw_iter_open`] with the scan starting at the last leaf and running
/// backwards along the leaf chain, which is what a descending index stream needs;
/// the row bytes are the same either way.
pub(crate) fn raw_iter_open_reverse(table: u64) -> Result<u64, i32> {
    open_raw_iter(table, None, None, true)
}

/// Open a read-only iterator over a raw-key range.
///
/// `lower`/`upper` are byte-key bounds (`None` = unbounded), `reverse` scans down the
/// leaf chain. The bounds seek straight to the leaf that holds the edge of the range, so
/// a caller that wants a slice of a large index never walks the part it does not need.
pub(crate) fn raw_iter_open_range(
    table: u64,
    lower: Option<KeyBound>,
    upper: Option<KeyBound>,
    reverse: bool,
) -> Result<u64, i32> {
    open_raw_iter(table, lower, upper, reverse)
}

pub(crate) fn open_raw_iter(
    table: u64,
    lower: Option<KeyBound>,
    upper: Option<KeyBound>,
    reverse: bool,
) -> Result<u64, i32> {
    let cell = table_cell(table)?;
    let (bm, root, shape, record_length, order, epoch) = {
        let engine = lock(&cell);
        validate_bm(&engine)?;
        ensure_usable(&engine)?;
        let shape = key_shape(engine.key_type)?;
        let record_length = engine
            .fixed_length
            .and_then(|length| usize::try_from(length).ok())
            .unwrap_or(0);
        (
            Arc::clone(&engine.bm),
            engine.root,
            shape,
            record_length,
            crate::db::table::KeyOrder::for_key_type(engine.key_type),
            engine.view_epoch,
        )
    };
    if (lower.is_some() || upper.is_some())
        && !matches!(&shape, super::super::fieldkey::KeyShape::Fixed(_))
        && !order.is_var_string()
    {
        // The kernel orders key bytes; Java orders StringField code units and
        // truncates index values at 64 bytes, so a byte range on a variable-width
        // key would silently disagree with the caller's own comparison. The
        // variable-string family (DA130) is admitted only under its dedicated
        // order, which compares decoded values the Java way.
        set_err(
            "raw-key bounds need a fixed-width key",
            crate::GN_E_ILLEGAL_ARG,
        );
        return Err(crate::GN_E_ILLEGAL_ARG);
    }
    let iter =
        FieldIter::open_bounded(bm, root, shape, record_length, order, lower, upper, reverse)?;
    let mut handles = lock(&HANDLES);
    let handle = new_handle(&mut handles);
    handles.raw_iters.insert(
        handle,
        RawIterSlot {
            table,
            generation: generation(handle),
            epoch,
            state: Arc::new(Mutex::new(RawIterState {
                iter,
                pending: None,
                exhausted: false,
                reverse,
            })),
        },
    );
    Ok(handle)
}

fn raw_iter_cell(cursor: u64) -> Result<Arc<Mutex<RawIterState>>, i32> {
    let handles = lock(&HANDLES);
    match handles.raw_iters.get(&cursor) {
        Some(slot) if slot.generation == generation(cursor) => {
            match handles.tables.get(&slot.table) {
                Some(table) if !table.closed => Ok(Arc::clone(&slot.state)),
                _ => Err(closed()),
            }
        }
        _ => Err(bad_handle()),
    }
}

/// Direction of an open raw-key cursor: `true` when the scan runs descending.
pub(crate) fn raw_iter_direction(cursor: u64) -> Result<bool, i32> {
    let cell = raw_iter_cell(cursor)?;
    let state = lock(&cell);
    Ok(state.reverse)
}

/// Next page of rows in ascending key order.
///
/// `cap` is a byte budget and a row is never split: a page that cannot hold even
/// one row reports its size with `Some(required)` and keeps the row pending for
/// the retry; the scan ends when a page comes back empty. Rows are `(raw key
/// bytes, body bytes)`, exactly as the nodes hold them, no long-key reading.
pub(crate) fn raw_iter_next_page(
    cursor: u64,
    cap: usize,
) -> Result<(Vec<(Vec<u8>, Vec<u8>)>, Option<i32>), i32> {
    let cell = raw_iter_cell(cursor)?;
    let mut state = lock(&cell);
    let mut rows = Vec::new();
    let mut bytes = 0usize;
    loop {
        let row = match state.pending.take() {
            Some(row) => row,
            None => {
                if state.exhausted {
                    break;
                }
                let next = if state.reverse {
                    state.iter.previous()?
                } else {
                    state.iter.next()?
                };
                match next {
                    Some(row) => row,
                    None => {
                        state.exhausted = true;
                        break;
                    }
                }
            }
        };
        let entry = 8 + row.0.len() + row.1.len();
        if bytes + entry > cap {
            state.pending = Some(row);
            if rows.is_empty() {
                let required = i32::try_from(entry).unwrap_or(i32::MAX);
                return Ok((rows, Some(required)));
            }
            break;
        }
        bytes += entry;
        rows.push(row);
    }
    Ok((rows, None))
}
