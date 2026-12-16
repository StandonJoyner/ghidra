use super::*;

/// Java `Table.hasRecord` parity: presence only. Descend once and check the
/// leaf's key index; never read a body or open an indirect record's chain.
pub(crate) fn has_key(table: u64, key: i64) -> Result<bool, i32> {
    with_engine_mut(table, |engine| has_key_in(engine, key))
}

pub(crate) fn has_key_in(engine: &mut Engine, key: i64) -> Result<bool, i32> {
    {
        if engine.root < 0 {
            return Ok(false);
        }
        // Presence needs no body: the image locate stops at the entry header.
        match cursor::lookup_record(engine, key, true, Direction::Forward, false)? {
            cursor::FastLookup::Unavailable => {}
            cursor::FastLookup::Missing => return Ok(false),
            cursor::FastLookup::Found(record) => return Ok(record.key == key),
        }
        let root = engine.root;
        let length = engine
            .fixed_length
            .is_some()
            .then(|| record_length(engine))
            .transpose()?;
        with_node_cache(engine, true, |cache| {
            let node = cursor::find_leaf(cache, root, key)?;
            let found = match length {
                Some(length) => {
                    node.as_fixed_leaf(length)
                        .ok_or_else(|| internal("invalid fixed leaf or record length"))?
                        .key_index(key)
                        >= 0
                }
                None => {
                    node.as_var_leaf(cache)
                        .ok_or_else(|| internal("invalid variable leaf"))?
                        .key_index(key)
                        >= 0
                }
            };
            Ok(found)
        })
    }
}

/// Smallest key of the inclusive range, or `None`. A key-only probe: no cursor
/// slot, no page encoding and no body decode (task 14d-2 single-record probe).
pub(crate) fn first_key_in_range(
    table: u64,
    min_key: i64,
    max_key: i64,
) -> Result<Option<i64>, i32> {
    with_engine_mut(table, |engine| {
        cursor::first_key_in_range(engine, min_key, max_key)
    })
}

/// Largest key of the inclusive range, or `None`.
pub(crate) fn last_key_in_range(
    table: u64,
    min_key: i64,
    max_key: i64,
) -> Result<Option<i64>, i32> {
    with_engine_mut(table, |engine| {
        cursor::last_key_in_range(engine, min_key, max_key)
    })
}

pub(crate) fn interior_max_keys(node: &super::super::Node) -> Result<usize, i32> {
    if node.as_interior().is_none() {
        return Err(internal("invalid interior node during delete"));
    }
    Ok((node.buffer().len() - super::super::node::NODE_HEADER_SIZE) / super::super::node::INTERIOR_ENTRY_SIZE)
}

/// LongKeyInteriorNode.deleteChild, including two-child root collapse.
/// `path` contains the parent's own route and is consumed bottom-up.
pub(crate) fn delete_child(
    cache: &mut OpJournal,
    path: &mut Vec<(i32, usize)>,
    current_root: i32,
    key: i64,
) -> Result<i32, i32> {
    let is_root = path.len() == 1;
    let (parent_id, _) = path
        .pop()
        .ok_or_else(|| internal("child delete reached above the root"))?;
    let parent = cache.get(parent_id)?;
    let key_index = parent
        .as_interior()
        .ok_or_else(|| internal("invalid parent during child delete"))?
        .key_index(key);
    if key_index < 0 {
        return Err(internal("missing child separator during delete"));
    }
    let index = key_index as usize;
    if parent.as_interior().unwrap().key_count() == 2 && is_root {
        let survivor = parent.as_interior().unwrap().child(1 - index);
        cache.delete_buffer(parent_id)?;
        return Ok(survivor);
    }
    parent.as_interior().unwrap().delete_entry(index);
    let new_minimum = parent.as_interior().unwrap().key(0);
    parent.write(cache, true)?;
    if index == 0 {
        change_minimum(cache, path, new_minimum)?;
    }
    // The root has no sibling to rebalance with; only a two-child root
    // collapses, handled above.
    if is_root {
        return Ok(current_root);
    }
    let balance_parent_id = path
        .last()
        .copied()
        .ok_or_else(|| internal("missing parent during interior balancing"))?
        .0;
    balance_child(cache, path, current_root, balance_parent_id, parent_id)
}

/// LongKeyInteriorNode.balanceChild: right sibling first, merge first,
/// otherwise redistribute around the integer midpoint.
pub(crate) fn balance_child(
    cache: &mut OpJournal,
    path: &[(i32, usize)],
    current_root: i32,
    parent_id: i32,
    node_id: i32,
) -> Result<i32, i32> {
    let parent = cache.get(parent_id)?;
    let max_keys = interior_max_keys(&parent)?;
    let node = cache.get(node_id)?;
    let node_count = node.as_interior().unwrap().key_count();
    if node_count > max_keys / 2 {
        return Ok(current_root);
    }
    let node_minimum = node.as_interior().unwrap().key(0);
    drop(node);
    let index = parent.as_interior().unwrap().find_child(node_minimum);
    let node_is_rightmost = index + 1 == parent.as_interior().unwrap().key_count();
    let (left_id, right_id) = if node_is_rightmost {
        (parent.as_interior().unwrap().child(index - 1), node_id)
    } else {
        (node_id, parent.as_interior().unwrap().child(index + 1))
    };
    let left = cache.get(left_id)?;
    let right = cache.get(right_id)?;
    let left_count = left.as_interior().unwrap().key_count();
    let right_count = right.as_interior().unwrap().key_count();
    let old_right_key = right.as_interior().unwrap().key(0);
    if left_count + right_count <= max_keys {
        left.as_interior()
            .unwrap()
            .move_keys_left(&mut right.as_interior().unwrap(), right_count);
        left.write(cache, true)?;
        cache.delete_buffer(right_id)?;
        return delete_child(cache, &mut path.to_vec(), current_root, old_right_key);
    }

    let new_left_count = (left_count + right_count) / 2;
    if new_left_count < left_count {
        left.as_interior().unwrap().move_keys_right(
            &mut right.as_interior().unwrap(),
            left_count - new_left_count,
        );
    } else if new_left_count > left_count {
        left.as_interior().unwrap().move_keys_left(
            &mut right.as_interior().unwrap(),
            new_left_count - left_count,
        );
    }
    left.write(cache, true)?;
    right.write(cache, true)?;
    let new_right_key = right.as_interior().unwrap().key(0);
    // keyChanged(rightKey, newRightKey) addresses the right child's separator,
    // not the left child's index used to choose the sibling pair.
    let right_index = if node_is_rightmost { index } else { index + 1 };
    parent
        .as_interior()
        .unwrap()
        .set_key(right_index, new_right_key);
    parent.write(cache, true)?;
    Ok(current_root)
}

pub(crate) fn delete_key(table: u64, key: i64) -> Result<(i32, bool), i32> {
    with_engine_mut(table, |engine| delete_key_in(engine, key))
}

pub(crate) fn delete_key_in(engine: &mut Engine, key: i64) -> Result<(i32, bool), i32> {
    // G6 (A13): the delete is recorded on entry, before the invalidation bump
    // below. Java `deleteRecord(long)` traces before the write
    // (`db/Table.java:1484-1489`), and the event reports the delete even when
    // the key turns out to be absent.
    let table_num = table_number(engine);
    let bm = Arc::clone(&engine.bm);
    crate::db::events::emit(&bm, crate::db::events::GN_EV_DELETE, table_num, key, 0);
    // Same invalidation rule as `put_body_observed_in`: a delete may republish
    // or free a page, so no view created before it may be read afterwards.
    engine.view_epoch = engine.view_epoch.wrapping_add(1);
    {
        if engine.fixed_length.is_none() {
            return delete_variable_key(engine, key);
        }
        let length = record_length(engine)?;
        let root = engine.root;
        let result = with_node_cache(engine, false, |cache| {
            if root < 0 {
                return Ok((root, false));
            }
            let mut id = root;
            let mut path = Vec::new();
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
                    let index = interior.find_child(key);
                    path.push((id, index));
                    id = interior.child(index);
                    continue;
                }
                let mut leaf = node
                    .as_fixed_leaf(length)
                    .ok_or_else(|| internal("invalid fixed leaf or record length"))?;
                let index = leaf.key_index(key);
                if index < 0 {
                    return Ok((root, false));
                }
                let index = index as usize;
                let old_minimum = leaf.key(0);
                if leaf.key_count() == 1 {
                    // LongKeyRecordNode.removeLeaf: unlink siblings before the
                    // parent removes this child; deletion itself is deferred.
                    let previous = leaf.previous_leaf();
                    let next = leaf.next_leaf();
                    if previous >= 0 {
                        let sibling = cache.get(previous)?;
                        let mut sibling = sibling
                            .as_fixed_leaf(length)
                            .ok_or_else(|| internal("invalid previous leaf during leaf removal"))?;
                        sibling.set_links(sibling.previous_leaf(), next);
                        sibling.node.write(cache, true)?;
                    }
                    if next >= 0 {
                        let sibling = cache.get(next)?;
                        let mut sibling = sibling
                            .as_fixed_leaf(length)
                            .ok_or_else(|| internal("invalid next leaf during leaf removal"))?;
                        sibling.set_links(previous, sibling.next_leaf());
                        sibling.node.write(cache, true)?;
                    }
                    cache.delete_buffer(id)?;
                    if path.is_empty() {
                        return Ok((-1, true));
                    }
                    let root = delete_child(cache, &mut path, root, old_minimum)?;
                    return Ok((root, true));
                }
                leaf.remove(index);
                leaf.node.write(cache, true)?;
                if index == 0 {
                    change_minimum(cache, &path, leaf.key(0))?;
                }
                return Ok((root, true));
            }
        });
        let (root, deleted) = result?;
        engine.root = root;
        Ok((root, deleted))
    }
}

/// Java `LongKeyRecordNode.deleteRecord(key, table = null)` inside the
/// caller's journal: unlink a one-record leaf and repair the interior chain,
/// or drop the record and report the new leftmost key. The put path reuses
/// this for the removal half of `VarRecNode.updateRecord` (`db/VarRecNode.java:326-330`),
/// then re-descends in the same page order.
pub(crate) fn delete_variable_in_cache(
    cache: &mut OpJournal,
    root: i32,
    key: i64,
) -> Result<(i32, bool), i32> {
    let mut id = root;
    let mut path = Vec::new();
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
            let index = interior.find_child(key);
            path.push((id, index));
            id = interior.child(index);
            continue;
        }
        let mut leaf = node
            .as_var_leaf(cache)
            .ok_or_else(|| internal("invalid variable leaf"))?;
        let index = leaf.key_index(key);
        if index < 0 {
            return Ok((root, false));
        }
        let index = index as usize;
        let old_minimum = leaf.key(0);
        if leaf.key_count() == 1 {
            leaf.delete_chains()?;
            let previous = leaf.previous_leaf();
            let next = leaf.next_leaf();
            if previous >= 0 {
                let sibling = cache.get(previous)?;
                let mut sibling = sibling
                    .as_var_leaf(cache)
                    .ok_or_else(|| internal("invalid previous variable leaf"))?;
                sibling.set_links(sibling.previous_leaf(), next);
                sibling.node.write(cache, true)?;
            }
            if next >= 0 {
                let sibling = cache.get(next)?;
                let mut sibling = sibling
                    .as_var_leaf(cache)
                    .ok_or_else(|| internal("invalid next variable leaf"))?;
                sibling.set_links(previous, sibling.next_leaf());
                sibling.node.write(cache, true)?;
            }
            cache.delete_buffer(id)?;
            if path.is_empty() {
                return Ok((-1, true));
            }
            let root = delete_child(cache, &mut path, root, old_minimum)?;
            return Ok((root, true));
        }
        leaf.remove(index)?;
        leaf.node.write(cache, true)?;
        if index == 0 {
            change_minimum(cache, &path, leaf.key(0))?;
        }
        return Ok((root, true));
    }
}

pub(crate) fn delete_variable_key(engine: &mut Engine, key: i64) -> Result<(i32, bool), i32> {
    let root = engine.root;
    if root < 0 {
        // Deleting from an empty variable tree is simply "not found"; only the
        // fixed path validates the record length (delete_key does that before
        // dispatching here).
        return Ok((root, false));
    }
    let result = with_node_cache(engine, false, |cache| {
        delete_variable_in_cache(cache, root, key)
    });
    let (root, deleted) = result?;
    engine.root = root;
    Ok((root, deleted))
}
