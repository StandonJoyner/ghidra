use super::*;

/* ---- code-unit merge starts (LS-2 code-M3-6, DA126) ---- *
 *
 * Stateless page over the three start streams — Instructions table,
 * Data table, and the DA125 initialized projection of `bm` — merged by
 * the pure ordering in `code::pick_merge_next`. Each emitted row costs
 * three positioned reads (`read_one` seeks); no cursor is held between
 * pages, so a page call is self-contained and resumable from the
 * returned `(resume_key, resume_rank)` alone. `expected_gen` pins the
 * projection snapshot: `u64::MAX` skips the check, any other value must
 * equal the mirror generation or the call refuses (`-10`,
 * `GN_E_STALE_SNAPSHOT`, "generation changed") and the Java caller falls
 * back whole-iterator. A `bm` of 0
 * (or a handle with no mirror store) simply contributes an empty memory
 * stream at generation 0.
 */

/// One merged start row: 24 bytes, 8-byte aligned. `kind` is the merge
/// rank (0 instruction, 1 data, 2 memory); `ref_id` is the row's
/// `proto_id` / `datatype_id` / packed `perm`; `flags` carries
/// instruction flags, else 0.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GnCodeUnitRow {
    pub key: i64,
    pub ref_id: i64,
    pub kind: u8,
    pub flags: u8,
    pub _pad: [u8; 6],
}

#[allow(clippy::too_many_arguments)]
#[no_mangle]
pub extern "C" fn gn_code_unit_merge_page(
    inst_table: u64,
    data_table: u64,
    bm: u64,
    lo: i64,
    hi: i64,
    resume_key: i64,
    resume_rank: u8,
    expected_gen: u64,
    out: *mut GnCodeUnitRow,
    cap: i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
    out_resume_key: *mut i64,
    out_resume_rank: *mut u8,
) -> i32 {
    ffi_body!({
        let out_count = match require_out(out_count) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_has_more = match require_out(out_has_more) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_resume_key = match require_out(out_resume_key) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        let out_resume_rank = match require_out(out_resume_rank) {
            Ok(pointer) => pointer,
            Err(code) => return code,
        };
        if cap <= 0 {
            return illegal("merge page capacity must be positive");
        }
        if out.is_null() {
            return illegal("null merge row array");
        }
        if out as usize % std::mem::align_of::<GnCodeUnitRow>() != 0 {
            return illegal("misaligned merge row array");
        }
        // R5-3 contract: merge rejects reversed bounds (contrast the
        // iterator open above, which drops reversed ranges instead).
        if lo > hi {
            return illegal("merge bounds are reversed");
        }
        if !matches!(
            resume_rank,
            code::MERGE_RANK_INST
                | code::MERGE_RANK_DATA
                | code::MERGE_RANK_MEMORY
                | code::MERGE_RESUME_START
        ) {
            return illegal("bad merge resume rank");
        }
        if let Err(code) = table::ensure_linked() {
            return code;
        }
        let (generation, segments) = if bm == 0 {
            (0, Vec::new())
        } else {
            ffi_mem::initialized_segments_snapshot(bm)
        };
        if expected_gen != u64::MAX && expected_gen != generation {
            set_err(
                "projection generation changed (stale snapshot)",
                GN_E_STALE_SNAPSHOT,
            );
            return GN_E_STALE_SNAPSHOT;
        }
        let mut cur_key = if resume_rank == code::MERGE_RESUME_START {
            lo
        } else {
            resume_key
        };
        let mut cur_rank = resume_rank;
        let mut mem_idx = segments.partition_point(|seg| {
            seg.key_lo < cur_key
                || (seg.key_lo == cur_key
                    && cur_rank != code::MERGE_RESUME_START
                    && code::MERGE_RANK_MEMORY <= cur_rank)
        });
        let want = cap as usize;
        let mut rows: Vec<GnCodeUnitRow> = Vec::new();
        loop {
            if rows.len() > want {
                break;
            }
            let inclusive = |rank: u8| -> u8 {
                u8::from(cur_rank == code::MERGE_RESUME_START || rank > cur_rank)
            };
            let inst_cand = match read_one(
                inst_table,
                lo,
                hi,
                cur_key,
                inclusive(code::MERGE_RANK_INST),
                0,
            ) {
                Ok(found) => found,
                Err(code) => return code,
            };
            let data_cand = match read_one(
                data_table,
                lo,
                hi,
                cur_key,
                inclusive(code::MERGE_RANK_DATA),
                0,
            ) {
                Ok(found) => found,
                Err(code) => return code,
            };
            let mem_key = segments
                .get(mem_idx)
                .filter(|seg| seg.key_lo <= hi)
                .map(|seg| seg.key_lo);
            let cands = [
                (inst_cand.as_ref().map(|e| e.0), code::MERGE_RANK_INST),
                (data_cand.as_ref().map(|e| e.0), code::MERGE_RANK_DATA),
                (mem_key, code::MERGE_RANK_MEMORY),
            ];
            let (key, rank, stream) = match code::pick_merge_next(&cands, cur_key, cur_rank) {
                Some(picked) => picked,
                None => break,
            };
            let row = match stream {
                0 => {
                    let body = &inst_cand.expect("inst candidate picked").1;
                    let (proto_id, flags) = match code::decode_instruction(body) {
                        Ok(decoded) => decoded,
                        Err(error) => return malformed_at("Instructions", key, error),
                    };
                    GnCodeUnitRow {
                        key,
                        ref_id: proto_id as i64,
                        kind: rank,
                        flags,
                        _pad: [0; 6],
                    }
                }
                1 => {
                    let body = &data_cand.expect("data candidate picked").1;
                    let datatype_id = match code::decode_data(body) {
                        Ok(decoded) => decoded,
                        Err(error) => return malformed_at("Data", key, error),
                    };
                    GnCodeUnitRow {
                        key,
                        ref_id: datatype_id,
                        kind: rank,
                        flags: 0,
                        _pad: [0; 6],
                    }
                }
                _ => {
                    let seg = &segments[mem_idx];
                    mem_idx += 1;
                    GnCodeUnitRow {
                        key,
                        ref_id: seg.perm as i64,
                        kind: rank,
                        flags: 0,
                        _pad: [0; 6],
                    }
                }
            };
            rows.push(row);
            cur_key = key;
            cur_rank = rank;
        }
        let has_more = rows.len() > want;
        let written = rows.len().min(want);
        if written > 0 {
            // Safety: `out` was checked non-NULL and aligned, `written`
            // never exceeds `cap` nor the collected row count.
            let dst = unsafe { std::slice::from_raw_parts_mut(out, written) };
            dst.copy_from_slice(&rows[..written]);
        }
        let (next_key, next_rank) = if written > 0 {
            (rows[written - 1].key, rows[written - 1].kind)
        } else {
            (resume_key, resume_rank)
        };
        // Safety: all four outs were checked non-NULL above.
        unsafe {
            *out_count = written as i32;
            *out_has_more = u8::from(has_more);
            *out_resume_key = next_key;
            *out_resume_rank = next_rank;
        }
        GN_OK
    })
}
