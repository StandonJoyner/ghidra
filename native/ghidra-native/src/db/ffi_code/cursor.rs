use super::*;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};

pub(crate) const GN_E_BAD_HANDLE: i32 = -100;
pub(crate) const CODE_FAMILY: u64 = 0x03;

pub(crate) struct ProjCursor {
    table: u64,
    ranges: Vec<(i64, i64)>,
    next_range: usize,
    engine: Option<u64>,
    pending: VecDeque<(i64, Vec<u8>)>,
    done: bool,
}

pub(crate) static CURSORS: LazyLock<Mutex<HashMap<u64, ProjCursor>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
pub(crate) static NEXT_CURSOR: AtomicU64 = AtomicU64::new(1);

// Ns assessment (no behavior change this round): one global lock guards the
// whole registry, and `cursor_page` holds it across engine page fills
// (`next_page_limited`), so a slow table stalls every code cursor. A panic
// poisons the lock; `into_inner` recovers the (possibly inconsistent) map
// rather than failing every later call. Future work: per-cursor locks or
// fill-then-relock, plus a poison policy decision.
pub(crate) fn cursor_lock() -> MutexGuard<'static, HashMap<u64, ProjCursor>> {
    CURSORS.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn is_code_cursor(handle: u64) -> bool {
    handle != 0 && (handle >> 56) == CODE_FAMILY
}

/// Pure cursor-handle encoder (R1): bits 32..56 hold the low 24 bits of the
/// mint counter `n` (the registry slot), bits 0..24 hold the next 24 bits
/// (the generation). Two handles minted `2^24` apart share a slot but differ
/// in generation, so a stale handle can never alias the live cursor that
/// reused its slot. `NEXT_CURSOR` starts at 1, so generation 0 is never
/// minted in practice.
pub(crate) fn encode_cursor_id(n: u64) -> u64 {
    (CODE_FAMILY << 56) | ((n & 0x00FF_FFFF) << 32) | ((n >> 24) & 0x00FF_FFFF)
}

pub(crate) fn cursor_id() -> u64 {
    encode_cursor_id(NEXT_CURSOR.fetch_add(1, Ordering::Relaxed))
}

pub(crate) fn bad_handle() -> i32 {
    set_err("bad code cursor handle", GN_E_BAD_HANDLE);
    GN_E_BAD_HANDLE
}

pub(crate) fn open_code_cursor(table: u64, ranges: *const i64, range_count: i32, out_cursor: *mut u64) -> i32 {
    let out_cursor = match require_out(out_cursor) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if range_count < 0 {
        return illegal("negative range count");
    }
    // R4: refuse absurd counts before any deref/allocation. 1<<20 ranges is
    // far above any real listing (and matches the merge/alloc ceilings used
    // elsewhere in this layer).
    if range_count > (1 << 20) {
        return illegal("range count exceeds ceiling");
    }
    if ranges.is_null() && range_count > 0 {
        return illegal("null ranges");
    }
    if let Err(code) = table::ensure_linked() {
        return code;
    }
    // Validate the table handle without creating an engine cursor.
    if let Err(code) = table::get_body(table, 0) {
        return code;
    }
    let mut pairs = Vec::with_capacity(range_count as usize);
    for i in 0..range_count as usize {
        let min = unsafe { *ranges.add(2 * i) };
        let max = unsafe { *ranges.add(2 * i + 1) };
        // R5-3 contract: reversed pairs (min > max) are silently dropped; a
        // cursor whose ranges all drop is simply done (first page is empty
        // with OK). Contrast the merge page below, which rejects lo > hi.
        if min <= max {
            pairs.push((min, max));
        }
    }
    let done = pairs.is_empty();
    let handle = cursor_id();
    // R1 invariant: `insert` must never silently overwrite a live cursor.
    // With the generation in the handle this needs ~2^48 mints to collide,
    // but if it ever happens the displaced cursor's engine is closed here
    // (same cleanup as `close_cursor`) instead of leaking.
    let displaced = cursor_lock().insert(
        handle,
        ProjCursor {
            table,
            ranges: pairs,
            next_range: 0,
            engine: None,
            pending: VecDeque::new(),
            done,
        },
    );
    if let Some(mut old) = displaced {
        if let Some(engine) = old.engine.take() {
            let _ = table::close_cursor(engine);
        }
    }
    unsafe { *out_cursor = handle };
    GN_OK
}

/// Shared page fill: `out_count` is the maximum record count on entry and the
/// actual count on success. `-9` reports the required entry bytes and does not
/// advance the cursor.
pub(crate) fn cursor_page(
    cursor: u64,
    out: *mut u8,
    out_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out_bytes = match require_out(out_bytes) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let dst = match out_slice(out, out_cap) {
        Ok(slice) => slice,
        Err(code) => return code,
    };
    let max_records = unsafe { *out_count };
    if max_records <= 0 {
        return illegal("out_count must be positive");
    }
    unsafe {
        *out_bytes = 0;
        *out_count = 0;
        *out_has_more = 0;
    }

    let mut cursors = cursor_lock();
    let c = match cursors.get_mut(&cursor) {
        Some(cursor) => cursor,
        None => return bad_handle(),
    };

    while c.pending.is_empty() && !c.done {
        if c.engine.is_none() {
            if c.next_range >= c.ranges.len() {
                c.done = true;
                break;
            }
            let (min, max) = c.ranges[c.next_range];
            let bounds = Bounds {
                min_key: min,
                max_key: max,
                start_key: min,
                start_inclusive: true,
            };
            match table::open_cursor(c.table, bounds) {
                Ok(engine) => c.engine = Some(engine),
                Err(code) => {
                    // R5-4: a failed engine open means the table is gone
                    // (closed/disposed). Remove the projection cursor from
                    // the registry so later calls answer GN_E_BAD_HANDLE
                    // (-100) instead of an empty-but-successful page.
                    let handle = cursor;
                    drop(c);
                    if let Some(mut dead) = cursors.remove(&handle) {
                        if let Some(engine) = dead.engine.take() {
                            let _ = table::close_cursor(engine);
                        }
                    }
                    return code;
                }
            }
        }
        let engine = c.engine.unwrap();
        let want = max_records as usize;
        let mut raw_cap = 64 * 1024usize;
        let page = loop {
            match table::next_page_limited(engine, Direction::Forward, raw_cap, want) {
                Ok(page) => match page.required {
                    Some(required) => {
                        let next_cap = (required.max(1) as usize).max(raw_cap.saturating_mul(2));
                        if next_cap <= raw_cap {
                            break Err(GN_E_BUFFER_TOO_SMALL);
                        }
                        raw_cap = next_cap;
                    }
                    None => break Ok(page),
                },
                Err(code) => break Err(code),
            }
        };
        let page = match page {
            Ok(page) => page,
            Err(code) => {
                let _ = table::close_cursor(engine);
                c.engine = None;
                return code;
            }
        };
        let entries = match code::decode_page_entries(&page.bytes, page.count) {
            Ok(entries) => entries,
            Err(error) => {
                let _ = table::close_cursor(engine);
                c.engine = None;
                return malformed_at("projection", 0, error);
            }
        };
        for entry in entries {
            c.pending.push_back((entry.key, entry.body.to_vec()));
        }
        if !page.has_more {
            let _ = table::close_cursor(engine);
            c.engine = None;
            c.next_range += 1;
            if c.next_range >= c.ranges.len() {
                c.done = true;
            }
        }
    }

    let mut written = 0usize;
    let mut count = 0i32;
    while count < max_records {
        let (key, body) = match c.pending.front() {
            Some((key, body)) => (*key, body.clone()),
            None => break,
        };
        let entry_len = 12 + body.len();
        if written + entry_len > dst.len() {
            if count == 0 {
                // R5-6: a single entry larger than i32::MAX cannot be
                // reported faithfully; refuse instead of truncating.
                let need = match check_i32_len(entry_len) {
                    Ok(n) => n,
                    Err(code) => return code,
                };
                unsafe {
                    *out_bytes = need;
                    *out_count = 0;
                    *out_has_more = 1;
                }
                set_err(
                    "code cursor: output page is too small",
                    GN_E_BUFFER_TOO_SMALL,
                );
                return GN_E_BUFFER_TOO_SMALL;
            }
            break;
        }
        dst[written..written + 8].copy_from_slice(&key.to_be_bytes());
        let body_len = match check_i32_len(body.len()) {
            Ok(n) => n,
            Err(code) => return code,
        };
        dst[written + 8..written + 12].copy_from_slice(&body_len.to_be_bytes());
        dst[written + 12..written + entry_len].copy_from_slice(&body);
        written += entry_len;
        count += 1;
        c.pending.pop_front();
    }
    unsafe {
        *out_bytes = written as i32;
        *out_count = count;
        *out_has_more = u8::from(!c.pending.is_empty() || !c.done);
    }
    GN_OK
}

pub(crate) fn push_front(cursor: u64, key: i64, body: Vec<u8>) -> i32 {
    let mut cursors = cursor_lock();
    match cursors.get_mut(&cursor) {
        Some(cursor) => {
            cursor.pending.push_front((key, body));
            GN_OK
        }
        None => {
            // Ns: the entry being pushed back is lost with this call's
            // frame; leave a trace instead of failing silently.
            eprintln!("ghidra-native: push_front dropped an entry for missing cursor {cursor}");
            bad_handle()
        }
    }
}

pub(crate) fn close_cursor(cursor: u64) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let mut cursors = cursor_lock();
    match cursors.remove(&cursor) {
        Some(mut cursor) => {
            if let Some(engine) = cursor.engine.take() {
                let _ = table::close_cursor(engine);
            }
            GN_OK
        }
        None => GN_OK,
    }
}

/// Fetch at most one raw entry. On a too-small scratch buffer the engine cursor
/// is not advanced, so growing and retrying is lossless.
pub(crate) fn next_one(cursor: u64) -> Result<(Option<(i64, Vec<u8>)>, bool), i32> {
    if !is_code_cursor(cursor) {
        return Err(bad_handle());
    }
    let mut scratch = vec![0u8; 64 * 1024];
    for _ in 0..2 {
        let mut used = 0i32;
        let mut count = 1i32;
        let mut more = 0u8;
        let rc = cursor_page(
            cursor,
            scratch.as_mut_ptr(),
            scratch.len() as i32,
            &mut used,
            &mut count,
            &mut more,
        );
        if rc == GN_E_BUFFER_TOO_SMALL {
            let need = (used as usize).max(1);
            if need <= scratch.len() {
                return Err(GN_E_BUFFER_TOO_SMALL);
            }
            scratch.resize(need, 0);
            continue;
        }
        if rc != 0 {
            return Err(rc);
        }
        if count == 0 {
            return Ok((None, more != 0));
        }
        let entries = code::decode_page_entries(&scratch[..used as usize], count)
            .map_err(|error| malformed_at("projection", 0, error))?;
        let entry = &entries[0];
        return Ok((Some((entry.key, entry.body.to_vec())), more != 0));
    }
    Err(GN_E_BUFFER_TOO_SMALL)
}

pub(crate) fn inst_next(
    cursor: u64,
    out: *mut GnCodeInst,
    out_cap: i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if out_cap <= 0 {
        return illegal("out_cap must be positive");
    }
    let max_records = unsafe { *out_count };
    if max_records <= 0 {
        return illegal("out_count must be positive");
    }
    let want = max_records.min(out_cap) as usize;
    let mut scratch = vec![0u8; 64 * 1024 + want * 32];
    let mut used = 0i32;
    let mut count = want as i32;
    let mut more = 0u8;
    let rc = cursor_page(
        cursor,
        scratch.as_mut_ptr(),
        scratch.len() as i32,
        &mut used,
        &mut count,
        &mut more,
    );
    if rc != 0 {
        unsafe {
            *out_count = 0;
            *out_has_more = u8::from(rc == GN_E_BUFFER_TOO_SMALL);
        }
        return rc;
    }
    let entries = match code::decode_page_entries(&scratch[..used as usize], count) {
        Ok(entries) => entries,
        Err(error) => return malformed_at("projection", 0, error),
    };
    let n = entries.len().min(out_cap as usize);
    for (i, entry) in entries.iter().take(n).enumerate() {
        match code::decode_instruction(entry.body) {
            Ok((proto_id, flags)) => unsafe {
                *out.add(i) = GnCodeInst {
                    key: entry.key,
                    proto_id,
                    flags,
                    found: 1,
                    pad: [0; 2],
                };
            },
            Err(error) => return malformed_at("Instructions", entry.key, error),
        }
    }
    unsafe {
        *out_count = n as i32;
        *out_has_more = more;
    }
    GN_OK
}

pub(crate) fn data_next(
    cursor: u64,
    out: *mut GnCodeData,
    out_cap: i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if out_cap <= 0 {
        return illegal("out_cap must be positive");
    }
    let max_records = unsafe { *out_count };
    if max_records <= 0 {
        return illegal("out_count must be positive");
    }
    let want = max_records.min(out_cap) as usize;
    let mut scratch = vec![0u8; 64 * 1024 + want * 32];
    let mut used = 0i32;
    let mut count = want as i32;
    let mut more = 0u8;
    let rc = cursor_page(
        cursor,
        scratch.as_mut_ptr(),
        scratch.len() as i32,
        &mut used,
        &mut count,
        &mut more,
    );
    if rc != 0 {
        unsafe {
            *out_count = 0;
            *out_has_more = u8::from(rc == GN_E_BUFFER_TOO_SMALL);
        }
        return rc;
    }
    let entries = match code::decode_page_entries(&scratch[..used as usize], count) {
        Ok(entries) => entries,
        Err(error) => return malformed_at("projection", 0, error),
    };
    let n = entries.len().min(out_cap as usize);
    for (i, entry) in entries.iter().take(n).enumerate() {
        match code::decode_data(entry.body) {
            Ok(datatype_id) => unsafe {
                *out.add(i) = GnCodeData {
                    key: entry.key,
                    datatype_id,
                    found: 1,
                    pad: [0; 7],
                };
            },
            Err(error) => return malformed_at("Data", entry.key, error),
        }
    }
    unsafe {
        *out_count = n as i32;
        *out_has_more = more;
    }
    GN_OK
}

pub(crate) fn comment_next(
    cursor: u64,
    out: *mut GnCodeComment,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_used = match require_out(out_used) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_required = match require_out(out_required) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if out_cap <= 0 {
        return illegal("out_cap must be positive");
    }
    if unsafe { *out_count } <= 0 {
        return illegal("out_count must be positive");
    }
    let dst = match out_slice(out_bytes, out_bytes_cap) {
        Ok(slice) => slice,
        Err(code) => return code,
    };
    unsafe {
        *out_count = 0;
        *out_used = 0;
        *out_required = 0;
        *out_has_more = 0;
    }
    let (entry, more) = match next_one(cursor) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (key, body) = match entry {
        Some(entry) => entry,
        None => return GN_OK,
    };
    let fields = match code::decode_comment(&body) {
        Ok(fields) => fields,
        Err(error) => return malformed_at("Comments", key, error),
    };
    let total = blob_total(&[
        fields.eol,
        fields.pre,
        fields.post,
        fields.plate,
        fields.repeatable,
    ]);
    unsafe { *out_required = total as i32 };
    if total > dst.len() {
        let code = push_front(cursor, key, body);
        if code != GN_OK {
            return code;
        }
        unsafe { *out_has_more = 1 };
        set_err(
            "code Comments: output byte buffer is too small",
            GN_E_BUFFER_TOO_SMALL,
        );
        return GN_E_BUFFER_TOO_SMALL;
    }
    let mut at = 0usize;
    let (eol_off, eol_len) = match put_blob(dst, &mut at, fields.eol) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (pre_off, pre_len) = match put_blob(dst, &mut at, fields.pre) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (post_off, post_len) = match put_blob(dst, &mut at, fields.post) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (plate_off, plate_len) = match put_blob(dst, &mut at, fields.plate) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (repeat_off, repeat_len) = match put_blob(dst, &mut at, fields.repeatable) {
        Ok(value) => value,
        Err(code) => return code,
    };
    unsafe {
        *out = GnCodeComment {
            key,
            found: 1,
            eol_off,
            eol_len,
            pre_off,
            pre_len,
            post_off,
            post_len,
            plate_off,
            plate_len,
            repeat_off,
            repeat_len,
        };
        *out_count = 1;
        *out_used = at as i32;
        *out_has_more = u8::from(more);
    }
    GN_OK
}

pub(crate) fn proto_next(
    cursor: u64,
    out: *mut GnCodeProto,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_used = match require_out(out_used) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_required = match require_out(out_required) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if out_cap <= 0 {
        return illegal("out_cap must be positive");
    }
    if unsafe { *out_count } <= 0 {
        return illegal("out_count must be positive");
    }
    let dst = match out_slice(out_bytes, out_bytes_cap) {
        Ok(slice) => slice,
        Err(code) => return code,
    };
    unsafe {
        *out_count = 0;
        *out_used = 0;
        *out_required = 0;
        *out_has_more = 0;
    }
    let (entry, more) = match next_one(cursor) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (key, body) = match entry {
        Some(entry) => entry,
        None => return GN_OK,
    };
    let (bytes, address, in_delay_slot) = match code::decode_prototype(&body) {
        Ok(value) => value,
        Err(error) => return malformed_at("Prototypes", key, error),
    };
    let total = blob_total(&[bytes]);
    unsafe { *out_required = total as i32 };
    if total > dst.len() {
        let code = push_front(cursor, key, body);
        if code != GN_OK {
            return code;
        }
        unsafe { *out_has_more = 1 };
        set_err(
            "code Prototypes: output byte buffer is too small",
            GN_E_BUFFER_TOO_SMALL,
        );
        return GN_E_BUFFER_TOO_SMALL;
    }
    let mut at = 0usize;
    let (bytes_off, bytes_len) = match put_blob(dst, &mut at, bytes) {
        Ok(value) => value,
        Err(code) => return code,
    };
    unsafe {
        *out = GnCodeProto {
            proto_id: key,
            address,
            bytes_off,
            bytes_len,
            in_delay_slot: u8::from(in_delay_slot),
            found: 1,
            pad: [0; 4],
        };
        *out_count = 1;
        *out_used = at as i32;
        *out_has_more = u8::from(more);
    }
    GN_OK
}

pub(crate) fn context_next(
    cursor: u64,
    out: *mut GnCodeContext,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    if !is_code_cursor(cursor) {
        return bad_handle();
    }
    let out = match require_out(out) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_count = match require_out(out_count) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_used = match require_out(out_used) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_required = match require_out(out_required) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    let out_has_more = match require_out(out_has_more) {
        Ok(pointer) => pointer,
        Err(code) => return code,
    };
    if out_cap <= 0 {
        return illegal("out_cap must be positive");
    }
    if unsafe { *out_count } <= 0 {
        return illegal("out_count must be positive");
    }
    let dst = match out_slice(out_bytes, out_bytes_cap) {
        Ok(slice) => slice,
        Err(code) => return code,
    };
    unsafe {
        *out_count = 0;
        *out_used = 0;
        *out_required = 0;
        *out_has_more = 0;
    }
    let (entry, more) = match next_one(cursor) {
        Ok(value) => value,
        Err(code) => return code,
    };
    let (key, body) = match entry {
        Some(entry) => entry,
        None => return GN_OK,
    };
    let text = match code::decode_context(&body) {
        Ok(text) => text,
        Err(error) => return malformed_at("ContextTable", key, error),
    };
    let total = blob_total(&[text]);
    unsafe { *out_required = total as i32 };
    if total > dst.len() {
        let code = push_front(cursor, key, body);
        if code != GN_OK {
            return code;
        }
        unsafe { *out_has_more = 1 };
        set_err(
            "code ContextTable: output byte buffer is too small",
            GN_E_BUFFER_TOO_SMALL,
        );
        return GN_E_BUFFER_TOO_SMALL;
    }
    let mut at = 0usize;
    let (off, len) = match put_blob(dst, &mut at, text) {
        Ok(value) => value,
        Err(code) => return code,
    };
    unsafe {
        *out = GnCodeContext {
            key,
            off,
            len,
            found: 1,
        };
        *out_count = 1;
        *out_used = at as i32;
        *out_has_more = u8::from(more);
    }
    GN_OK
}

macro_rules! code_iter_open {
    ($name:ident) => {
        #[no_mangle]
        pub extern "C" fn $name(
            table: u64,
            ranges: *const i64,
            range_count: i32,
            out_cursor: *mut u64,
        ) -> i32 {
            ffi_body!({ open_code_cursor(table, ranges, range_count, out_cursor) })
        }
    };
}

macro_rules! code_iter_close {
    ($name:ident) => {
        #[no_mangle]
        pub extern "C" fn $name(cursor: u64) -> i32 {
            ffi_body!({ close_cursor(cursor) })
        }
    };
}

code_iter_open!(gn_code_inst_iter_open);
code_iter_open!(gn_code_data_iter_open);
code_iter_open!(gn_code_comment_iter_open);
code_iter_open!(gn_code_proto_iter_open);
code_iter_open!(gn_code_context_iter_open);

code_iter_close!(gn_code_inst_iter_close);
code_iter_close!(gn_code_data_iter_close);
code_iter_close!(gn_code_comment_iter_close);
code_iter_close!(gn_code_proto_iter_close);
code_iter_close!(gn_code_context_iter_close);

#[no_mangle]
pub extern "C" fn gn_code_cursor_page(
    cursor: u64,
    out: *mut u8,
    out_cap: i32,
    out_bytes: *mut i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({ cursor_page(cursor, out, out_cap, out_bytes, out_count, out_has_more) })
}

#[no_mangle]
pub extern "C" fn gn_code_cursor_close(cursor: u64) -> i32 {
    ffi_body!({ close_cursor(cursor) })
}

#[no_mangle]
pub extern "C" fn gn_code_inst_iter_next(
    cursor: u64,
    out: *mut GnCodeInst,
    out_cap: i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({ inst_next(cursor, out, out_cap, out_count, out_has_more) })
}

#[no_mangle]
pub extern "C" fn gn_code_data_iter_next(
    cursor: u64,
    out: *mut GnCodeData,
    out_cap: i32,
    out_count: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({ data_next(cursor, out, out_cap, out_count, out_has_more) })
}

#[no_mangle]
pub extern "C" fn gn_code_comment_iter_next(
    cursor: u64,
    out: *mut GnCodeComment,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({
        comment_next(
            cursor,
            out,
            out_cap,
            out_bytes,
            out_bytes_cap,
            out_count,
            out_used,
            out_required,
            out_has_more,
        )
    })
}

#[no_mangle]
pub extern "C" fn gn_code_proto_iter_next(
    cursor: u64,
    out: *mut GnCodeProto,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({
        proto_next(
            cursor,
            out,
            out_cap,
            out_bytes,
            out_bytes_cap,
            out_count,
            out_used,
            out_required,
            out_has_more,
        )
    })
}

#[no_mangle]
pub extern "C" fn gn_code_context_iter_next(
    cursor: u64,
    out: *mut GnCodeContext,
    out_cap: i32,
    out_bytes: *mut u8,
    out_bytes_cap: i32,
    out_count: *mut i32,
    out_used: *mut i32,
    out_required: *mut i32,
    out_has_more: *mut u8,
) -> i32 {
    ffi_body!({
        context_next(
            cursor,
            out,
            out_cap,
            out_bytes,
            out_bytes_cap,
            out_count,
            out_used,
            out_required,
            out_has_more,
        )
    })
}
