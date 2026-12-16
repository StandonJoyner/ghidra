use super::*;

pub(crate) fn fieldkey_write_in(
    engine: &mut Engine,
    key: &[u8],
    body: Option<&[u8]>,
) -> Result<(i32, bool), i32> {
    use super::super::fieldkey::{compare_var_keys, node_family, NodeFamily};
    use super::super::fieldnode::LeafWriteError as W;
    let order = crate::db::table::KeyOrder::for_key_type(engine.key_type);
    let shape = super::super::fieldkey::key_shape(engine.key_type)?;
    #[derive(Clone, Copy)]
    enum FkMode {
        Var {
            pk_len: usize,
            signed: bool,
        },
        Fixed {
            key_size: usize,
            record_length: usize,
        },
    }
    let mode = if let Some((pk_len, signed)) = order.var_pk() {
        FkMode::Var { pk_len, signed }
    } else if order.supports_fixed() {
        let super::super::fieldkey::KeyShape::Fixed(key_size) = shape else {
            return Err(illegal("field-key order/shape mismatch"));
        };
        // Index backing tables carry no fields, so the engine schema has no
        // fixed length; their records are zero-length by definition. A
        // genuine fixed-schema table reports Some(len) here instead.
        let record_length = usize::try_from(engine.fixed_length.unwrap_or(0))
            .map_err(|_| illegal("field-key table has no fixed record length"))?;
        FkMode::Fixed {
            key_size,
            record_length,
        }
    } else {
        return Err(illegal("not a supported field-key table"));
    };
    let pk_of = |mode: FkMode| -> (usize, bool) {
        match mode {
            FkMode::Var { pk_len, signed } => (pk_len, signed),
            FkMode::Fixed { key_size, .. } => (key_size, false),
        }
    };
    let leaf_type = |mode: FkMode| -> u8 {
        match mode {
            FkMode::Var { .. } => 4,
            FkMode::Fixed { .. } => 7,
        }
    };
    let init_leaf_header = |mode: FkMode, buf: &mut [u8], key_type: u8| match mode {
        FkMode::Var { .. } => {
            buf[0] = 4;
            buf[1] = key_type;
            buf[6..10].copy_from_slice(&(-1i32).to_be_bytes());
            buf[10..14].copy_from_slice(&(-1i32).to_be_bytes());
        }
        FkMode::Fixed { .. } => {
            buf[0] = 7;
            buf[5..9].copy_from_slice(&(-1i32).to_be_bytes());
            buf[9..13].copy_from_slice(&(-1i32).to_be_bytes());
        }
    };
    let init_interior_header = |mode: FkMode, buf: &mut [u8], key_type: u8| match mode {
        FkMode::Var { .. } => {
            buf[0] = 3;
            buf[1] = key_type;
        }
        FkMode::Fixed { .. } => {
            buf[0] = 5;
        }
    };
    let set_prev = |mode: FkMode, img: &mut [u8], v: i32| match mode {
        FkMode::Var { .. } => img[6..10].copy_from_slice(&v.to_be_bytes()),
        FkMode::Fixed { .. } => img[5..9].copy_from_slice(&v.to_be_bytes()),
    };
    let set_next = |mode: FkMode, img: &mut [u8], v: i32| match mode {
        FkMode::Var { .. } => img[10..14].copy_from_slice(&v.to_be_bytes()),
        FkMode::Fixed { .. } => img[9..13].copy_from_slice(&v.to_be_bytes()),
    };
    let get_next = |mode: FkMode, img: &[u8]| -> i32 {
        let at = match mode {
            FkMode::Var { .. } => 10,
            FkMode::Fixed { .. } => 9,
        };
        i32::from_be_bytes(img[at..at + 4].try_into().unwrap())
    };
    engine.view_epoch = engine.view_epoch.wrapping_add(1);
    let map_write_err = |error: W| -> i32 {
        match error {
            W::Full => illegal("field-key leaf full (split pending)"),
            W::Exists => illegal("field-key update pending (insert-only)"),
            W::TooLarge => illegal("field-key body too large for inline storage"),
            W::Indirect => illegal("field-key indirect body unsupported"),
            W::Unsupported => illegal("not a supported field-key table"),
            W::Corrupt => internal("corrupt field-key leaf"),
            W::NotFound => illegal("field-key delete of a missing key"),
        }
    };
    let mut txn = FieldkeyTxn {
        bm: Arc::clone(&engine.bm),
        images: std::collections::HashMap::new(),
        dirty: Vec::new(),
        loaded: Vec::new(),
        created: Vec::new(),
        chains: Vec::new(),
    };
    macro_rules! abort_err {
        ($code:expr) => {{
            txn.abort();
            return Err($code);
        }};
    }
    // Empty table: create the root leaf on first insert; delete is a no-op.
    if engine.root < 0 {
        let Some(body) = body else {
            return Ok((-1, false));
        };
        let (root_id, mut buf) = match txn.alloc_zeroed() {
            Ok(pair) => pair,
            Err(code) => return Err(code),
        };
        init_leaf_header(mode, &mut buf, engine.key_type);
        let inserted = match mode {
            FkMode::Var { .. } => {
                match super::super::fieldnode::insert_var_key(&mut buf, order, key, body) {
                    Err(W::TooLarge) => txn.create_chain(body).and_then(|chain_id| {
                        super::super::fieldnode::insert_var_key_indirect(&mut buf, order, key, chain_id)
                            .map_err(map_write_err)
                    }),
                    other => other.map_err(map_write_err),
                }
            }
            FkMode::Fixed {
                key_size,
                record_length,
            } => super::super::fieldnode::insert_fixed_key(
                &mut buf,
                key_size,
                record_length,
                order,
                key,
                body,
            )
            .map_err(map_write_err),
        };
        if let Err(code) = inserted {
            abort_err!(code);
        }
        txn.stage(root_id, buf);
        if let Err(code) = txn.commit() {
            return Err(code);
        }
        engine.root = root_id;
        return Ok((root_id, true));
    }
    // Descend to the target leaf, recording the parent chain. The descent
    // only borrows node images (see FieldkeyTxn::load); the landing leaf's
    // image is cloned once so the insert loop below can retry after a
    // split without holding a borrow across the txn.
    let mut path: Vec<(i32, usize)> = Vec::new();
    let mut id = engine.root;
    let mut leaf_img: Vec<u8>;
    let leaf_id;
    loop {
        let borrowed = match txn.load(id) {
            Ok(TxnImage::Borrowed(image)) => image,
            Err(code) => abort_err!(code),
        };
        match node_family(borrowed[0]) {
            Ok(NodeFamily::Interior) => {
                let interior = match super::super::fieldnode::FieldInterior::new(borrowed, shape) {
                    Ok(interior) => interior,
                    Err(code) => abort_err!(code),
                };
                let idx = match interior.find_child_floor(key, order) {
                    Ok(idx) => idx,
                    Err(code) => abort_err!(code),
                };
                let child = match interior.child(idx) {
                    Ok(child) => child,
                    Err(code) => abort_err!(code),
                };
                path.push((id, idx));
                id = child;
            }
            Ok(NodeFamily::LeafVarRec) | Ok(NodeFamily::LeafFixedRec) => {
                if borrowed[0] != leaf_type(mode) {
                    abort_err!(illegal("field-key leaf family mismatch (pending)"));
                }
                leaf_id = id;
                leaf_img = borrowed.clone();
                break;
            }
            _ => abort_err!(illegal("field-key write met an unsupported node family")),
        }
    }
    let leaf_first = |img: &[u8]| -> Option<Vec<u8>> {
        let leaf = super::super::fieldnode::FieldLeaf::new(img, shape, 0).ok()?;
        if leaf.key_count() == 0 {
            None
        } else {
            leaf.key(0).ok().map(|k| k.to_vec())
        }
    };
    let mut cur_root = engine.root;
    // Bodies above Java's inline ceiling live in a chained buffer (G7). Every
    // leaf of a table is the same size, so the decision is made once. The
    // chain itself is created lazily, on the first attempt that actually needs
    // it, and cached here: a split retry reuses the chain instead of leaking
    // one per attempt, and an update of a row that already owns a chain never
    // allocates a spare one (Java reuses the existing chain,
    // `VarKeyRecordNode.updateRecord:690-693`).
    let body_chained = matches!(mode, FkMode::Var { .. })
        && body.is_some_and(|body| {
            body.len() > super::super::fieldnode::var_leaf_inline_max(leaf_img.len(), key.len())
        });
    let mut chain_id: Option<i32> = None;
    let update_entry = |txn: &mut FieldkeyTxn,
                        img: &mut Vec<u8>,
                        body: &[u8],
                        slot: &mut Option<i32>|
     -> Result<(), i32> {
        use super::super::fieldnode::{
            delete_var_key, insert_var_key, update_fixed_key, update_var_key_inline,
            update_var_key_to_indirect, update_var_key_to_inline, var_leaf_entry_state,
            var_leaf_inline_max, VarLeafEntry,
        };
        match mode {
            FkMode::Fixed {
                key_size,
                record_length,
            } => update_fixed_key(img, key_size, record_length, order, key, body)
                .map_err(map_write_err),
            FkMode::Var { .. } => {
                let Some(state) = var_leaf_entry_state(img, order, key).map_err(map_write_err)?
                else {
                    return Err(illegal("field-key update: key vanished mid-write"));
                };
                let too_large = body.len() > var_leaf_inline_max(img.len(), key.len());
                match (state, too_large) {
                    (VarLeafEntry::Inline { .. }, false) => {
                        if update_var_key_inline(img, order, key, body).map_err(map_write_err)? {
                            return Ok(());
                        }
                        // Java `updateRecord:723-725`: the record cannot
                        // grow in place, so delete and reinsert it.
                        delete_var_key(img, order, key).map_err(map_write_err)?;
                        insert_var_key(img, order, key, body).map_err(map_write_err)
                    }
                    (VarLeafEntry::Inline { .. }, true) => {
                        let chain = ensure_chain(txn, slot, body)?;
                        update_var_key_to_indirect(img, order, key, chain).map_err(map_write_err)
                    }
                    (VarLeafEntry::Indirect { chain_id }, true) => {
                        // A spare chain exists only when an earlier attempt
                        // in this call created one; the row already owns a
                        // chain, so drop the spare and reuse the row's.
                        if let Some(spare) = slot.take() {
                            if spare != chain_id {
                                txn.release_chain(spare)?;
                            }
                        }
                        txn.rewrite_chain(chain_id, body)
                    }
                    (VarLeafEntry::Indirect { chain_id }, false) => {
                        if let Some(spare) = slot.take() {
                            if spare != chain_id {
                                txn.release_chain(spare)?;
                            }
                        }
                        if update_var_key_to_inline(img, order, key, body).map_err(map_write_err)? {
                            txn.release_chain(chain_id)
                        } else {
                            // Java reuses the chain when the inline copy
                            // cannot hold the body (`:690-693`).
                            txn.rewrite_chain(chain_id, body)
                        }
                    }
                }
            }
        }
    };
    match body {
        Some(body) => {
            let original_first = leaf_first(&leaf_img);
            let mut cur_leaf_id = leaf_id;
            let mut cur_img = leaf_img;
            loop {
                let attempt = match mode {
                    FkMode::Var { .. } => {
                        if body_chained {
                            let chain = match ensure_chain(&mut txn, &mut chain_id, body) {
                                Ok(chain) => chain,
                                Err(code) => abort_err!(code),
                            };
                            super::super::fieldnode::insert_var_key_indirect(
                                &mut cur_img,
                                order,
                                key,
                                chain,
                            )
                        } else {
                            super::super::fieldnode::insert_var_key(&mut cur_img, order, key, body)
                        }
                    }
                    FkMode::Fixed {
                        key_size,
                        record_length,
                    } => super::super::fieldnode::insert_fixed_key(
                        &mut cur_img,
                        key_size,
                        record_length,
                        order,
                        key,
                        body,
                    ),
                };
                match attempt {
                    Ok(()) => {
                        // cur_img may not yet be in txn.images (landing leaf was
                        // cloned out of it); stage touches clone once, retries
                        // reload the staged clone (same bytes).
                        txn.stage(cur_leaf_id, cur_img.clone());
                        if cur_leaf_id == leaf_id {
                            if let Some(new_first) = leaf_first(&cur_img) {
                                if original_first.as_deref() != Some(new_first.as_slice()) {
                                    let mut p = path.clone();
                                    while let Some((parent_id, child_idx)) = p.pop() {
                                        if child_idx != 0 {
                                            break;
                                        }
                                        let pimg = match txn.load(parent_id) {
                                            Ok(TxnImage::Borrowed(img)) => img,
                                            Err(code) => abort_err!(code),
                                        };
                                        let sep0 =
                                            super::super::fieldnode::FieldInterior::new(pimg, shape)
                                                .ok()
                                                .and_then(|d| d.key(0).ok().map(|k| k.to_vec()));
                                        if sep0.as_deref() == Some(new_first.as_slice()) {
                                            break;
                                        }
                                        let upd = match mode {
                                            FkMode::Var { pk_len, .. } => {
                                                super::super::fieldnode::update_var_interior_key(
                                                    pimg, pk_len, 0, &new_first,
                                                )
                                            }
                                            FkMode::Fixed { key_size, .. } => {
                                                if new_first.len() != key_size {
                                                    Err(W::Corrupt)
                                                } else {
                                                    let at = 5;
                                                    pimg[at..at + key_size]
                                                        .copy_from_slice(&new_first);
                                                    Ok(())
                                                }
                                            }
                                        };
                                        if let Err(error) = upd {
                                            abort_err!(map_write_err(error));
                                        }
                                        txn.stage_image(parent_id);
                                    }
                                }
                            }
                        }
                        if let Err(code) = txn.commit() {
                            return Err(code);
                        }
                        if cur_root != engine.root {
                            engine.root = cur_root;
                        }
                        return Ok((cur_root, true));
                    }
                    Err(W::Exists) => {
                        // Java `putRecord` updates an existing key in place
                        // (`VarKeyRecordNode.putRecord:299-311`): a same-key
                        // put is an update, not an error. The updated key does
                        // not move, so no separator above needs rewriting.
                        if let Err(code) = update_entry(&mut txn, &mut cur_img, body, &mut chain_id)
                        {
                            abort_err!(code);
                        }
                        txn.stage(cur_leaf_id, cur_img.clone());
                        if let Err(code) = txn.commit() {
                            return Err(code);
                        }
                        if cur_root != engine.root {
                            engine.root = cur_root;
                        }
                        return Ok((cur_root, false));
                    }
                    Err(W::Full) => {
                        // Split the leaf, link the right sibling, insert its
                        // separator upward, then retry into the correct half.
                        let old_next = get_next(mode, &cur_img);
                        let (right_id, mut right_img) = match txn.alloc_zeroed() {
                            Ok(pair) => pair,
                            Err(code) => abort_err!(code),
                        };
                        init_leaf_header(mode, &mut right_img, engine.key_type);
                        set_prev(mode, &mut right_img, cur_leaf_id);
                        set_next(mode, &mut right_img, old_next);
                        let split_result = match mode {
                            FkMode::Var { pk_len, .. } => super::super::fieldnode::split_var_leaf(
                                &mut cur_img,
                                &mut right_img,
                                pk_len,
                            ),
                            FkMode::Fixed {
                                key_size,
                                record_length,
                            } => super::super::fieldnode::split_fixed_leaf(
                                &mut cur_img,
                                &mut right_img,
                                key_size,
                                record_length,
                            ),
                        };
                        if let Err(error) = split_result {
                            abort_err!(map_write_err(error));
                        }
                        set_next(mode, &mut cur_img, right_id);
                        let right_first = match leaf_first(&right_img) {
                            Some(k) => k,
                            None => abort_err!(internal("split produced empty right leaf")),
                        };
                        txn.stage(cur_leaf_id, cur_img.clone());
                        txn.stage(right_id, right_img.clone());
                        if old_next >= 0 {
                            let sib = match txn.load(old_next) {
                                Ok(TxnImage::Borrowed(img)) => img,
                                Err(code) => abort_err!(code),
                            };
                            set_prev(mode, sib, right_id);
                            txn.stage_image(old_next);
                        }
                        // Insert the sibling separator upward.
                        let mut up_key = right_first.clone();
                        let mut up_id = right_id;
                        let mut up_path = path.clone();
                        let mut up_left_first = leaf_first(&cur_img);
                        loop {
                            if up_path.is_empty() {
                                let (new_root, mut root_img) = match txn.alloc_zeroed() {
                                    Ok(pair) => pair,
                                    Err(code) => abort_err!(code),
                                };
                                let left_first = match up_left_first.clone() {
                                    Some(k) => k,
                                    None => {
                                        abort_err!(internal("split left node has no first key"))
                                    }
                                };
                                let built = match mode {
                                    FkMode::Var { .. } => super::super::fieldnode::build_var_interior(
                                        &mut root_img,
                                        engine.key_type,
                                        &[(left_first, cur_leaf_id), (up_key.clone(), up_id)],
                                    ),
                                    FkMode::Fixed { key_size, .. } => {
                                        super::super::fieldnode::build_fixed_interior(
                                            &mut root_img,
                                            key_size,
                                            &[(left_first, cur_leaf_id), (up_key.clone(), up_id)],
                                        )
                                    }
                                };
                                if let Err(error) = built {
                                    abort_err!(map_write_err(error));
                                }
                                txn.stage(new_root, root_img);
                                cur_root = new_root;
                                break;
                            }
                            let (parent_id, _child_idx) = *up_path.last().unwrap();
                            let pimg = match txn.load(parent_id) {
                                Ok(TxnImage::Borrowed(img)) => img,
                                Err(code) => abort_err!(code),
                            };
                            let p_first = super::super::fieldnode::FieldInterior::new(pimg, shape)
                                .ok()
                                .and_then(|d| d.key(0).ok().map(|k| k.to_vec()));
                            let idx = match mode {
                                FkMode::Var { pk_len, signed } => {
                                    super::super::fieldnode::var_interior_lower_bound(
                                        pimg, pk_len, signed, &up_key,
                                    )
                                }
                                FkMode::Fixed { key_size, .. } => {
                                    super::super::fieldnode::fixed_interior_lower_bound(
                                        pimg, key_size, order, &up_key,
                                    )
                                }
                            };
                            let idx = match idx {
                                Ok(idx) => idx,
                                Err(error) => abort_err!(map_write_err(error)),
                            };
                            let inserted = match mode {
                                FkMode::Var { pk_len, .. } => {
                                    super::super::fieldnode::insert_var_interior_entry(
                                        pimg, pk_len, idx, &up_key, up_id,
                                    )
                                }
                                FkMode::Fixed { key_size, .. } => {
                                    super::super::fieldnode::insert_fixed_interior_entry(
                                        pimg, key_size, idx, &up_key, up_id,
                                    )
                                }
                            };
                            match inserted {
                                Ok(()) => {
                                    txn.stage_image(parent_id);
                                    break;
                                }
                                Err(W::Full) => {
                                    // End the parent borrow before allocating:
                                    // the split path is rare, so fall back to an
                                    // owned clone of the parent image here.
                                    let mut parent_owned = pimg.clone();
                                    let (sib_id, mut sib_img) = match txn.alloc_zeroed() {
                                        Ok(pair) => pair,
                                        Err(code) => abort_err!(code),
                                    };
                                    init_interior_header(mode, &mut sib_img, engine.key_type);
                                    // The parent is split in its staged image; what
                                    // the entry failed to insert is unchanged.
                                    let split_result = match mode {
                                        FkMode::Var { pk_len, .. } => {
                                            super::super::fieldnode::split_var_interior(
                                                &mut parent_owned,
                                                &mut sib_img,
                                                pk_len,
                                            )
                                        }
                                        FkMode::Fixed { key_size, .. } => {
                                            super::super::fieldnode::split_fixed_interior(
                                                &mut parent_owned,
                                                &mut sib_img,
                                                key_size,
                                            )
                                        }
                                    };
                                    if let Err(error) = split_result {
                                        abort_err!(map_write_err(error));
                                    }
                                    let sib_first =
                                        super::super::fieldnode::FieldInterior::new(&sib_img, shape)
                                            .ok()
                                            .and_then(|d| d.key(0).ok().map(|k| k.to_vec()));
                                    let sib_first = match sib_first {
                                        Some(k) => k,
                                        None => abort_err!(internal(
                                            "split produced empty right interior",
                                        )),
                                    };
                                    let (pk_len, pk_signed) = pk_of(mode);
                                    let cmp = match mode {
                                        FkMode::Var { .. } => {
                                            compare_var_keys(&up_key, &sib_first, pk_len, pk_signed)
                                        }
                                        FkMode::Fixed { .. } => crate::db::table::compare_keys(
                                            &up_key, &sib_first, order,
                                        ),
                                    };
                                    if cmp == core::cmp::Ordering::Equal {
                                        abort_err!(map_write_err(W::Exists));
                                    }
                                    // Stage the split parent (owned clone taken
                                    // above) in place of the staged image.
                                    txn.stage(parent_id, parent_owned);
                                    txn.stage(sib_id, sib_img);
                                    let host_id = if cmp == core::cmp::Ordering::Less {
                                        parent_id
                                    } else {
                                        sib_id
                                    };
                                    // One clone back out of the split path: the
                                    // host image is then mutated and staged.
                                    let mut host_img =
                                        txn.images.get(&host_id).cloned().unwrap_or_default();
                                    let hidx = match mode {
                                        FkMode::Var { pk_len, signed } => {
                                            super::super::fieldnode::var_interior_lower_bound(
                                                &host_img, pk_len, signed, &up_key,
                                            )
                                        }
                                        FkMode::Fixed { key_size, .. } => {
                                            super::super::fieldnode::fixed_interior_lower_bound(
                                                &host_img, key_size, order, &up_key,
                                            )
                                        }
                                    };
                                    let hidx = match hidx {
                                        Ok(i) => i,
                                        Err(error) => abort_err!(map_write_err(error)),
                                    };
                                    let host_inserted = match mode {
                                        FkMode::Var { pk_len, .. } => {
                                            super::super::fieldnode::insert_var_interior_entry(
                                                &mut host_img,
                                                pk_len,
                                                hidx,
                                                &up_key,
                                                up_id,
                                            )
                                        }
                                        FkMode::Fixed { key_size, .. } => {
                                            super::super::fieldnode::insert_fixed_interior_entry(
                                                &mut host_img,
                                                key_size,
                                                hidx,
                                                &up_key,
                                                up_id,
                                            )
                                        }
                                    };
                                    if let Err(error) = host_inserted {
                                        abort_err!(map_write_err(error));
                                    }
                                    txn.stage(host_id, host_img);
                                    up_path.pop();
                                    up_left_first = p_first;
                                    up_key = sib_first;
                                    up_id = sib_id;
                                    continue;
                                }
                                Err(error) => abort_err!(map_write_err(error)),
                            }
                        }
                        // Retry the insert into the correct half.
                        let (pk_len, pk_signed) = pk_of(mode);
                        let cmp = match mode {
                            FkMode::Var { .. } => {
                                compare_var_keys(key, &right_first, pk_len, pk_signed)
                            }
                            FkMode::Fixed { .. } => {
                                crate::db::table::compare_keys(key, &right_first, order)
                            }
                        };
                        match cmp {
                            core::cmp::Ordering::Less => {
                                cur_img = txn.images.get(&cur_leaf_id).cloned().unwrap_or_default();
                            }
                            core::cmp::Ordering::Equal => {
                                abort_err!(map_write_err(W::Exists))
                            }
                            core::cmp::Ordering::Greater => {
                                cur_leaf_id = right_id;
                                cur_img = txn.images.get(&right_id).cloned().unwrap_or_default();
                            }
                        }
                        continue;
                    }
                    Err(error) => abort_err!(map_write_err(error)),
                }
            }
        }
        None => {
            // Delete: single-leaf scope. Emptying a non-root leaf would
            // need parent entry removal (deleteEntry) -- next batch.
            let original_first = leaf_first(&leaf_img);
            // An indirect row owns a chained buffer; release it once the leaf
            // entry is gone, so delete and chained writes stay symmetric.
            let indirect_chain = match mode {
                FkMode::Var { .. } => {
                    match super::super::fieldnode::var_leaf_chain_id(&leaf_img, order, key) {
                        Ok(chain) => chain,
                        Err(error) => abort_err!(map_write_err(error)),
                    }
                }
                FkMode::Fixed { .. } => None,
            };
            let deleted = match mode {
                FkMode::Var { .. } => super::super::fieldnode::delete_var_key(&mut leaf_img, order, key),
                FkMode::Fixed {
                    key_size,
                    record_length,
                } => super::super::fieldnode::delete_fixed_key(
                    &mut leaf_img,
                    key_size,
                    record_length,
                    order,
                    key,
                ),
            };
            match deleted {
                Ok(()) => {
                    if let Some(chain) = indirect_chain {
                        if let Err(code) = txn.release_chain(chain) {
                            abort_err!(code);
                        }
                    }
                    let remaining = super::super::fieldnode::FieldLeaf::new(&leaf_img, shape, 0)
                        .map(|l| l.key_count())
                        .unwrap_or(0);
                    if remaining == 0 && !path.is_empty() {
                        abort_err!(illegal("field-key leaf removal pending"));
                    }
                    txn.stage(leaf_id, leaf_img.clone());
                    if remaining == 0 {
                        if let Err(code) = txn.commit() {
                            return Err(code);
                        }
                        engine.root = -1;
                        return Ok((-1, true));
                    }
                    if let Some(new_first) = leaf_first(&leaf_img) {
                        if original_first.as_deref() != Some(new_first.as_slice()) {
                            let mut p = path.clone();
                            while let Some((parent_id, child_idx)) = p.pop() {
                                if child_idx != 0 {
                                    break;
                                }
                                let pimg = match txn.load(parent_id) {
                                    Ok(TxnImage::Borrowed(img)) => img,
                                    Err(code) => abort_err!(code),
                                };
                                let sep0 = super::super::fieldnode::FieldInterior::new(pimg, shape)
                                    .ok()
                                    .and_then(|d| d.key(0).ok().map(|k| k.to_vec()));
                                if sep0.as_deref() == Some(new_first.as_slice()) {
                                    break;
                                }
                                let upd = match mode {
                                    FkMode::Var { pk_len, .. } => {
                                        super::super::fieldnode::update_var_interior_key(
                                            pimg, pk_len, 0, &new_first,
                                        )
                                    }
                                    FkMode::Fixed { key_size, .. } => {
                                        if new_first.len() != key_size {
                                            Err(W::Corrupt)
                                        } else {
                                            pimg[5..5 + key_size].copy_from_slice(&new_first);
                                            Ok(())
                                        }
                                    }
                                };
                                if let Err(error) = upd {
                                    abort_err!(map_write_err(error));
                                }
                                txn.stage_image(parent_id);
                            }
                        }
                    }
                    if let Err(code) = txn.commit() {
                        return Err(code);
                    }
                    Ok((engine.root, true))
                }
                Err(W::NotFound) => {
                    txn.abort();
                    Ok((engine.root, false))
                }
                Err(error) => abort_err!(map_write_err(error)),
            }
        }
    }
}

pub(crate) fn put_body_observed_in(
    engine: &mut Engine,
    key: i64,
    body: &[u8],
    observer: &mut dyn FnMut(Option<&[u8]>) -> Result<(), i32>,
) -> Result<(i32, bool), i32> {
    // Any write invalidates every outstanding zero-copy view, including views
    // created through a session. Bumping on entry is conservative: a failed put
    // leaves the tree unchanged but may still have touched a page.
    engine.view_epoch = engine.view_epoch.wrapping_add(1);
    {
        if engine.fixed_length.is_none() {
            return put_variable_body(engine, key, body, observer);
        }
        let length = record_length(engine)?;
        if body.len() != length {
            return Err(internal("record body does not match fixed record length"));
        }
        let root = engine.root;
        let result = with_node_cache(engine, false, |cache| {
            if root < 0 {
                observer(None)?;
                let leaf = cache.create(2, -1, -1)?;
                leaf.as_fixed_leaf(length).unwrap().insert(0, key, body);
                leaf.write(cache, true)?;
                return Ok((leaf.buffer_id(), true));
            }

            // Descend without pins; retain only the route for separator changes
            // and bottom-up split propagation. `path` doubles as the cycle
            // guard: a descent can only revisit an ancestor.
            let mut id = root;
            let mut path = Vec::with_capacity(8);
            loop {
                if path.iter().any(|(parent, _)| *parent == id) {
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
                let leaf = node;
                let mut leaf = leaf
                    .as_fixed_leaf(length)
                    .ok_or_else(|| internal("invalid fixed leaf or record length"))?;
                let index = leaf.key_index(key);
                if index >= 0 {
                    // Borrow the old body instead of copying it: the observer is
                    // a no-op for a plain put, and the borrow ends before the
                    // record is rewritten.
                    {
                        let old = leaf.body_slice(index as usize);
                        observer(Some(&old))?;
                    }
                    leaf.update(index as usize, body);
                    leaf.node.write(cache, true)?;
                    return Ok((root, false));
                }
                let index = -(index + 1) as usize;
                observer(None)?;
                if leaf.insert_space(index).is_some() {
                    leaf.insert(index, key, body);
                    leaf.node.write(cache, true)?;
                    if index == 0 {
                        change_minimum(cache, &path, key)?;
                    }
                    return Ok((root, true));
                }

                let leaf_id = leaf.node.buffer_id();
                if index == leaf.key_count() {
                    // Java's special case: append a one-record right leaf.
                    let old_next = leaf.next_leaf();
                    let right = cache.create(2, leaf_id, old_next)?;
                    right.as_fixed_leaf(length).unwrap().insert(0, key, body);
                    leaf.set_links(leaf.previous_leaf(), right.buffer_id());
                    leaf.node.write(cache, true)?;
                    if old_next >= 0 {
                        let sibling = cache.get(old_next)?;
                        let mut sibling_leaf = sibling.as_fixed_leaf(length).ok_or_else(|| {
                            internal("invalid next leaf during leaf split or append")
                        })?;
                        let next = sibling_leaf.next_leaf();
                        sibling_leaf.set_links(right.buffer_id(), next);
                        sibling.write(cache, true)?;
                    }
                    let root = if path.is_empty() {
                        new_root(cache, leaf.key(0), leaf_id, key, right.buffer_id())?
                    } else {
                        append_child(cache, &mut path.clone(), root, key, right.buffer_id())?
                    };
                    right.write(cache, true)?;
                    return Ok((root, true));
                }

                // Java LongKeyRecordNode.split, then FixedRecNode.splitData.
                let old_next = leaf.next_leaf();
                let right = cache.create(2, leaf_id, old_next)?;
                leaf.set_links(leaf.previous_leaf(), right.buffer_id());
                leaf.node.write(cache, true)?;
                if old_next >= 0 {
                    let sibling = cache.get(old_next)?;
                    let mut sibling_leaf = sibling
                        .as_fixed_leaf(length)
                        .ok_or_else(|| internal("invalid next leaf during leaf split or append"))?;
                    let next = sibling_leaf.next_leaf();
                    sibling_leaf.set_links(right.buffer_id(), next);
                    sibling.write(cache, true)?;
                }
                let mut right_leaf = right.as_fixed_leaf(length).unwrap();
                leaf.split_data(&mut right_leaf);
                right.write(cache, true)?;
                let right_key = right_leaf.key(0);
                let root = if path.is_empty() {
                    new_root(cache, leaf.key(0), leaf_id, right_key, right.buffer_id())?
                } else {
                    append_child(cache, &mut path.clone(), root, right_key, right.buffer_id())?
                };
                // Complete insertion in the leaf selected by the new separator.
                let leaf_id = if key < right_key {
                    leaf_id
                } else {
                    right.buffer_id()
                };
                let target = cache.get(leaf_id)?;
                let mut target = target
                    .as_fixed_leaf(length)
                    .ok_or_else(|| internal("invalid split leaf"))?;
                let index = -(target.key_index(key) + 1) as usize;
                target.insert(index, key, body);
                target.node.write(cache, true)?;
                if index == 0 {
                    if path.is_empty() {
                        let root_node = cache.get(root)?;
                        let mut root_interior = root_node.as_interior().unwrap();
                        root_interior.set_key(0, key);
                        root_node.write(cache, true)?;
                    } else if root != path[0].0 {
                        // The split raised a new root, so the captured path
                        // still tops out at the old root.
                        change_minimum_from_root(cache, root, key)?;
                    } else {
                        change_minimum(cache, &path, key)?;
                    }
                }
                return Ok((root, true));
            }
        });
        // `with_node_cache` has flushed successfully; only now publish the root.
        let (root, inserted) = result?;
        engine.root = root;
        Ok((root, inserted))
    }
}

pub(crate) fn put_variable_body(
    engine: &mut Engine,
    key: i64,
    body: &[u8],
    observer: &mut dyn FnMut(Option<&[u8]>) -> Result<(), i32>,
) -> Result<(i32, bool), i32> {
    let root = engine.root;
    let result = with_node_cache(engine, false, |cache| {
        if root < 0 {
            observer(None)?;
            let leaf = cache.create(1, -1, -1)?;
            let mut leaf = leaf.as_var_leaf(cache).unwrap();
            if !leaf.insert(0, key, body)? {
                return Err(internal("record does not fit in an empty variable leaf"));
            }
            leaf.node.write(cache, true)?;
            return Ok((leaf.node.buffer_id(), true));
        }

        // Java `VarRecNode.updateRecord` (`db/VarRecNode.java:326-330`) cannot
        // grow a record in place: it removes the record (`table = null`),
        // descends from the root that removal returned, and re-adds it (`table
        // = null`). Removal can unlink a leaf, merge leaves or collapse the
        // root, so the insert is a fresh descent, and that descent decides
        // which leaf splits. `root` tracks the root it returns; the loop below
        // re-descends after the removal instead of reusing this leaf.
        let mut root = root;
        let mut id = root;
        let mut path = Vec::with_capacity(8);
        let mut inserted = true;
        // The re-add after a failed update runs with `table = null` in Java
        // and therefore sends no observer notification.
        let mut notify_insert = true;
        loop {
            if path.iter().any(|(parent, _)| *parent == id) {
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
            if index >= 0 {
                let old = leaf.body(index as usize)?;
                observer(Some(&old))?;
                if leaf.update(index as usize, body)? {
                    leaf.node.write(cache, true)?;
                    return Ok((root, false));
                }
                // Java `VarRecNode.updateRecord` (`db/VarRecNode.java:326-330`):
                // the record does not fit in place, so delete it (no table
                // notification) and re-add it to the leaf that holds the key
                // after the removal, descending from the root the removal
                // returned. Removal can unlink or merge leaves and move the
                // root, so this is a second descent, not a retry in this leaf.
                drop(leaf);
                let (after_delete, deleted) = delete_variable_in_cache(cache, root, key)?;
                if !deleted {
                    return Err(internal("updated variable record is missing"));
                }
                root = after_delete;
                inserted = false;
                notify_insert = false;
                if root < 0 {
                    // The removal emptied the tree. Java would descend a null
                    // root here; start a fresh leaf for the re-added record.
                    let leaf = cache.create(1, -1, -1)?;
                    let mut leaf = leaf.as_var_leaf(cache).unwrap();
                    if !leaf.insert(0, key, body)? {
                        return Err(internal("record does not fit in an empty variable leaf"));
                    }
                    leaf.node.write(cache, true)?;
                    return Ok((leaf.node.buffer_id(), false));
                }
                id = root;
                path.clear();
                continue;
            }
            let mut index = -(index + 1) as usize;
            if notify_insert {
                observer(None)?;
            }
            if leaf.insert(index, key, body)? {
                leaf.node.write(cache, true)?;
                if index == 0 {
                    change_minimum(cache, &path, key)?;
                }
                return Ok((root, inserted));
            }

            let leaf_id = leaf.node.buffer_id();
            if index == leaf.key_count() {
                let old_next = leaf.next_leaf();
                let right = cache.create(1, leaf_id, old_next)?;
                let mut right_leaf = right.as_var_leaf(cache).unwrap();
                if !right_leaf.insert(0, key, body)? {
                    return Err(internal("record does not fit in an empty variable leaf"));
                }
                leaf.set_links(leaf.previous_leaf(), right.buffer_id());
                leaf.node.write(cache, true)?;
                if old_next >= 0 {
                    let sibling = cache.get(old_next)?;
                    let mut sibling = sibling
                        .as_var_leaf(cache)
                        .ok_or_else(|| internal("invalid next variable leaf"))?;
                    sibling.set_links(right.buffer_id(), sibling.next_leaf());
                    sibling.node.write(cache, true)?;
                }
                let root = if path.is_empty() {
                    new_root(cache, leaf.key(0), leaf_id, key, right.buffer_id())?
                } else {
                    append_child(cache, &mut path.clone(), root, key, right.buffer_id())?
                };
                right.write(cache, true)?;
                return Ok((root, inserted));
            }

            let old_next = leaf.next_leaf();
            let right = cache.create(1, leaf_id, old_next)?;
            leaf.set_links(leaf.previous_leaf(), right.buffer_id());
            leaf.node.write(cache, true)?;
            if old_next >= 0 {
                let sibling = cache.get(old_next)?;
                let mut sibling = sibling
                    .as_var_leaf(cache)
                    .ok_or_else(|| internal("invalid next variable leaf"))?;
                sibling.set_links(right.buffer_id(), sibling.next_leaf());
                sibling.node.write(cache, true)?;
            }
            let mut right_leaf = right.as_var_leaf(cache).unwrap();
            leaf.split(&mut right_leaf)?;
            right.write(cache, true)?;
            let right_key = right_leaf.key(0);
            root = if path.is_empty() {
                new_root(cache, leaf.key(0), leaf_id, right_key, right.buffer_id())?
            } else {
                append_child(cache, &mut path.clone(), root, right_key, right.buffer_id())?
            };
            let target_id = if key < right_key {
                leaf_id
            } else {
                right.buffer_id()
            };
            index = if key < right_key {
                index
            } else {
                -(right_leaf.key_index(key) + 1) as usize
            };
            let inserted_after_split = {
                let target = cache.get(target_id)?;
                let mut target = target
                    .as_var_leaf(cache)
                    .ok_or_else(|| internal("invalid split variable leaf"))?;
                if target.insert(index, key, body)? {
                    target.node.write(cache, true)?;
                    true
                } else {
                    false
                }
            };
            if !inserted_after_split {
                // Java `LongKeyRecordNode.putRecord` (`db/LongKeyRecordNode.java:354`)
                // recurses on the leaf `split().getLeafNode(key)` returns. A
                // payload-midpoint split can leave the target leaf too full for
                // the incoming record (many zero-length records can land on one
                // side), so that leaf splits again. Re-descend from the root the
                // split produced and let the append/split branches run on the
                // new target leaf; the observer was already notified above.
                notify_insert = false;
                id = root;
                path.clear();
                continue;
            }
            if index == 0 {
                if path.is_empty() {
                    let root_node = cache.get(root)?;
                    let mut root_interior = root_node.as_interior().unwrap();
                    root_interior.set_key(0, key);
                    root_node.write(cache, true)?;
                } else if root != path[0].0 {
                    // The split raised a new root, so the captured path still
                    // tops out at the old root.
                    change_minimum_from_root(cache, root, key)?;
                } else {
                    change_minimum(cache, &path, key)?;
                }
            }
            return Ok((root, inserted));
        }
    });
    let (root, inserted) = result?;
    engine.root = root;
    Ok((root, inserted))
}
