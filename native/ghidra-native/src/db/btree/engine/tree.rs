use super::*;

/// Propagate a changed minimum up only the left spine (Java keyChanged).
pub(crate) fn change_minimum(cache: &mut OpJournal, path: &[(i32, usize)], new_key: i64) -> Result<(), i32> {
    for depth in (0..path.len()).rev() {
        let (parent_id, child_index) = path[depth];
        let parent = cache.get(parent_id)?;
        parent
            .as_interior()
            .ok_or_else(|| internal("invalid parent during minimum-key change"))?
            .set_key(child_index, new_key);
        parent.write(cache, true)?;
        if child_index != 0 {
            break;
        }
    }
    Ok(())
}

/// Repair the separator chain for `key` starting at the tree's current root.
/// A leaf split can raise a new root after the descent path was captured, so
/// the cached path may top out at the old root and leave the new one stale.
pub(crate) fn change_minimum_from_root(cache: &mut OpJournal, root: i32, key: i64) -> Result<(), i32> {
    let mut path = Vec::new();
    let mut id = root;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(id) {
            return Err(internal("cycle in node tree"));
        }
        let node = cache.get(id)?;
        let Some(interior) = node.as_interior() else {
            break;
        };
        if interior.key_count() < 2 {
            return Err(internal("interior node has fewer than two children"));
        }
        let index = interior.find_child(key);
        path.push((id, index));
        id = interior.child(index);
    }
    change_minimum(cache, &path, key)
}

pub(crate) fn new_root(
    cache: &mut OpJournal,
    left_key: i64,
    left: i32,
    right_key: i64,
    right: i32,
) -> Result<i32, i32> {
    let root = cache.create(0, -1, -1)?;
    root.as_interior().unwrap().insert_entry(0, left_key, left);
    root.as_interior()
        .unwrap()
        .insert_entry(1, right_key, right);
    root.write(cache, true)?;
    Ok(root.buffer_id())
}

/// Insert a right sibling at its parent, splitting interior nodes bottom-up.
/// `path` excludes the leaf and runs from root to the leaf's direct parent.
pub(crate) fn append_child(
    cache: &mut OpJournal,
    path: &mut Vec<(i32, usize)>,
    current_root: i32,
    key: i64,
    right: i32,
) -> Result<i32, i32> {
    let Some((parent_id, _)) = path.pop() else {
        return Err(internal("child insert reached above the root"));
    };
    let parent = cache.get(parent_id)?;
    let mut interior = parent
        .as_interior()
        .ok_or_else(|| internal("invalid parent during child insert"))?;
    if interior.insert_space().is_some() {
        let index = -(interior.key_index(key) + 1) as usize;
        interior.insert_entry(index, key, right);
        parent.write(cache, true)?;
        return Ok(current_root);
    }

    let right_parent = cache.create(0, -1, -1)?;
    let right_key = parent
        .as_interior()
        .unwrap()
        .split_data(&mut right_parent.as_interior().unwrap());
    let left_parent_id = parent.buffer_id();
    let right_parent_id = right_parent.buffer_id();
    // LongKeyInteriorNode.split: compare the new child against the promoted
    // right minimum, then insert into the appropriate half.
    if key < right_key {
        let index = -(parent.as_interior().unwrap().key_index(key) + 1) as usize;
        parent
            .as_interior()
            .unwrap()
            .insert_entry(index, key, right);
    } else {
        let index = -(right_parent.as_interior().unwrap().key_index(key) + 1) as usize;
        right_parent
            .as_interior()
            .unwrap()
            .insert_entry(index, key, right);
    }
    parent.write(cache, true)?;
    right_parent.write(cache, true)?;
    drop(parent);
    drop(right_parent);
    if path.is_empty() {
        let left_key = cache.get(left_parent_id)?.as_interior().unwrap().key(0);
        new_root(cache, left_key, left_parent_id, right_key, right_parent_id)
    } else {
        append_child(cache, path, current_root, right_key, right_parent_id)
    }
}

pub(crate) fn lookup_body(engine: &mut Engine, key: i64) -> Result<Option<Vec<u8>>, i32> {
    if engine.root < 0 {
        return Ok(None);
    }
    // One-shot point read: locate the record on the page images and copy its
    // body straight out. A shared manager or transaction pinning keeps the
    // journalled descent below.
    match cursor::lookup_record(engine, key, true, Direction::Forward, false)? {
        cursor::FastLookup::Unavailable => {}
        cursor::FastLookup::Missing => return Ok(None),
        cursor::FastLookup::Found(record) => {
            if record.key != key {
                return Ok(None);
            }
            return cursor::read_record_body(&engine.bm, &record).map(Some);
        }
    }
    if engine.fixed_length.is_none() {
        return lookup_variable_body(engine, key);
    }
    let length = record_length(engine)?;
    let root = engine.root;
    with_node_cache(engine, true, |cache| {
        let mut id = root;
        let mut visited = HashSet::new();
        loop {
            if !visited.insert(id) {
                return Err(internal("cycle in node tree"));
            }
            let node = cache.get(id)?;
            if let Some(interior) = node.as_interior() {
                if interior.key_count() < 2 {
                    return Err(internal("interior node has fewer than two children"));
                }
                id = interior.child(interior.find_child(key));
                continue;
            }
            let leaf = node
                .as_fixed_leaf(length)
                .ok_or_else(|| internal("invalid fixed leaf or record length"))?;
            let index = leaf.key_index(key);
            return Ok((index >= 0).then(|| leaf.body(index as usize)));
        }
    })
}

pub(crate) fn lookup_variable_body(engine: &mut Engine, key: i64) -> Result<Option<Vec<u8>>, i32> {
    let root = engine.root;
    with_node_cache(engine, true, |cache| {
        let mut id = root;
        let mut visited = HashSet::new();
        loop {
            if !visited.insert(id) {
                return Err(internal("cycle in node tree"));
            }
            let node = cache.get(id)?;
            if let Some(interior) = node.as_interior() {
                if interior.key_count() < 2 {
                    return Err(internal("interior node has fewer than two children"));
                }
                id = interior.child(interior.find_child(key));
                continue;
            }
            let leaf = node
                .as_var_leaf(cache)
                .ok_or_else(|| internal("invalid variable leaf"))?;
            let index = leaf.key_index(key);
            return Ok((index >= 0)
                .then(|| leaf.body(index as usize))
                .transpose()?);
        }
    })
}

pub(crate) fn get_body(table: u64, key: i64) -> Result<Option<Vec<u8>>, i32> {
    with_engine_mut(table, |engine| lookup_body(engine, key))
}

pub(crate) fn put_body(table: u64, key: i64, body: &[u8]) -> Result<(i32, bool), i32> {
    put_body_observed(table, key, body, &mut |_| Ok(()))
}

/// Put with an observer invoked inside the located leaf, before the record is
/// replaced or inserted. `Some(body)` is the record being replaced; `None` is an
/// insert. This replaces a second Java-initiated descent that fetched the old
/// body for secondary-index maintenance.
pub(crate) fn put_body_observed(
    table: u64,
    key: i64,
    body: &[u8],
    observer: &mut dyn FnMut(Option<&[u8]>) -> Result<(), i32>,
) -> Result<(i32, bool), i32> {
    with_engine_mut(table, |engine| {
        // G6 (A13): the put is recorded at its production point, before the
        // write and before the observer. Java `Table.putRecord` traces before
        // `storage.put` (`db/Table.java:1319-1321` vs `:1355`), so a refused
        // write still shows up in the sequence.
        let table_num = table_number(engine);
        let bm = Arc::clone(&engine.bm);
        crate::db::events::emit(
            &bm,
            crate::db::events::GN_EV_PUT,
            table_num,
            key,
            body.len() as i32,
        );
        let result = put_body_observed_in(engine, key, body, observer)?;
        // G1: a successful put raises the high-water mark (`db/Table.java:1372-1375`).
        note_key_used(engine, key)?;
        Ok(result)
    })
}

pub(crate) fn illegal(message: &str) -> i32 {
    set_err(message, crate::GN_E_ILLEGAL_ARG);
    crate::GN_E_ILLEGAL_ARG
}

/// Field-key put (LS-3 T2 Phase 3, DA132–DA135): insert into a
/// variable-string or fixed-width field-key table, descending interiors
/// and splitting leaves/interiors as Java does. Update-in-place and
/// chained bodies still refuse. `view_epoch` bumps on entry like every
/// write (DA114: a refused write still counts as "may have moved").
pub(crate) fn put_fieldkey_body(table: u64, key: &[u8], body: &[u8]) -> Result<(i32, bool), i32> {
    fieldkey_write(table, key, Some(body))
}

/// Field-key delete counterpart of [`put_fieldkey_body`]; a missing key
/// is `Ok((root, false))`, not an error.
pub(crate) fn delete_fieldkey_body(table: u64, key: &[u8]) -> Result<(i32, bool), i32> {
    fieldkey_write(table, key, None)
}
