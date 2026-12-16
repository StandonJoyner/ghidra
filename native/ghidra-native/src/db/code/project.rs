use super::*;

/// One `Comment History` row (LS-2b M2): the seven columns in schema order.
/// `data`/`user` are STRING columns; `None` is null, `Some(&[])` is empty.
pub(crate) struct HistoryFields<'a> {
    pub address: i64,
    pub comment_type: u8,
    pub pos1: i32,
    pub pos2: i32,
    pub data: Option<&'a [u8]>,
    pub user: Option<&'a [u8]>,
    pub date: i64,
}

pub(crate) fn decode_history(body: &[u8]) -> Result<HistoryFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let address = r.i64("history.address")?;
    let comment_type = r.u8("history.comment_type")?;
    let pos1 = r.i32("history.pos1")?;
    let pos2 = r.i32("history.pos2")?;
    let data = r.blob("history.data")?;
    let user = r.blob("history.user")?;
    let date = r.i64("history.date")?;
    r.finish("history.trailing")?;
    Ok(HistoryFields {
        address,
        comment_type,
        pos1,
        pos2,
        data,
        user,
        date,
    })
}

/// Field values for one `Comment History` row; the inverse of [`decode_history`].
pub(crate) struct HistoryBody<'a> {
    pub address: i64,
    pub comment_type: u8,
    pub pos1: i32,
    pub pos2: i32,
    pub data: Option<&'a [u8]>,
    pub user: Option<&'a [u8]>,
    pub date: i64,
}

/// Exact body length of a `Comment History` row, validating the i32 length prefix.
pub(crate) fn history_body_len(fields: &HistoryBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 8 + 1 + 4 + 4 + 8;
    for blob in [fields.data, fields.user] {
        total += 4;
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("history.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Comment History` body: i64be address, one byte type, two i32be
/// positions, two STRING fields (`-1` for null), i64be date.
pub(crate) fn encode_history(
    fields: &HistoryBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = history_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("history.out"));
    }
    let mut at = 0usize;
    out[at..at + 8].copy_from_slice(&fields.address.to_be_bytes());
    at += 8;
    out[at] = fields.comment_type;
    at += 1;
    out[at..at + 4].copy_from_slice(&fields.pos1.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.pos2.to_be_bytes());
    at += 4;
    for blob in [fields.data, fields.user] {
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
    out[at..at + 8].copy_from_slice(&fields.date.to_be_bytes());
    at += 8;
    Ok(at)
}
