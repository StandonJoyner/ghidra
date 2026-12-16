use super::*;

fn run_chain_op(bm: u64, op: &ChainOp, out: &mut Vec<i32>) -> i32 {
    match op {
        ChainOp::Create { size, fill } => {
            let mut id = -1i32;
            let rc = unsafe { gn_chained_create(bm, *size as i32, &mut id) };
            if rc != GN_OK {
                return rc;
            }
            if *fill != 0 {
                // `adapter.createBuffer(size, initialValue)` pre-fills the
                // chain; write it in page-sized runs instead of allocating the
                // whole segment twice.
                const CHUNK: i64 = 64 * 1024;
                let chunk = vec![*fill; CHUNK as usize];
                let mut written = 0i64;
                while written < *size {
                    let take = std::cmp::min(CHUNK, *size - written);
                    let rc = unsafe {
                        gn_chained_put(bm, id, written as i32, chunk.as_ptr(), take as i32)
                    };
                    if rc != GN_OK {
                        return rc;
                    }
                    written += take;
                }
            }
            out.push(id);
            GN_OK
        }
        ChainOp::Split { chain, offset } => {
            let opened = unsafe { gn_chained_open(bm, *chain) } == GN_OK;
            let mut tail = -1i32;
            let rc = unsafe { gn_chained_split(bm, *chain, *offset, &mut tail) };
            if opened {
                unsafe { gn_chained_close(bm, *chain) };
            }
            if rc != GN_OK {
                return rc;
            }
            out.push(tail);
            GN_OK
        }
        ChainOp::Append { dst, src } => {
            let opened = unsafe { gn_chained_open(bm, *dst) } == GN_OK;
            let rc = unsafe { gn_chained_append(bm, *dst, *src) };
            if opened {
                unsafe { gn_chained_close(bm, *dst) };
            }
            rc
        }
    }
}

/// Commit a plan (design §7.1): verify, run the chain operations, write the
/// rows, delete the rows, rebuild/drop the mirror images, free the chains the
/// structure dropped.
///
/// `out_new_block` receives the key of the block a split created and `-1` for
/// every operation that creates no block. The plan stays registered after a
/// successful commit so the result arrays the caller is pointing at stay valid;
/// `abort` releases it. A second commit is refused with `-1`.
#[no_mangle]
pub extern "C" fn gn_mem_struct_commit(bm: u64, plan: u64, out_new_block: *mut i32) -> i32 {
    ffi_body(|| {
        if out_new_block.is_null() {
            return mem_illegal("null new-block pointer");
        }
        let mut registry = PLANS.lock().unwrap_or_else(|poison| poison.into_inner());
        let plan = match registry.get_mut(&plan) {
            Some(plan) => plan,
            None => return unknown_plan(),
        };
        if plan.bm != bm {
            return mem_illegal("structure plan belongs to another buffer manager");
        }
        if plan.committed {
            set_err("structure plan is already committed", -1);
            return -1;
        }
        // The rows the plan was built from must still be current.
        for (table, key, body) in &plan.snapshots {
            match read_body(*table, *key) {
                Ok(Some(current)) if current == *body => {}
                Ok(_) => return plan_drift(),
                Err(code) => return code,
            }
        }
        let mut results = Vec::with_capacity(plan.chain_ops.len());
        for op in &plan.chain_ops {
            let rc = run_chain_op(bm, op, &mut results);
            if rc != GN_OK {
                return rc;
            }
        }
        plan.chain_results = results;
        for sub in &mut plan.subs {
            if let Some(slot) = sub.chain_slot {
                if let Some(id) = plan.chain_results.get(slot) {
                    sub.row.data1 = *id;
                }
            }
        }
        let block_keys = plan.block_keys.clone();
        let sub_keys = plan.sub_keys.clone();

        for index in plan.block_writes.clone() {
            let block = &plan.blocks[index];
            let key = match resolve_key(block.key, &block_keys) {
                Some(key) => key,
                None => return mem_illegal("plan lost its fresh block key"),
            };
            let body = match encode_block(block) {
                Ok(body) => body,
                Err(code) => return code,
            };
            let rc = put_body(plan.blocks_table, key, &body);
            if rc != GN_OK {
                return rc;
            }
        }
        for index in plan.sub_writes.clone() {
            let sub = &plan.subs[index];
            let key = match resolve_key(sub.key, &sub_keys) {
                Some(key) => key,
                None => return mem_illegal("plan lost its fresh sub key"),
            };
            let mut row = sub.row;
            if let ParentRef::Fresh(fresh) = sub.parent {
                match block_keys.get(fresh as usize) {
                    Some(parent) => row.parent_id = *parent,
                    None => return mem_illegal("plan lost the fresh parent key"),
                }
            }
            let body = match encode_sub(&row) {
                Ok(body) => body,
                Err(code) => return code,
            };
            let rc = put_body(plan.subs_table, key, &body);
            if rc != GN_OK {
                return rc;
            }
        }
        for (key, _) in plan.sub_deletes.clone() {
            let rc = delete_body(plan.subs_table, key);
            if rc != GN_OK {
                return rc;
            }
        }
        for (key, _) in plan.block_deletes.clone() {
            let rc = delete_body(plan.blocks_table, key);
            if rc != GN_OK {
                return rc;
            }
        }

        // U7: resolve the memory events' ids and addresses now, while the
        // caller's address facts are still there — the mirror swap below
        // drops them with the replaced images. Publishing still waits for the
        // very end of the commit, so a failure below emits nothing.
        let mem_events = resolve_mem_events(bm, &plan, &block_keys);

        for (target, action) in plan.image_targets.clone() {
            let id = match block_id_of(target, &block_keys) {
                Some(id) => match i32::try_from(id) {
                    Ok(value) => value,
                    Err(_) => return mem_illegal("block key does not fit the i32 block id"),
                },
                None => return mem_illegal("plan lost the fresh block id for its image"),
            };
            match action {
                GN_MEM_STRUCT_MIRROR_RELOAD => {
                    let subs = image_subs(plan, target);
                    let rc =
                        unsafe { ffi_mem::gn_mem_reload(bm, id, subs.as_ptr(), subs.len() as i32) };
                    if rc != GN_OK {
                        return rc;
                    }
                }
                GN_MEM_STRUCT_MIRROR_DETACH => {
                    let rc = unsafe { ffi_mem::gn_mem_detach(bm, id) };
                    if rc != GN_OK {
                        return rc;
                    }
                }
                _ => {}
            }
        }
        // Only after the images released their owner references: a chain the
        // structure dropped may still have been held by the replaced image.
        let mut freed = BTreeSet::new();
        for id in plan.free_chains.clone() {
            if !freed.insert(id) {
                continue;
            }
            if unsafe { gn_chained_open(bm, id) } == GN_OK {
                let rc = unsafe { gn_chained_delete(bm, id) };
                if rc != GN_OK {
                    return rc;
                }
            }
            unsafe { gn_chained_close(bm, id) };
        }
        // U7 (A14/A15): every row write, image swap and chain free above has
        // succeeded, so the memory-domain events can name the committed ids and
        // addresses (design §4.4). Publishing last also means a commit that
        // fails anywhere above emits nothing.
        publish_mem_events(bm, &mem_events);
        plan.committed = true;
        let new_block = match plan.new_block_fresh {
            Some(index) => block_keys
                .get(index as usize)
                .map(|key| *key as i32)
                .unwrap_or(GN_MEM_STRUCT_NEW_BLOCK),
            None => GN_MEM_STRUCT_NEW_BLOCK,
        };
        unsafe { *out_new_block = new_block };
        GN_OK
    })
}

/// Drop a plan without writing anything. Aborting an unknown or already
/// aborted plan is `-1`; aborting a committed plan simply releases its arrays.
#[no_mangle]
pub extern "C" fn gn_mem_struct_abort(bm: u64, plan: u64) -> i32 {
    ffi_body(|| {
        let mut registry = PLANS.lock().unwrap_or_else(|poison| poison.into_inner());
        let known = registry.get(&plan).map(|entry| entry.bm);
        match known {
            Some(owner) if owner == bm => {
                registry.remove(&plan);
                GN_OK
            }
            Some(_) => mem_illegal("structure plan belongs to another buffer manager"),
            None => unknown_plan(),
        }
    })
}
