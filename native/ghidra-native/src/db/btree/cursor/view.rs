use super::*;

pub(crate) fn empty_page() -> CursorPage {
    CursorPage {
        page: Page {
            bytes: Vec::new(),
            count: 0,
            has_more: false,
            required: None,
        },
        last_key: None,
        hint: None,
        #[cfg(test)]
        used_hint: false,
    }
}

pub(crate) fn finish_page(builder: PageBuilder, hint: Option<LeafHint>, used_hint: bool) -> CursorPage {
    let page = builder.finish(hint);
    #[cfg(test)]
    let page = {
        let mut page = page;
        page.used_hint = used_hint;
        page
    };
    #[cfg(not(test))]
    let _ = used_hint;
    page
}

/// Apply the shared memory-engine cursor contract without adding/subtracting at
/// an i64 boundary unless the result exists.
pub(crate) fn resume_key(bounds: Bounds, last_key: Option<i64>, direction: Direction) -> Option<i64> {
    let key = match last_key {
        Some(key) => match direction {
            Direction::Forward => key.checked_add(1)?,
            Direction::Reverse => key.checked_sub(1)?,
        },
        None => match direction {
            Direction::Forward if bounds.start_inclusive => bounds.start_key,
            Direction::Forward => bounds.start_key.checked_add(1)?,
            Direction::Reverse if bounds.start_inclusive => bounds.start_key,
            Direction::Reverse => bounds.start_key.checked_sub(1)?,
        },
    };
    match direction {
        Direction::Forward => {
            let key = key.max(bounds.min_key);
            (key <= bounds.max_key).then_some(key)
        }
        Direction::Reverse => {
            let key = key.min(bounds.max_key);
            (key >= bounds.min_key).then_some(key)
        }
    }
}
/// Result of [`lookup_view`]. `NotRepresentable` means the record exists but its
/// bytes are not inside a shared page image (an indirect variable record, or a
/// tree read without the image store), so the caller must use the copying path.
pub(crate) enum ViewLookup {
    Missing,
    View {
        key: i64,
        image: Arc<Vec<u8>>,
        offset: usize,
        length: usize,
    },
    NotRepresentable,
}

/// Locate one record with a single descent and return a zero-copy view of its
/// body inside the borrowed page image. No record body is copied and no page is
/// assembled; only the leaf's entry offsets are read.
///
/// The common case reads the shared page images directly as slices: no `Node`,
/// no per-operation journal and no `Rc` wrapper is built. Anything that needs
/// the journalled path (a shared BufferMgr, transaction pinning) falls back to
/// the `Node`-based descent unchanged.
pub(crate) fn lookup_view(
    engine: &mut Engine,
    key: i64,
    inclusive: bool,
    direction: Direction,
) -> Result<ViewLookup, i32> {
    if engine.root < 0 {
        return Ok(ViewLookup::Missing);
    }
    let record_length = match engine.fixed_length {
        Some(length) => {
            Some(usize::try_from(length).map_err(|_| internal("invalid fixed record length"))?)
        }
        None => None,
    };
    let root = engine.root;
    let (m0, direct, root_version) = {
        let bm = lock(&engine.bm);
        (
            bm.mod_count(),
            bm.pin_limit() == 0 && !bm.is_shared(),
            bm.page_version(root),
        )
    };
    if direct {
        let bm = &engine.bm;
        let store = &engine.images;
        let page_versions = engine.scoped_cache;
        let root_image = &mut engine.root_image;
        return lookup_view_images(
            bm,
            store,
            page_versions,
            root_image,
            m0,
            root_version,
            root,
            key,
            inclusive,
            direction,
            record_length,
        );
    }
    lookup_view_journal(engine, root, key, inclusive, direction, record_length)
}

/// The journalled descent used when the shared image store cannot serve the
/// record: a shared BufferMgr, transaction pinning, or a table read without the
/// engine cache. Builds one `Node` per visited page through the `OpJournal`.
pub(crate) fn lookup_view_journal(
    engine: &mut Engine,
    root: i32,
    key: i64,
    inclusive: bool,
    direction: Direction,
    record_length: Option<usize>,
) -> Result<ViewLookup, i32> {
    with_node_cache(engine, true, |cache| {
        let mut node = find_leaf(cache, root, key)?;
        let mut id = node.buffer_id();
        let mut visited = HashSet::from([id]);
        let mut seek = key;
        let mut at_start = true;
        loop {
            let step = {
                let leaf = Leaf::new(&node, cache, record_length)?;
                // Inclusivity applies only to the requested key. After crossing
                // into a sibling the seek is `i64::MIN`/`i64::MAX`, whose only
                // meaningful interpretation is the first/last entry.
                match seek_index(&leaf, seek, inclusive && at_start, direction) {
                    Some(index) => {
                        let record_key = leaf.key(index);
                        let Some((offset, length)) = leaf.view_span(index) else {
                            return Ok(ViewLookup::NotRepresentable);
                        };
                        let Some(image) = node.shared_bytes() else {
                            return Ok(ViewLookup::NotRepresentable);
                        };
                        ViewStep::Done(ViewLookup::View {
                            key: record_key,
                            image,
                            offset,
                            length,
                        })
                    }
                    None => match leaf.outgoing_link(direction)? {
                        Some(next) => ViewStep::Next(next),
                        None => ViewStep::Done(ViewLookup::Missing),
                    },
                }
            };
            let next_id = match step {
                ViewStep::Done(result) => return Ok(result),
                ViewStep::Next(next_id) => next_id,
            };
            if !visited.insert(next_id) {
                return Err(internal("cycle in leaf sibling links"));
            }
            id = next_id;
            node = cache.get(id)?;
            seek = match direction {
                Direction::Forward => i64::MIN,
                Direction::Reverse => i64::MAX,
            };
            at_start = false;
        }
    })
}

pub(crate) enum ViewStep {
    Next(i32),
    Done(ViewLookup),
}

pub(crate) fn lock<T>(cell: &Mutex<T>) -> MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|error| error.into_inner())
}
