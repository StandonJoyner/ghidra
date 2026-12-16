use super::*;

pub(crate) struct PageEntry<'a> {
    pub key: i64,
    pub body: &'a [u8],
}

/// Split an iterator page `[key:i64be][body_len:i32be][body]...`.
pub(crate) fn decode_page_entries(
    page: &[u8],
    count: i32,
) -> Result<Vec<PageEntry<'_>>, ProjectError> {
    if count < 0 {
        return Err(ProjectError::Malformed("page.count"));
    }
    let mut out = Vec::with_capacity(count as usize);
    let mut at = 0usize;
    for _ in 0..count {
        let header = page
            .get(at..at + 12)
            .ok_or(ProjectError::Malformed("page.entry.header"))?;
        let key = i64::from_be_bytes(
            header[0..8]
                .try_into()
                .expect("page entry header is exactly 12 bytes"),
        );
        let len = i32::from_be_bytes(
            header[8..12]
                .try_into()
                .expect("page entry header is exactly 12 bytes"),
        );
        at += 12;
        if len < 0 {
            return Err(ProjectError::Malformed("page.entry.body"));
        }
        let body = page
            .get(at..at + len as usize)
            .ok_or(ProjectError::Malformed("page.entry.body"))?;
        out.push(PageEntry { key, body });
        at += len as usize;
    }
    if at != page.len() {
        return Err(ProjectError::Malformed("page.trailing"));
    }
    Ok(out)
}

/* ---- code-unit merge starts (LS-2 code-M3-6, DA126) ---- *
 *
 * The three start streams of the merged code-unit sequence: instruction
 * records, defined-data records, and the initialized segments of the
 * memory projection (DA125). Ranks order ties at one start key:
 * instruction < data < memory. (Java's legacy two-stream merge picks
 * data on an instruction/data tie; that tie cannot occur in a valid
 * listing — a key holds either an instruction or defined data, never
 * both — so the rank only orders the reachable ties: a defined unit
 * against the memory segment underneath it.)
 *
 * Extents deliberately stay out of this layer: unit lengths come from
 * Java-side objects (instruction prototypes, data types), so the
 * address-walk that skips contained addresses remains in Java
 * (`CodeUnitRecordIterator`). The kernel owns the single ordering
 * semantics (contract O2); Java owns objects. Resume is stateless:
 * `(resume_key, resume_rank)` names the last emitted row, and the next
 * page continues strictly after it.
 */

/// Merge rank of instruction rows.
pub(crate) const MERGE_RANK_INST: u8 = 0;
/// Merge rank of defined-data rows.
pub(crate) const MERGE_RANK_DATA: u8 = 1;
/// Merge rank of initialized-memory rows.
pub(crate) const MERGE_RANK_MEMORY: u8 = 2;
/// Resume sentinel: no row emitted yet on this scan.
pub(crate) const MERGE_RESUME_START: u8 = u8::MAX;

/// One merged start row: the unit's start key, its stream rank, and the
/// stream's payload (`proto_id` / `datatype_id` / packed `perm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergeRow {
    pub key: i64,
    pub rank: u8,
    pub ref_id: i64,
    pub flags: u8,
}

/// Pick the next row after `(resume_key, resume_rank)` among the three
/// stream heads. `cands[i]` is stream `i`'s head `(key, rank)` or `None`
/// when that stream is exhausted within bounds. A head is eligible when
/// nothing was emitted yet (`resume_rank == MERGE_RESUME_START`), or its
/// key is past the resume key, or it sits on the resume key with a
/// higher rank. Returns `(key, rank, stream_index)`.
pub(crate) fn pick_merge_next(
    cands: &[(Option<i64>, u8); 3],
    resume_key: i64,
    resume_rank: u8,
) -> Option<(i64, u8, usize)> {
    let mut best: Option<(i64, u8, usize)> = None;
    for (index, (key, rank)) in cands.iter().enumerate() {
        let key = match key {
            Some(key) => *key,
            None => continue,
        };
        if resume_rank != MERGE_RESUME_START
            && (key < resume_key || (key == resume_key && *rank <= resume_rank))
        {
            continue;
        }
        let cand = (key, *rank, index);
        if best.map_or(true, |b| (cand.0, cand.1) < (b.0, b.1)) {
            best = Some(cand);
        }
    }
    best
}

/// Merge three key-sorted start streams into one sorted row list,
/// clipped to `[lo, hi]` and resuming strictly after
/// `(resume_key, resume_rank)`. `inst` items are
/// `(key, proto_id, flags)`, `data` items are `(key, datatype_id)`,
/// `mem` items are `(key_lo, perm)`. This is the pure reference for the
/// stateless FFI page function, which probes the same streams by seek
/// instead of materializing them.
#[allow(dead_code)] // pure reference for the FFI page function; exercised by tests
pub(crate) fn merge_starts(
    inst: &[(i64, i64, u8)],
    data: &[(i64, i64)],
    mem: &[(i64, u8)],
    lo: i64,
    hi: i64,
    resume_key: i64,
    resume_rank: u8,
) -> Vec<MergeRow> {
    let heads: [Option<i64>; 3] = [
        inst.first().map(|row| row.0),
        data.first().map(|row| row.0),
        mem.first().map(|row| row.0),
    ];
    let mut idx = [0usize; 3];
    let mut heads = heads;
    // Skip heads the resume point already passed: eligibility only ever
    // moves forward, so an ineligible head would otherwise block its
    // stream forever.
    if resume_rank != MERGE_RESUME_START {
        for stream in 0..3 {
            let rank = [MERGE_RANK_INST, MERGE_RANK_DATA, MERGE_RANK_MEMORY][stream];
            while let Some(key) = heads[stream] {
                if key < resume_key || (key == resume_key && rank <= resume_rank) {
                    idx[stream] += 1;
                    heads[stream] = nth_key(inst, data, mem, stream, idx[stream]);
                } else {
                    break;
                }
            }
        }
    }
    let (mut cur_key, mut cur_rank) = (resume_key, resume_rank);
    let mut out = Vec::new();
    loop {
        let cands = [
            (heads[0], MERGE_RANK_INST),
            (heads[1], MERGE_RANK_DATA),
            (heads[2], MERGE_RANK_MEMORY),
        ];
        let (key, rank, stream) = match pick_merge_next(&cands, cur_key, cur_rank) {
            Some(picked) => picked,
            None => break,
        };
        if key < lo || key > hi {
            // Heads are sorted, so a head below `lo` can only be skipped
            // forward; past `hi` every stream is done.
            if key > hi {
                break;
            }
            idx[stream] += 1;
            heads[stream] = nth_key(inst, data, mem, stream, idx[stream]);
            continue;
        }
        let row = match stream {
            0 => MergeRow {
                key,
                rank,
                ref_id: inst[idx[0]].1,
                flags: inst[idx[0]].2,
            },
            1 => MergeRow {
                key,
                rank,
                ref_id: data[idx[1]].1,
                flags: 0,
            },
            _ => MergeRow {
                key,
                rank,
                ref_id: mem[idx[2]].1 as i64,
                flags: 0,
            },
        };
        out.push(row);
        cur_key = key;
        cur_rank = rank;
        idx[stream] += 1;
        heads[stream] = nth_key(inst, data, mem, stream, idx[stream]);
    }
    out
}

fn nth_key(
    inst: &[(i64, i64, u8)],
    data: &[(i64, i64)],
    mem: &[(i64, u8)],
    stream: usize,
    index: usize,
) -> Option<i64> {
    match stream {
        0 => inst.get(index).map(|row| row.0),
        1 => data.get(index).map(|row| row.0),
        _ => mem.get(index).map(|row| row.0),
    }
}
