use super::*;

/// Last key in the inclusive `[min_key, max_key]` range, mirroring
/// [`first_key_in_range`]. No cursor and no body decode.
pub(crate) fn last_key_in_range(
    engine: &mut Engine,
    min_key: i64,
    max_key: i64,
) -> Result<Option<i64>, i32> {
    if min_key > max_key || engine.root < 0 {
        return Ok(None);
    }
    let root = engine.root;
    let record_length = anchored_record_length(engine)?;
    with_node_cache(engine, true, |cache| {
        let mut id = find_leaf(cache, root, max_key)?.buffer_id();
        let mut visited = HashSet::from([id]);
        loop {
            let previous = {
                let node = cache.get(id)?;
                let leaf = Leaf::new(&node, cache, record_length)?;
                if let Some(at) = first_index(&leaf, max_key, Direction::Reverse) {
                    let key = leaf.key(at);
                    if key < min_key {
                        return Ok(None);
                    }
                    return Ok(Some(key));
                }
                leaf.outgoing_link(Direction::Reverse)?
            };
            match previous {
                Some(prev_id) if visited.insert(prev_id) => id = prev_id,
                _ => return Ok(None),
            }
        }
    })
}

/// Direction-agnostic open: return the leaf holding `anchor` in ascending order
/// and report where the anchor predicate lands. The window starts at the leaf's
/// first in-range entry, so a reverse step always has its predecessor in reach.
pub(crate) fn open_anchored(
    engine: &mut Engine,
    bounds: Bounds,
    anchor: i64,
    anchor_inclusive: bool,
    cap: usize,
) -> Result<AnchoredPage, i32> {
    if bounds.min_key > bounds.max_key || engine.root < 0 {
        return Ok(empty_anchored());
    }
    let root = engine.root;
    let record_length = anchored_record_length(engine)?;
    with_node_cache(engine, true, |cache| {
        read_anchored(
            cache,
            root,
            record_length,
            bounds,
            anchor,
            anchor_inclusive,
            cap,
        )
    })
}

pub(crate) fn read_anchored(
    cache: &mut OpJournal,
    root: i32,
    record_length: Option<usize>,
    bounds: Bounds,
    anchor: i64,
    anchor_inclusive: bool,
    cap: usize,
) -> Result<AnchoredPage, i32> {
    // The descent key is the anchor clamped into the range: an anchor outside
    // the range must still return the nearest in-range window, not an empty one.
    let locate = anchor.clamp(bounds.min_key, bounds.max_key);
    let mut id = find_leaf(cache, root, locate)?.buffer_id();
    let mut visited = HashSet::from([id]);

    // Move across sibling leaves until one overlaps the asked range.
    loop {
        let (count, first_key, last_key, previous, next) = {
            let node = cache.get(id)?;
            let leaf = Leaf::new(&node, cache, record_length)?;
            let count = leaf.key_count();
            (
                count,
                (count > 0).then(|| leaf.key(0)),
                (count > 0).then(|| leaf.key(count - 1)),
                leaf.outgoing_link(Direction::Reverse)?,
                leaf.outgoing_link(Direction::Forward)?,
            )
        };
        let move_to = if count == 0 || last_key.unwrap_or(i64::MIN) < bounds.min_key {
            next
        } else if first_key.unwrap_or(i64::MAX) > bounds.max_key {
            previous
        } else {
            break;
        };
        match move_to {
            Some(next_id) if visited.insert(next_id) => id = next_id,
            _ => return Ok(empty_anchored()),
        }
    }

    // One node load and one `Leaf` for the whole window: the anchored open runs
    // per iterator, so re-decoding the leaf for start, anchor and bytes would
    // dominate the cost (measured 30 µs/open before this single pass).
    let mut bytes = Vec::new();
    let mut last_key = None;
    let mut overflow_total: Option<usize> = None;
    let (start, end, anchor_index, has_prev, has_more) = {
        let node = cache.get(id)?;
        let leaf = Leaf::new(&node, cache, record_length)?;
        let count = leaf.key_count();
        let start = first_index(&leaf, bounds.min_key, Direction::Forward).unwrap_or(count);
        let mut end = start;
        while end < count && leaf.key(end) <= bounds.max_key {
            end += 1;
        }
        if start >= end {
            return Ok(empty_anchored());
        }
        let mut anchor_at = end;
        for index in start..end {
            let key = leaf.key(index);
            let matches = if anchor_inclusive {
                key >= anchor
            } else {
                key > anchor
            };
            if matches {
                anchor_at = index;
                break;
            }
        }
        let anchor_index =
            i32::try_from(anchor_at - start).map_err(|_| internal("anchor index overflow"))?;
        // Conservative boundary flags: a `true` may cost one more call, a `false`
        // must never hide an entry. `start == 0` means nothing was clipped below.
        let has_prev = start == 0 && leaf.outgoing_link(Direction::Reverse)?.is_some();
        let has_more = end == count && leaf.outgoing_link(Direction::Forward)?.is_some();

        for index in start..end {
            let key = leaf.key(index);
            let body = leaf.body(index)?;
            let body = body.as_ref();
            let body_length =
                i32::try_from(body.len()).map_err(|_| internal("record body is too large"))?;
            let entry_length = PAGE_ENTRY_HEADER
                .checked_add(body.len())
                .ok_or_else(|| internal("page entry length overflow"))?;
            match overflow_total.as_mut() {
                Some(total) => {
                    *total = total
                        .checked_add(entry_length)
                        .ok_or_else(|| internal("page length overflow"))?;
                }
                None if bytes.len().saturating_add(entry_length) > cap => {
                    overflow_total = Some(
                        bytes
                            .len()
                            .checked_add(entry_length)
                            .ok_or_else(|| internal("page length overflow"))?,
                    );
                }
                None => {
                    bytes.extend_from_slice(&key.to_be_bytes());
                    bytes.extend_from_slice(&body_length.to_be_bytes());
                    bytes.extend_from_slice(body);
                    last_key = Some(key);
                }
            }
        }
        (start, end, anchor_index, has_prev, has_more)
    };
    if let Some(total) = overflow_total {
        // Report the whole window as required so the caller grows once and
        // retries the open; the cursor carries no position to preserve.
        let required = total.min(i32::MAX as usize) as i32;
        return Ok(AnchoredPage {
            page: Page {
                bytes: Vec::new(),
                count: 0,
                has_more: false,
                required: Some(required),
            },
            anchor_index: 0,
            has_prev: false,
            last_key: None,
        });
    }
    let count = i32::try_from(end - start).map_err(|_| internal("page entry count overflow"))?;
    Ok(AnchoredPage {
        page: Page {
            bytes,
            count,
            has_more,
            required: None,
        },
        anchor_index,
        has_prev,
        last_key,
    })
}

/// Continue a cursor with an optional per-page record limit. The limit is a
/// presentation bound only: the resumable position is still the last returned
/// key, so the next call continues exactly where this one stopped.
pub(crate) fn next_page_limited(
    engine: &mut Engine,
    bounds: Bounds,
    last_key: Option<i64>,
    direction: Direction,
    cap: usize,
    hint: Option<LeafHint>,
    max_records: usize,
) -> Result<CursorPage, i32> {
    if bounds.min_key > bounds.max_key || engine.root < 0 {
        return Ok(empty_page());
    }
    let Some(start) = resume_key(bounds, last_key, direction) else {
        return Ok(empty_page());
    };
    let record_length = match engine.fixed_length {
        Some(length) => {
            Some(usize::try_from(length).map_err(|_| internal("invalid fixed record length"))?)
        }
        None => None,
    };
    let root = engine.root;
    with_node_cache(engine, true, |cache| {
        read_page(
            cache,
            root,
            record_length,
            bounds,
            start,
            direction,
            cap,
            hint,
            max_records,
        )
    })
}

/// Positioned read without a cursor slot. One descent (plus sibling walks at
/// leaf boundaries) builds up to `max_records` records inside a single
/// operation, so no page is fetched or released per record.
pub(crate) fn read_at(
    engine: &mut Engine,
    bounds: Bounds,
    direction: Direction,
    cap: usize,
    max_records: usize,
) -> Result<CursorPage, i32> {
    if bounds.min_key > bounds.max_key || engine.root < 0 {
        return Ok(empty_page());
    }
    let Some(start) = resume_key(bounds, None, direction) else {
        return Ok(empty_page());
    };
    let record_length = match engine.fixed_length {
        Some(length) => {
            Some(usize::try_from(length).map_err(|_| internal("invalid fixed record length"))?)
        }
        None => None,
    };
    // A one-record window is a point read: serve it from page images without a
    // Node, a journal or a cursor. A wider window keeps the page builder.
    if max_records == 1 {
        match lookup_record(engine, start, true, direction, true)? {
            FastLookup::Unavailable => {}
            FastLookup::Missing => return Ok(empty_page()),
            FastLookup::Found(record) => {
                if match direction {
                    Direction::Forward => record.key > bounds.max_key,
                    Direction::Reverse => record.key < bounds.min_key,
                } {
                    return Ok(empty_page());
                }
                let body = read_record_body(&engine.bm, &record)?;
                return one_record_page(record.key, &body, cap);
            }
        }
    }
    let root = engine.root;
    with_node_cache(engine, true, |cache| {
        read_page(
            cache,
            root,
            record_length,
            bounds,
            start,
            direction,
            cap,
            None,
            max_records,
        )
    })
}

/// A one-record page, byte-identical to what [`PageBuilder`] emits for a single
/// record: `key | length | body`, `has_more` set by the record limit, and
/// `required` when the first entry alone exceeds the capacity.
pub(crate) fn one_record_page(key: i64, body: &[u8], cap: usize) -> Result<CursorPage, i32> {
    let body_length =
        i32::try_from(body.len()).map_err(|_| internal("record body is too large"))?;
    let entry_length = PAGE_ENTRY_HEADER
        .checked_add(body.len())
        .ok_or_else(|| internal("page entry length overflow"))?;
    if entry_length > cap {
        return Ok(CursorPage {
            page: Page {
                bytes: Vec::new(),
                count: 0,
                has_more: true,
                required: Some(entry_length.min(i32::MAX as usize) as i32),
            },
            last_key: None,
            hint: None,
            #[cfg(test)]
            used_hint: false,
        });
    }
    let mut bytes = Vec::with_capacity(entry_length);
    bytes.extend_from_slice(&key.to_be_bytes());
    bytes.extend_from_slice(&body_length.to_be_bytes());
    bytes.extend_from_slice(body);
    Ok(CursorPage {
        page: Page {
            bytes,
            count: 1,
            has_more: true,
            required: None,
        },
        last_key: Some(key),
        hint: None,
        #[cfg(test)]
        used_hint: false,
    })
}
