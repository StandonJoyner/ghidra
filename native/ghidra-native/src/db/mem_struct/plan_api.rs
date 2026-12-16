use super::*;

pub(crate) fn check_coverage(block_id: i64, length: i64, subs: &[(i64, GnMemSubRowV3)]) -> Result<(), i32> {
    if subs.is_empty() {
        return Err(bad_row(&format!(
            "block {} has no sub-block rows for its {} byte(s)",
            block_id, length
        )));
    }
    let mut end = 0i64;
    for (index, (_, row)) in subs.iter().enumerate() {
        if row.length <= 0 {
            return Err(bad_row(&format!(
                "block {} sub-block {} has non-positive length {}",
                block_id, index, row.length
            )));
        }
        if index == 0 {
            if row.start_offset != 0 {
                return Err(bad_row(&format!(
                    "block {} first sub-block starts at offset {} instead of 0",
                    block_id, row.start_offset
                )));
            }
        } else if row.start_offset != end {
            return Err(bad_row(&format!(
                "block {} sub-block rows do not tile the block: offset {} follows end {}",
                block_id, row.start_offset, end
            )));
        }
        end = match row.start_offset.checked_add(row.length) {
            Some(value) => value,
            None => {
                return Err(bad_row(&format!(
                    "block {} sub-block {} overflows the i64 offset space",
                    block_id, index
                )))
            }
        };
    }
    if end != length {
        return Err(bad_row(&format!(
            "block {} sub-block rows cover {} byte(s) but the row says {}",
            block_id, end, length
        )));
    }
    Ok(())
}

/* ------------------------------------------------------------------ *
 * Plan / commit / abort
 * ------------------------------------------------------------------ */

/// Plan one structure operation (design §4.2).
///
/// The request is validated against the tables, never against the caller's row
/// payload: the sub rows are read back from `subs_table` and must tile the
/// block row. A refusal writes `needed_keys` and leaves `out.plan` untouched,
/// so a two-phase caller can retry with exactly the key pool the plan needs.
#[no_mangle]
pub extern "C" fn gn_mem_struct_plan(
    bm: u64,
    request: *const GnMemStructPlanRequest,
    out: *mut GnMemStructResult,
) -> i32 {
    ffi_body(|| {
        if out.is_null() {
            return mem_illegal("null structure result pointer");
        }
        if request.is_null() {
            return mem_illegal("null structure plan request");
        }
        let request = unsafe { &*request };
        let mut plan = match Plan::new(bm, request) {
            Ok(plan) => plan,
            Err(code) => return code,
        };
        let rc = match request.op.kind {
            GN_MEM_STRUCT_SPLIT => plan.split(&request.op),
            GN_MEM_STRUCT_JOIN => plan.join(&request.op),
            GN_MEM_STRUCT_TO_INITIALIZED => plan.to_initialized(&request.op),
            GN_MEM_STRUCT_TO_UNINITIALIZED => plan.to_uninitialized(&request.op),
            GN_MEM_STRUCT_REMOVE => plan.remove(&request.op),
            other => mem_illegal(&format!(
                "unknown structure operation {} (expected 1..=5)",
                other
            )),
        };
        if rc != GN_OK {
            return rc;
        }
        let needed = plan.needed_keys();
        let missing_block = (plan.block_fresh_used as usize).saturating_sub(plan.block_keys.len());
        let missing_sub = (plan.sub_fresh_used as usize).saturating_sub(plan.sub_keys.len());
        if missing_block > 0 || missing_sub > 0 {
            set_err(
                &format!(
                    "structure plan needs {} key(s) (missing {} block-table and {} sub-table \
                     key(s)); the caller supplied {} and {}",
                    needed,
                    missing_block,
                    missing_sub,
                    plan.block_keys.len(),
                    plan.sub_keys.len()
                ),
                GN_E_BUFFER_TOO_SMALL,
            );
            unsafe { (*out).needed_keys = needed };
            return GN_E_BUFFER_TOO_SMALL;
        }
        let handle = NEXT_PLAN.fetch_add(1, AtomicOrdering::Relaxed);
        let result = GnMemStructResult {
            plan: handle,
            mutations: plan.mutations.as_ptr(),
            events: plan.events.as_ptr(),
            mutation_count: plan.mutations.len() as u32,
            event_count: plan.events.len() as u32,
            mirror_action: plan.mirror_action,
            rebuild: plan.rebuild,
            state: 0,
            _pad: [0; 5],
            new_block_id: GN_MEM_STRUCT_NEW_BLOCK,
            needed_keys: needed,
        };
        let mut registry = PLANS.lock().unwrap_or_else(|poison| poison.into_inner());
        registry.insert(handle, plan);
        drop(registry);
        unsafe { *out = result };
        GN_OK
    })
}
