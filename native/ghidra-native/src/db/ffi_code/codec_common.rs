use super::*;

/* ==================== LS-2 code-M3 row codec ==================== */

/// A `(ptr, len)` blob argument; `-1` is null, `0` is empty, anything below
/// `-1` is malformed input (`GN_E_ILLEGAL_ARG`), matching Java's writer.
pub(crate) fn blob_arg<'a>(ptr: *const u8, len: i32, what: &'static str) -> Result<Option<&'a [u8]>, i32> {
    if len == -1 {
        return Ok(None);
    }
    if len < -1 {
        return Err(illegal("blob length below -1"));
    }
    if len == 0 {
        return Ok(Some(&[]));
    }
    if ptr.is_null() {
        return Err(illegal(what));
    }
    Ok(Some(unsafe {
        std::slice::from_raw_parts(ptr, len as usize)
    }))
}

pub(crate) fn body_arg<'a>(body: *const u8, body_len: i32) -> Result<&'a [u8], i32> {
    if body_len < 0 {
        return Err(illegal("negative body length"));
    }
    if body_len == 0 {
        return Ok(&[]);
    }
    if body.is_null() {
        return Err(illegal("null body"));
    }
    Ok(unsafe { std::slice::from_raw_parts(body, body_len as usize) })
}

pub(crate) fn malformed_body(table: &'static str, error: code::ProjectError) -> i32 {
    match error {
        code::ProjectError::Malformed(what) => {
            set_err(
                &format!("code {table}: malformed body ({what})"),
                GN_E_FAILURE,
            );
            GN_E_FAILURE
        }
        // Encode side: the caller's buffer was too small → -9, so Java can
        // grow it and retry instead of treating the row as corrupt (-1).
        code::ProjectError::MalformedOut(what) => {
            set_err(
                &format!("code {table}: output buffer too small ({what})"),
                GN_E_BUFFER_TOO_SMALL,
            );
            GN_E_BUFFER_TOO_SMALL
        }
    }
}

/// `(offset, len)` of a blob inside `body`; null -> `(0, -1)`. Lengths that
/// do not fit `i32` answer `GN_E_ILLEGAL_ARG` via [`check_i32_len`] instead
/// of truncating (R5-6); in practice a body is at most one stored record.
pub(crate) fn blob_slice(body: &[u8], blob: Option<&[u8]>) -> Result<(i32, i32), i32> {
    match blob {
        None => Ok((0, -1)),
        Some(bytes) => {
            let start = bytes.as_ptr() as usize - body.as_ptr() as usize;
            Ok((check_i32_len(start)?, check_i32_len(bytes.len())?))
        }
    }
}
