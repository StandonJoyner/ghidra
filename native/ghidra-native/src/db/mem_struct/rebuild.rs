use super::*;

/// Rebuild every block image from the two tables (`MemoryMapDB.initializeBlocks`).
///
/// The sub rows are grouped by `parent_id`, sorted by `start_offset` and
/// validated as a tiling; a block whose rows do not tile is refused whole
/// (`-14`) after the blocks processed before it were already rebuilt, which is
/// the same partial state Java's `initializeBlocks` starts from. Images whose
/// block row is gone are detached, so the mirror never keeps a block the tables
/// no longer have. `out_blocks` reports the number of block rows read.
#[no_mangle]
pub extern "C" fn gn_mem_rebuild_from_tables(
    bm: u64,
    blocks_table: u64,
    subs_table: u64,
    out_blocks: *mut i32,
) -> i32 {
    ffi_body(|| {
        if out_blocks.is_null() {
            return mem_illegal("null rebuilt-block count pointer");
        }
        let mut subs_by_parent: std::collections::HashMap<i64, Vec<(i64, GnMemSubRowV3)>> =
            std::collections::HashMap::new();
        for (key, body) in match scan_table(subs_table) {
            Ok(records) => records,
            Err(code) => return code,
        } {
            let row = match decode_sub(&body) {
                Ok(row) => row,
                Err(code) => return code,
            };
            subs_by_parent
                .entry(row.parent_id)
                .or_default()
                .push((key, row));
        }
        let blocks = match scan_table(blocks_table) {
            Ok(records) => records,
            Err(code) => return code,
        };
        let mut present = BTreeSet::new();
        for (key, body) in &blocks {
            let row = match decode_block(body) {
                Ok(row) => row,
                Err(code) => return code,
            };
            let mut subs = subs_by_parent.remove(key).unwrap_or_default();
            subs.sort_by_key(|(_, sub)| sub.start_offset);
            if let Err(code) = check_coverage(*key, row.length, &subs) {
                return code;
            }
            let entries: Vec<GnMemSub> = subs
                .iter()
                .map(|(_, sub)| {
                    let (chain_id, chain_base) = match sub.kind {
                        KIND_BUFFER => (sub.data1, 0u64),
                        KIND_FILE_BYTES => (-1, sub.data2.max(0) as u64),
                        _ => (-1, 0u64),
                    };
                    GnMemSub {
                        kind: sub.kind as u32,
                        chain_id,
                        byte_len: sub.length,
                        block_offset: sub.start_offset.max(0) as u64,
                        chain_base,
                    }
                })
                .collect();
            let id = match i32::try_from(*key) {
                Ok(id) => id,
                Err(_) => return mem_illegal("block key does not fit the i32 block id"),
            };
            let rc =
                unsafe { ffi_mem::gn_mem_reload(bm, id, entries.as_ptr(), entries.len() as i32) };
            if rc != GN_OK {
                return rc;
            }
            present.insert(id);
        }
        for id in ffi_mem::struct_attached_blocks(bm) {
            if !present.contains(&id) {
                let rc = unsafe { ffi_mem::gn_mem_detach(bm, id) };
                if rc != GN_OK {
                    return rc;
                }
            }
        }
        unsafe { *out_blocks = blocks.len() as i32 };
        GN_OK
    })
}
