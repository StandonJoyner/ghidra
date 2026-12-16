use super::*;

/// One validated page image, loaded without building a `Node`. A store hit is
/// the common case; a miss takes the BufferMgr page once, validates it, hands
/// the clean pin straight back and keeps the bytes as the shared image.
pub(crate) fn load_image(
    bm: &Mutex<Bm>,
    store: &Mutex<NodeImageStore>,
    page_versions: bool,
    id: i32,
) -> Result<Arc<Vec<u8>>, i32> {
    let version = if page_versions {
        lock(bm).page_version(id)
    } else {
        None
    };
    let hit = if page_versions {
        lock(store).get_versioned(id, version)
    } else {
        lock(store).get(id)
    };
    if let Some(image) = hit {
        return Ok(image);
    }
    let bytes = lock(bm)
        .get_buffer(id)
        .map_err(|error| internal(&error.message().to_owned()))?;
    if let Err(error) = Node::parse(id, &bytes) {
        let _ = lock(bm).release_buffer(id, &bytes, false, false);
        return Err(error);
    }
    let image = Arc::new(bytes);
    lock(bm)
        .release_buffer(id, image.as_slice(), false, false)
        .map_err(|error| internal(&error.message().to_owned()))?;
    match version {
        Some(version) => lock(store).insert_versioned(id, Arc::clone(&image), version),
        None => lock(store).insert(id, Arc::clone(&image)),
    }
    Ok(image)
}

/// Index of the last interior separator `<= key` (Java `getIdIndex`), read
/// straight from the image: keys below separator 0 use child 0.
pub(crate) fn interior_child_index(image: &[u8], count: usize, key: i64) -> usize {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = low + (high - low) / 2;
        if read_i64(image, NODE_HEADER_SIZE + middle * INTERIOR_ENTRY_SIZE) <= key {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low.saturating_sub(1)
}

/// Descent to the first leaf whose separator range can hold `key`, starting
/// from an already loaded root image so the root is not resolved twice.
pub(crate) fn descend_from_image(
    bm: &Mutex<Bm>,
    store: &Mutex<NodeImageStore>,
    page_versions: bool,
    mut id: i32,
    mut image: Arc<Vec<u8>>,
    key: i64,
) -> Result<(i32, Arc<Vec<u8>>), i32> {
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
        if image[0] != 0 {
            return Ok((id, image));
        }
        let count = read_i32(&image, 1) as usize;
        if count < 2 {
            return Err(internal("interior node has fewer than two children"));
        }
        id = read_i32(
            &image,
            NODE_HEADER_SIZE
                + interior_child_index(&image, count, key) * INTERIOR_ENTRY_SIZE
                + KEY_SIZE,
        );
        image = load_image(bm, store, page_versions, id)?;
    }
}

/// Binary search for the first record a seek observes, mirroring
/// [`seek_index`] exactly but over raw image bytes.
pub(crate) fn image_seek_index(
    count: usize,
    key: i64,
    inclusive: bool,
    direction: Direction,
    key_at: impl Fn(usize) -> i64,
) -> Option<usize> {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = low + (high - low) / 2;
        let at = key_at(middle);
        let move_right = match direction {
            Direction::Forward if inclusive => at < key,
            Direction::Forward => at <= key,
            Direction::Reverse if inclusive => at <= key,
            Direction::Reverse => at < key,
        };
        if move_right {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    match direction {
        Direction::Forward => (low < count).then_some(low),
        Direction::Reverse => low.checked_sub(1),
    }
}

pub(crate) fn var_entry(index: usize) -> usize {
    VAR_LEAF_HEADER_SIZE + index * VAR_LEAF_ENTRY_SIZE
}

pub(crate) fn var_offset(image: &[u8], index: usize) -> usize {
    read_i32(image, var_entry(index) + KEY_SIZE) as usize
}

/// Inline body span `(offset, length)`; the previous entry's offset bounds it,
/// the first body ends at the buffer end (Java `VarRecNode` layout).
pub(crate) fn var_span(image: &[u8], index: usize) -> (usize, usize) {
    let end = if index == 0 {
        image.len()
    } else {
        var_offset(image, index - 1)
    };
    (var_offset(image, index), end - var_offset(image, index))
}

/// One record located through page images, without a `Node`.
pub(crate) struct ImageRecord {
    pub(crate) key: i64,
    pub(crate) image: Arc<Vec<u8>>,
    pub(crate) body: ImageBody,
}

/// Where an image-located record's body lives.
pub(crate) enum ImageBody {
    /// Inline body at `offset..offset + length` inside `ImageRecord::image`.
    Inline { offset: usize, length: usize },
    /// First buffer id of the chain holding an indirect variable body.
    Indirect { chain: i32 },
}

/// Outcome of an image-path locate for a single-call table entry.
pub(crate) enum FastLookup {
    /// Shared manager or transaction pinning: keep the journalled descent.
    Unavailable,
    Missing,
    Found(ImageRecord),
}

/// Locate one record using only page image slices. The caller has already
/// ruled out a shared manager and transaction pinning, and has read the root's
/// page version under the same lock as `m0`.
pub(crate) fn lookup_view_images(
    bm: &Mutex<Bm>,
    store: &Mutex<NodeImageStore>,
    page_versions: bool,
    root_image: &mut Option<(i32, u64, Arc<Vec<u8>>)>,
    m0: i64,
    root_version: Option<u64>,
    root: i32,
    key: i64,
    inclusive: bool,
    direction: Direction,
    record_length: Option<usize>,
) -> Result<ViewLookup, i32> {
    if !page_versions {
        lock(store).begin(m0 as u64);
    }
    let outcome = find_record_in_images(
        bm,
        store,
        page_versions,
        root_image,
        root_version,
        root,
        key,
        inclusive,
        direction,
        record_length,
        true,
    );
    if !page_versions {
        let m_end = lock(bm).mod_count();
        lock(store).finish_read(m0, m_end, 0);
    }
    Ok(match outcome? {
        None => ViewLookup::Missing,
        Some(record) => match record.body {
            ImageBody::Inline { offset, length } => ViewLookup::View {
                key: record.key,
                image: record.image,
                offset,
                length,
            },
            ImageBody::Indirect { .. } => ViewLookup::NotRepresentable,
        },
    })
}
