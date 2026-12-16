use super::*;

pub(crate) fn decode_instruction(body: &[u8]) -> Result<(i32, u8), ProjectError> {
    let mut r = Reader::new(body);
    let proto = r.i32("instruction.proto_id")?;
    let flags = r.u8("instruction.flags")?;
    r.finish("instruction.trailing")?;
    Ok((proto, flags))
}

pub(crate) fn decode_data(body: &[u8]) -> Result<i64, ProjectError> {
    let mut r = Reader::new(body);
    let datatype = r.i64("data.datatype_id")?;
    r.finish("data.trailing")?;
    Ok(datatype)
}

pub(crate) struct CommentFields<'a> {
    pub eol: Option<&'a [u8]>,
    pub pre: Option<&'a [u8]>,
    pub post: Option<&'a [u8]>,
    pub plate: Option<&'a [u8]>,
    pub repeatable: Option<&'a [u8]>,
}

pub(crate) fn decode_comment(body: &[u8]) -> Result<CommentFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let eol = r.blob("comment.eol")?;
    let pre = r.blob("comment.pre")?;
    let post = r.blob("comment.post")?;
    let plate = r.blob("comment.plate")?;
    let repeatable = r.blob("comment.repeatable")?;
    r.finish("comment.trailing")?;
    Ok(CommentFields {
        eol,
        pre,
        post,
        plate,
        repeatable,
    })
}

pub(crate) fn decode_prototype(body: &[u8]) -> Result<(Option<&[u8]>, i64, bool), ProjectError> {
    let mut r = Reader::new(body);
    let bytes = r.blob("prototype.bytes")?;
    let address = r.i64("prototype.address")?;
    let delay = r.u8("prototype.in_delay_slot")?;
    r.finish("prototype.trailing")?;
    // Lenient by design (Ns note): Java writes 0/1, but any nonzero byte is
    // accepted as true here rather than rejecting the whole body. Tightening
    // to `delay == 1` would change behavior on legacy rows; leave as is.
    Ok((bytes, address, delay != 0))
}

pub(crate) fn decode_context(body: &[u8]) -> Result<Option<&[u8]>, ProjectError> {
    let mut r = Reader::new(body);
    let text = r.blob("context.register_context")?;
    r.finish("context.trailing")?;
    Ok(text)
}

/// Write the `Instructions` body: `proto_id` (i32be) followed by `flags`.
pub(crate) fn encode_instruction(
    proto: i32,
    flags: u8,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    if out.len() < 5 {
        return Err(ProjectError::MalformedOut("instruction.out"));
    }
    out[..4].copy_from_slice(&proto.to_be_bytes());
    out[4] = flags;
    Ok(5)
}

/// Write the `Data` body: `datatype_id` (i64be).
pub(crate) fn encode_data(datatype: i64, out: &mut [u8]) -> Result<usize, ProjectError> {
    if out.len() < 8 {
        return Err(ProjectError::MalformedOut("data.out"));
    }
    out[..8].copy_from_slice(&datatype.to_be_bytes());
    Ok(8)
}

/// Field values for one `Comments` row; `None` is a null column, `Some(&[])`
/// is an empty string. The wire format is the inverse of [`decode_comment`].
pub(crate) struct CommentBody<'a> {
    pub eol: Option<&'a [u8]>,
    pub pre: Option<&'a [u8]>,
    pub post: Option<&'a [u8]>,
    pub plate: Option<&'a [u8]>,
    pub repeatable: Option<&'a [u8]>,
}

/// Exact body length of a `Comments` row, validating the i32 length prefix.
pub(crate) fn comment_body_len(fields: &CommentBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 0usize;
    for blob in [
        fields.eol,
        fields.pre,
        fields.post,
        fields.plate,
        fields.repeatable,
    ] {
        total += 4;
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("comment.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Comments` body: five `STRING` fields, `-1` for null.
pub(crate) fn encode_comment(
    fields: &CommentBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = comment_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("comment.out"));
    }
    let mut at = 0usize;
    for blob in [
        fields.eol,
        fields.pre,
        fields.post,
        fields.plate,
        fields.repeatable,
    ] {
        match blob {
            None => {
                out[at..at + 4].copy_from_slice(&(-1i32).to_be_bytes());
                at += 4;
            }
            Some(bytes) => {
                out[at..at + 4].copy_from_slice(&(bytes.len() as i32).to_be_bytes());
                at += 4;
                out[at..at + bytes.len()].copy_from_slice(bytes);
                at += bytes.len();
            }
        }
    }
    Ok(at)
}

/// `Prototypes` body length: BINARY bytes, i64be address, one byte boolean.
pub(crate) fn prototype_body_len(bytes: Option<&[u8]>) -> Result<usize, ProjectError> {
    let mut total = 4 + 8 + 1;
    if let Some(b) = bytes {
        i32::try_from(b.len()).map_err(|_| ProjectError::Malformed("prototype.len"))?;
        total += b.len();
    }
    Ok(total)
}

/// Write the `Prototypes` body; the inverse of [`decode_prototype`].
pub(crate) fn encode_prototype(
    bytes: Option<&[u8]>,
    address: i64,
    in_delay_slot: bool,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = prototype_body_len(bytes)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("prototype.out"));
    }
    let mut at = 0usize;
    match bytes {
        None => {
            out[..4].copy_from_slice(&(-1i32).to_be_bytes());
            at = 4;
        }
        Some(b) => {
            out[..4].copy_from_slice(&(b.len() as i32).to_be_bytes());
            out[4..4 + b.len()].copy_from_slice(b);
            at = 4 + b.len();
        }
    }
    out[at..at + 8].copy_from_slice(&address.to_be_bytes());
    at += 8;
    out[at] = u8::from(in_delay_slot);
    Ok(at + 1)
}

/// `ContextTable` body length: one STRING field.
pub(crate) fn context_body_len(text: Option<&[u8]>) -> Result<usize, ProjectError> {
    let mut total = 4;
    if let Some(b) = text {
        i32::try_from(b.len()).map_err(|_| ProjectError::Malformed("context.len"))?;
        total += b.len();
    }
    Ok(total)
}

/// Write the `ContextTable` body; the inverse of [`decode_context`].
pub(crate) fn encode_context(text: Option<&[u8]>, out: &mut [u8]) -> Result<usize, ProjectError> {
    let need = context_body_len(text)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("context.out"));
    }
    match text {
        None => {
            out[..4].copy_from_slice(&(-1i32).to_be_bytes());
            Ok(4)
        }
        Some(b) => {
            out[..4].copy_from_slice(&(b.len() as i32).to_be_bytes());
            out[4..4 + b.len()].copy_from_slice(b);
            Ok(4 + b.len())
        }
    }
}
