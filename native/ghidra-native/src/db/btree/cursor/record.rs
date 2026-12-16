use super::*;

/// Image-path locate for the single-call entries (`get`, `has`, one-record
/// `read_at`). `Unavailable` hands the caller back to the journalled descent;
/// no second descent is attempted here.
pub(crate) fn lookup_record(
    engine: &mut Engine,
    key: i64,
    inclusive: bool,
    direction: Direction,
    cross: bool,
) -> Result<FastLookup, i32> {
    if engine.root < 0 {
        return Ok(FastLookup::Missing);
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
    if !direct {
        return Ok(FastLookup::Unavailable);
    }
    let bm = &engine.bm;
    let store = &engine.images;
    let page_versions = engine.scoped_cache;
    let root_image = &mut engine.root_image;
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
        cross,
    );
    if !page_versions {
        let m_end = lock(bm).mod_count();
        lock(store).finish_read(m0, m_end, 0);
    }
    Ok(match outcome? {
        Some(record) => FastLookup::Found(record),
        None => FastLookup::Missing,
    })
}

/// Copy an image-located body. An indirect record is assembled from its chain
/// exactly like the journalled path, but without a `Node` or journal entry.
pub(crate) fn read_record_body(bm: &Mutex<Bm>, record: &ImageRecord) -> Result<Vec<u8>, i32> {
    match record.body {
        ImageBody::Inline { offset, length } => Ok(record.image[offset..offset + length].to_vec()),
        ImageBody::Indirect { chain } => {
            let mut guard = lock(bm);
            let mut chain = ChainedBuffer::open(&mut guard, chain)
                .map_err(|error| internal(&error.message().to_owned()))?;
            let length = chain.length();
            chain
                .get(&mut guard, 0, length)
                .map_err(|error| internal(&error.message().to_owned()))
        }
    }
}

/// The single leaf-walk behind every image-path lookup.
#[allow(clippy::too_many_arguments)]
pub(crate) fn find_record_in_images(
    bm: &Mutex<Bm>,
    store: &Mutex<NodeImageStore>,
    page_versions: bool,
    cached_root: &mut Option<(i32, u64, Arc<Vec<u8>>)>,
    root_version: Option<u64>,
    root: i32,
    key: i64,
    inclusive: bool,
    direction: Direction,
    record_length: Option<usize>,
    cross: bool,
) -> Result<Option<ImageRecord>, i32> {
    // The root page carries no data but is visited by every lookup; reuse its
    // image while the page version proves it unchanged.
    let root_image = match cached_root {
        Some((id, version, image)) if *id == root && Some(*version) == root_version => {
            Arc::clone(image)
        }
        _ => {
            let image = load_image(bm, store, page_versions, root)?;
            if let Some(version) = root_version {
                *cached_root = Some((root, version, Arc::clone(&image)));
            }
            image
        }
    };
    let (mut id, mut image) = descend_from_image(bm, store, page_versions, root, root_image, key)?;
    let mut visited = [0i32; MAX_DESCENT];
    let mut depth = 0usize;
    let mut seek = key;
    let mut at_start = true;
    loop {
        if visited[..depth].contains(&id) {
            return Err(internal("cycle in leaf sibling links"));
        }
        if depth == MAX_DESCENT {
            return Err(internal("leaf sibling walk exceeds limit"));
        }
        visited[depth] = id;
        depth += 1;

        // The leaf format follows the schema, exactly like `Leaf::new`; a node
        // whose type disagrees is rejected rather than guessed at.
        let found = match record_length {
            Some(length) => {
                if image[0] != 2 {
                    return Err(internal("invalid fixed leaf or record length"));
                }
                let entry_size = KEY_SIZE + length;
                let count = read_i32(&image, 1) as usize;
                if count != 0 && FIXED_LEAF_HEADER_SIZE + count * entry_size > image.len() {
                    return Err(internal("invalid fixed leaf or record length"));
                }
                image_seek_index(count, seek, inclusive && at_start, direction, |index| {
                    read_i64(&image, FIXED_LEAF_HEADER_SIZE + index * entry_size)
                })
                .map(|index| {
                    let start = FIXED_LEAF_HEADER_SIZE + index * entry_size;
                    (
                        read_i64(&image, start),
                        ImageBody::Inline {
                            offset: start + KEY_SIZE,
                            length,
                        },
                    )
                })
            }
            None => {
                if image[0] != 1 {
                    return Err(internal("invalid variable leaf"));
                }
                let count = read_i32(&image, 1) as usize;
                if count != 0 && VAR_LEAF_HEADER_SIZE + count * VAR_LEAF_ENTRY_SIZE > image.len() {
                    return Err(internal("invalid variable leaf"));
                }
                image_seek_index(count, seek, inclusive && at_start, direction, |index| {
                    read_i64(&image, var_entry(index))
                })
                .map(|index| {
                    let body = if image[var_entry(index) + KEY_SIZE + 4] != 0 {
                        ImageBody::Indirect {
                            chain: read_i32(&image, var_offset(&image, index)),
                        }
                    } else {
                        let (offset, length) = var_span(&image, index);
                        ImageBody::Inline { offset, length }
                    };
                    (read_i64(&image, var_entry(index)), body)
                })
            }
        };

        if let Some((record_key, body)) = found {
            return Ok(Some(ImageRecord {
                key: record_key,
                image,
                body,
            }));
        }

        // An exact-key read stops in the descended leaf, exactly like
        // `key_index`; only a positioned read walks into the next sibling.
        if !cross {
            return Ok(None);
        }
        let link = read_i32(
            &image,
            match direction {
                Direction::Forward => 9,
                Direction::Reverse => 5,
            },
        );
        match link {
            -1 => return Ok(None),
            0.. => id = link,
            _ => return Err(internal("invalid negative leaf sibling id")),
        }
        image = load_image(bm, store, page_versions, id)?;
        seek = match direction {
            Direction::Forward => i64::MIN,
            Direction::Reverse => i64::MAX,
        };
        at_start = false;
    }
}
