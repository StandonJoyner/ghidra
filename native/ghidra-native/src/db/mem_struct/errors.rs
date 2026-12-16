use super::*;

/* ------------------------------------------------------------------ *
 * Errors and small codec helpers
 * ------------------------------------------------------------------ */

pub(crate) fn ffi_body<T>(body: impl FnOnce() -> T) -> T
where
    T: From<i32>,
{
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            T::from(GN_E_INTERNAL)
        }
    }
}

pub(crate) fn mem_illegal(message: &str) -> i32 {
    set_err(message, GN_MEM_ILLEGAL_ARG);
    GN_MEM_ILLEGAL_ARG
}

pub(crate) fn bad_row(message: &str) -> i32 {
    set_err(message, GN_MEM_BAD_ROW);
    GN_MEM_BAD_ROW
}

pub(crate) fn unknown_plan() -> i32 {
    set_err("unknown or already aborted structure plan", -1);
    -1
}

pub(crate) fn plan_drift() -> i32 {
    set_err(
        "the block or sub-block rows changed after the plan was built",
        GN_MEM_ILLEGAL_ARG,
    );
    GN_MEM_ILLEGAL_ARG
}

pub(crate) fn copy_string(pointer: *const u8, len: i32) -> Option<Vec<u8>> {
    if len < 0 || pointer.is_null() {
        None
    } else {
        Some(unsafe { std::slice::from_raw_parts(pointer, len as usize) }.to_vec())
    }
}

pub(crate) fn decode_block(body: &[u8]) -> Result<GnMemBlockRowV3, i32> {
    let mut row = unsafe { std::mem::zeroed::<GnMemBlockRowV3>() };
    let rc = unsafe { gn_mem_decode_block_row_v3(body.as_ptr(), body.len() as i32, &mut row) };
    if rc != GN_OK {
        return Err(rc);
    }
    Ok(row)
}

pub(crate) fn decode_sub(body: &[u8]) -> Result<GnMemSubRowV3, i32> {
    let mut row = unsafe { std::mem::zeroed::<GnMemSubRowV3>() };
    let rc = unsafe { gn_mem_decode_sub_row_v3(body.as_ptr(), body.len() as i32, &mut row) };
    if rc != GN_OK {
        return Err(rc);
    }
    Ok(row)
}

pub(crate) fn encode_block(block: &PlannedBlock) -> Result<Vec<u8>, i32> {
    let name = block.name.as_ref();
    let comments = block.comments.as_ref();
    let source = block.source.as_ref();
    let row = GnMemBlockRowV3 {
        name: name.map_or(std::ptr::null(), |value| value.as_ptr()),
        name_len: name.map_or(-1, |value| value.len() as i32),
        comments: comments.map_or(std::ptr::null(), |value| value.as_ptr()),
        comments_len: comments.map_or(-1, |value| value.len() as i32),
        source: source.map_or(std::ptr::null(), |value| value.as_ptr()),
        source_len: source.map_or(-1, |value| value.len() as i32),
        flags: block.flags,
        start_addr: block.start,
        length: block.length,
        segment: block.segment,
    };
    encode_block_row(&row)
}

pub(crate) fn encode_block_row(row: &GnMemBlockRowV3) -> Result<Vec<u8>, i32> {
    let mut capacity = 256usize;
    loop {
        let mut out = vec![0u8; capacity];
        let mut len = 0i32;
        let rc = unsafe {
            gn_mem_encode_block_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len)
        };
        if rc == GN_OK {
            out.truncate(len as usize);
            return Ok(out);
        }
        if rc == GN_E_BUFFER_TOO_SMALL {
            let next = if len > 0 {
                len as usize
            } else {
                capacity.saturating_mul(2)
            };
            capacity = next.max(capacity.saturating_mul(2));
            continue;
        }
        return Err(rc);
    }
}

pub(crate) fn encode_sub(row: &GnMemSubRowV3) -> Result<Vec<u8>, i32> {
    let mut out = vec![0u8; 64];
    let mut len = 0i32;
    let rc = unsafe { gn_mem_encode_sub_row_v3(row, out.as_mut_ptr(), out.len() as i32, &mut len) };
    if rc != GN_OK {
        return Err(rc);
    }
    out.truncate(len as usize);
    Ok(out)
}
