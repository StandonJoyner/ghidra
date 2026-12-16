use super::*;

/// Descend from the root with an allocation-free visited stack. Duplicate
/// detection stays linear over the current path; a path longer than the fixed
/// capacity is a corrupt tree rather than a legitimate one.
pub(crate) fn find_leaf(cache: &mut OpJournal, root: i32, key: i64) -> Result<Node, i32> {
    let mut id = root;
    let mut visited = [0i32; MAX_DESCENT];
    let mut depth = 0usize;
    loop {
        if visited[..depth].contains(&id) {
            return Err(internal("cycle in node tree"));
        }
        if depth == MAX_DESCENT {
            return Err(internal("node tree depth exceeds limit"));
        }
        visited[depth] = id;
        depth += 1;
        let node = cache.get(id)?;
        if let Some(interior) = node.as_interior() {
            if interior.key_count() < 2 {
                return Err(internal("interior node has fewer than two children"));
            }
            id = interior.child(interior.find_child(key));
            continue;
        }
        return Ok(node);
    }
}

/// Accept the advisory hint only when it still describes a leaf that can hold
/// the resumed position: expected type and record length, at least one key, the
/// resume key inside its range, and the expected incoming sibling link. Any
/// mismatch falls back to the root, which remains the correctness authority.
pub(crate) fn usable_hint(
    cache: &mut OpJournal,
    hint: LeafHint,
    record_length: Option<usize>,
    start: i64,
    direction: Direction,
) -> bool {
    if hint.direction != direction {
        return false;
    }
    let Ok(node) = cache.get(hint.leaf_id) else {
        return false;
    };
    let Ok(leaf) = Leaf::new(&node, cache, record_length) else {
        return false;
    };
    if leaf.key_count() == 0 || first_index(&leaf, start, direction).is_none() {
        return false;
    }
    let in_range = match direction {
        Direction::Forward => start >= leaf.key(0),
        Direction::Reverse => start <= leaf.key(leaf.key_count() - 1),
    };
    in_range && matches!(leaf.incoming_link(direction), Ok(id) if id == hint.incoming)
}

pub(crate) struct PageBuilder {
    bytes: Vec<u8>,
    count: i32,
    has_more: bool,
    required: Option<i32>,
    last_seen: Option<i64>,
    last_returned: Option<i64>,
    /// Stop once this many records are in the page (`usize::MAX` = byte cap only).
    max_records: usize,
}

impl PageBuilder {
    pub(crate) fn new(max_records: usize) -> Self {
        Self {
            bytes: Vec::new(),
            count: 0,
            has_more: false,
            required: None,
            last_seen: None,
            last_returned: None,
            max_records,
        }
    }

    pub(crate) fn check_order(&self, key: i64, direction: Direction) -> Result<(), i32> {
        if self.last_seen.is_some_and(|previous| match direction {
            Direction::Forward => key <= previous,
            Direction::Reverse => key >= previous,
        }) {
            return Err(internal("leaf traversal keys are not strictly ordered"));
        }
        Ok(())
    }

    /// Returns `true` when page construction must stop: the next entry did not
    /// fit, or this entry reached the record limit. A first-entry overflow never
    /// changes `last_returned`.
    pub(crate) fn push(&mut self, key: i64, body: impl AsRef<[u8]>, cap: usize) -> Result<bool, i32> {
        let body = body.as_ref();
        let body_length =
            i32::try_from(body.len()).map_err(|_| internal("record body is too large"))?;
        let entry_length = PAGE_ENTRY_HEADER
            .checked_add(body.len())
            .ok_or_else(|| internal("page entry length overflow"))?;
        if entry_length > cap.saturating_sub(self.bytes.len()) {
            self.has_more = true;
            if self.count == 0 {
                self.required = Some(entry_length.min(i32::MAX as usize) as i32);
            }
            return Ok(true);
        }

        self.bytes.extend_from_slice(&key.to_be_bytes());
        self.bytes.extend_from_slice(&body_length.to_be_bytes());
        self.bytes.extend_from_slice(body);
        self.count = self
            .count
            .checked_add(1)
            .ok_or_else(|| internal("page entry count overflow"))?;
        self.last_seen = Some(key);
        self.last_returned = Some(key);
        if self.count as usize >= self.max_records {
            // The window ends here; whether the range has another record is
            // answered by the next call, which may return an empty page.
            self.has_more = true;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn finish(self, hint: Option<LeafHint>) -> CursorPage {
        CursorPage {
            page: Page {
                bytes: self.bytes,
                count: self.count,
                has_more: self.has_more,
                required: self.required,
            },
            last_key: self.last_returned,
            hint,
            #[cfg(test)]
            used_hint: false,
        }
    }
}

pub(crate) fn read_page(
    cache: &mut OpJournal,
    root: i32,
    record_length: Option<usize>,
    bounds: Bounds,
    start: i64,
    direction: Direction,
    cap: usize,
    hint: Option<LeafHint>,
    max_records: usize,
) -> Result<CursorPage, i32> {
    let (mut node, expected_incoming, used_hint) = match hint {
        Some(hint) if usable_hint(cache, hint, record_length, start, direction) => {
            // The validation get above already cached and pinned the leaf.
            (cache.get(hint.leaf_id)?, Some(hint.incoming), true)
        }
        _ => (find_leaf(cache, root, start)?, None, false),
    };
    let mut id = node.buffer_id();
    let mut visited = HashSet::from([id]);
    let mut seek = start;
    let mut expected_incoming = expected_incoming;
    let mut builder = PageBuilder::new(max_records);

    loop {
        let (outgoing, incoming, stop, bounded) = {
            let leaf = Leaf::new(&node, cache, record_length)?;
            let incoming = leaf.incoming_link(direction)?;
            if expected_incoming.is_some_and(|expected| incoming != expected) {
                return Err(internal("inconsistent leaf sibling links"));
            }
            let count = leaf.key_count();
            let mut index = first_index(&leaf, seek, direction);
            let mut stop = false;
            let mut bounded = false;
            while let Some(at) = index {
                let key = leaf.key(at);
                if match direction {
                    Direction::Forward => key > bounds.max_key,
                    Direction::Reverse => key < bounds.min_key,
                } {
                    bounded = true;
                    break;
                }
                builder.check_order(key, direction)?;
                let body = leaf.body(at)?;
                if builder.push(key, body, cap)? {
                    stop = true;
                    break;
                }
                index = match direction {
                    Direction::Forward => (at + 1 < count).then_some(at + 1),
                    Direction::Reverse => at.checked_sub(1),
                };
            }
            (leaf.outgoing_link(direction)?, incoming, stop, bounded)
        };

        if stop {
            // The unwritten entry is still in this leaf and `last_key` did not
            // move, so the retry must start here instead of re-descending.
            return Ok(finish_page(
                builder,
                Some(LeafHint {
                    leaf_id: id,
                    incoming,
                    direction,
                }),
                used_hint,
            ));
        }
        if bounded {
            return Ok(finish_page(builder, None, used_hint));
        }
        let Some(next) = outgoing else {
            return Ok(finish_page(builder, None, used_hint));
        };
        if !visited.insert(next) {
            return Err(internal("cycle in leaf sibling links"));
        }
        expected_incoming = Some(id);
        id = next;
        node = cache.get(id)?;
        seek = match direction {
            Direction::Forward => bounds.min_key,
            Direction::Reverse => bounds.max_key,
        };
    }
}

/// One anchored window: the anchor leaf in ascending key order, the position of
/// the anchor predicate inside that window, and whether either end of the window
/// touches the range boundary. Plain data; no page bytes live past the ABI call.
pub(crate) fn empty_anchored() -> AnchoredPage {
    AnchoredPage {
        page: Page {
            bytes: Vec::new(),
            count: 0,
            has_more: false,
            required: None,
        },
        anchor_index: 0,
        has_prev: false,
        last_key: None,
    }
}

pub(crate) fn anchored_record_length(engine: &Engine) -> Result<Option<usize>, i32> {
    match engine.fixed_length {
        Some(length) => Ok(Some(
            usize::try_from(length).map_err(|_| internal("invalid fixed record length"))?,
        )),
        None => Ok(None),
    }
}

/// First key in the inclusive `[min_key, max_key]` range, without building a
/// cursor, a page or a decoded body. One descent plus at most a short sibling
/// walk; `None` means the range holds no record.
pub(crate) fn first_key_in_range(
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
        let mut id = find_leaf(cache, root, min_key)?.buffer_id();
        let mut visited = HashSet::from([id]);
        loop {
            let next = {
                let node = cache.get(id)?;
                let leaf = Leaf::new(&node, cache, record_length)?;
                if let Some(at) = first_index(&leaf, min_key, Direction::Forward) {
                    let key = leaf.key(at);
                    if key > max_key {
                        return Ok(None);
                    }
                    return Ok(Some(key));
                }
                leaf.outgoing_link(Direction::Forward)?
            };
            match next {
                Some(next_id) if visited.insert(next_id) => id = next_id,
                _ => return Ok(None),
            }
        }
    })
}
