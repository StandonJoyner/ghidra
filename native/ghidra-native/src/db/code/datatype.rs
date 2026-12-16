use super::*;

/* ---- LS-5b M2 datatype leaf codec -------------------------------------- *
 *
 * Six leaf row shapes, in table order: `Typedefs` (key "Typedef ID", 8
 * columns: LONG | SHORT | STRING | LONG | LONG | LONG | LONG | LONG),
 * `Pointers` (key "Pointer ID", 3 columns: LONG | LONG | BYTE),
 * `Arrays` (key "Array ID", 4 columns: LONG | INT | INT | LONG),
 * `Enumeration Data Types` (key "Enum ID", 8 columns: STRING | STRING |
 * LONG | BYTE | LONG | LONG | LONG | LONG),
 * `Enumeration Data Type Values` (key "Enum Value ID", 4 columns:
 * STRING | LONG | LONG | STRING), and `Built-in datatypes` (key
 * "Data Type ID", 3 columns: STRING | STRING | LONG). Same wire contract
 * as the other codecs: big-endian integers (SHORT = 2 bytes), STRING =
 * i32 len (-1 null) | bytes.
 */

/// One decoded `Typedefs` row (8 columns, schema version 2); the blob is
/// `None` for a null column. Body column order: Data Type ID, Flags,
/// Name, Category ID, Source Archive ID, Universal Data Type ID,
/// Source Sync Time, Last Change Time.
pub(crate) struct LeafTypedefFields<'a> {
    pub data_type_id: i64,
    pub flags: i16,
    pub name: Option<&'a [u8]>,
    pub category_id: i64,
    pub source_archive_id: i64,
    pub universal_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

pub(crate) fn decode_leaf_typedef(body: &[u8]) -> Result<LeafTypedefFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let data_type_id = r.i64("leaf_typedef.data_type_id")?;
    let flags_bytes = r.take(2, "leaf_typedef.flags")?;
    let flags = i16::from_be_bytes([flags_bytes[0], flags_bytes[1]]);
    let name = r.blob("leaf_typedef.name")?;
    let category_id = r.i64("leaf_typedef.category_id")?;
    let source_archive_id = r.i64("leaf_typedef.source_archive_id")?;
    let universal_data_type_id = r.i64("leaf_typedef.universal_data_type_id")?;
    let source_sync_time = r.i64("leaf_typedef.source_sync_time")?;
    let last_change_time = r.i64("leaf_typedef.last_change_time")?;
    r.finish("leaf_typedef.trailing")?;
    Ok(LeafTypedefFields {
        data_type_id,
        flags,
        name,
        category_id,
        source_archive_id,
        universal_data_type_id,
        source_sync_time,
        last_change_time,
    })
}

/// Field values for one `Typedefs` row; the inverse of
/// [`decode_leaf_typedef`].
pub(crate) struct LeafTypedefBody<'a> {
    pub data_type_id: i64,
    pub flags: i16,
    pub name: Option<&'a [u8]>,
    pub category_id: i64,
    pub source_archive_id: i64,
    pub universal_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

/// Exact body length of a `Typedefs` row, validating the i32 length prefix.
pub(crate) fn leaf_typedef_body_len(fields: &LeafTypedefBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 8 + 2 + 4 + 8 + 8 + 8 + 8 + 8;
    if let Some(bytes) = fields.name {
        i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("leaf_typedef.len"))?;
        total += bytes.len();
    }
    Ok(total)
}

/// Write the `Typedefs` body: i64be data type id, i16be flags, one STRING
/// field (`-1` for null), five i64be longs.
pub(crate) fn encode_leaf_typedef(
    fields: &LeafTypedefBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_typedef_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_typedef.out"));
    }
    let mut at = 0usize;
    out[at..at + 8].copy_from_slice(&fields.data_type_id.to_be_bytes());
    at += 8;
    out[at..at + 2].copy_from_slice(&fields.flags.to_be_bytes());
    at += 2;
    match fields.name {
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
    for value in [
        fields.category_id,
        fields.source_archive_id,
        fields.universal_data_type_id,
        fields.source_sync_time,
        fields.last_change_time,
    ] {
        out[at..at + 8].copy_from_slice(&value.to_be_bytes());
        at += 8;
    }
    Ok(at)
}

/// One decoded `Pointers` row (3 columns, schema version 2 PointerDBAdapterV2);
/// body column order: Data Type ID, Category ID, Length.
pub(crate) struct LeafPointerFields {
    pub data_type_id: i64,
    pub category_id: i64,
    pub length: u8,
}

pub(crate) fn decode_leaf_pointer(body: &[u8]) -> Result<LeafPointerFields, ProjectError> {
    let mut r = Reader::new(body);
    let data_type_id = r.i64("leaf_pointer.data_type_id")?;
    let category_id = r.i64("leaf_pointer.category_id")?;
    let length = r.u8("leaf_pointer.length")?;
    r.finish("leaf_pointer.trailing")?;
    Ok(LeafPointerFields {
        data_type_id,
        category_id,
        length,
    })
}

/// Field values for one `Pointers` row; the inverse of [`decode_leaf_pointer`].
pub(crate) struct LeafPointerBody {
    pub data_type_id: i64,
    pub category_id: i64,
    pub length: u8,
}

/// Exact body length of a `Pointers` row (fixed 17 bytes).
pub(crate) fn leaf_pointer_body_len(_fields: &LeafPointerBody) -> Result<usize, ProjectError> {
    Ok(8 + 8 + 1)
}

/// Write the `Pointers` body: two i64be longs and one byte length.
pub(crate) fn encode_leaf_pointer(
    fields: &LeafPointerBody,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_pointer_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_pointer.out"));
    }
    out[..8].copy_from_slice(&fields.data_type_id.to_be_bytes());
    out[8..16].copy_from_slice(&fields.category_id.to_be_bytes());
    out[16] = fields.length;
    Ok(17)
}

/// One decoded `Arrays` row (4 columns, schema version 1); body column
/// order: Data Type ID, Dimension, Length, Cat ID.
pub(crate) struct LeafArrayFields {
    pub data_type_id: i64,
    pub dimension: i32,
    pub length: i32,
    pub category_id: i64,
}

pub(crate) fn decode_leaf_array(body: &[u8]) -> Result<LeafArrayFields, ProjectError> {
    let mut r = Reader::new(body);
    let data_type_id = r.i64("leaf_array.data_type_id")?;
    let dimension = r.i32("leaf_array.dimension")?;
    let length = r.i32("leaf_array.length")?;
    let category_id = r.i64("leaf_array.category_id")?;
    r.finish("leaf_array.trailing")?;
    Ok(LeafArrayFields {
        data_type_id,
        dimension,
        length,
        category_id,
    })
}

/// Field values for one `Arrays` row; the inverse of [`decode_leaf_array`].
pub(crate) struct LeafArrayBody {
    pub data_type_id: i64,
    pub dimension: i32,
    pub length: i32,
    pub category_id: i64,
}

/// Exact body length of an `Arrays` row (fixed 24 bytes).
pub(crate) fn leaf_array_body_len(_fields: &LeafArrayBody) -> Result<usize, ProjectError> {
    Ok(8 + 4 + 4 + 8)
}

/// Write the `Arrays` body: i64be data type id, two i32be ints, i64be cat id.
pub(crate) fn encode_leaf_array(
    fields: &LeafArrayBody,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_array_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_array.out"));
    }
    let mut at = 0usize;
    out[at..at + 8].copy_from_slice(&fields.data_type_id.to_be_bytes());
    at += 8;
    out[at..at + 4].copy_from_slice(&fields.dimension.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.length.to_be_bytes());
    at += 4;
    out[at..at + 8].copy_from_slice(&fields.category_id.to_be_bytes());
    Ok(at + 8)
}

/// One decoded `Enumeration Data Types` row (8 columns, schema version 1);
/// blobs are `None` for null columns. Body column order: Name, Comment,
/// Category ID, Size, Source Archive ID, Source Data Type ID,
/// Source Sync Time, Last Change Time.
pub(crate) struct LeafEnumFields<'a> {
    pub name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub category_id: i64,
    pub size: u8,
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

pub(crate) fn decode_leaf_enum(body: &[u8]) -> Result<LeafEnumFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let name = r.blob("leaf_enum.name")?;
    let comment = r.blob("leaf_enum.comment")?;
    let category_id = r.i64("leaf_enum.category_id")?;
    let size = r.u8("leaf_enum.size")?;
    let source_archive_id = r.i64("leaf_enum.source_archive_id")?;
    let source_data_type_id = r.i64("leaf_enum.source_data_type_id")?;
    let source_sync_time = r.i64("leaf_enum.source_sync_time")?;
    let last_change_time = r.i64("leaf_enum.last_change_time")?;
    r.finish("leaf_enum.trailing")?;
    Ok(LeafEnumFields {
        name,
        comment,
        category_id,
        size,
        source_archive_id,
        source_data_type_id,
        source_sync_time,
        last_change_time,
    })
}

/// Field values for one `Enumeration Data Types` row; the inverse of
/// [`decode_leaf_enum`].
pub(crate) struct LeafEnumBody<'a> {
    pub name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub category_id: i64,
    pub size: u8,
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
}

/// Exact body length of an `Enumeration Data Types` row, validating the i32
/// length prefixes.
pub(crate) fn leaf_enum_body_len(fields: &LeafEnumBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 4 + 4 + 8 + 1 + 8 + 8 + 8 + 8;
    for blob in [fields.name, fields.comment] {
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("leaf_enum.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Enumeration Data Types` body: two STRING fields (`-1` for
/// null), i64be category id, one byte size, four i64be longs.
pub(crate) fn encode_leaf_enum(
    fields: &LeafEnumBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_enum_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_enum.out"));
    }
    let mut at = 0usize;
    for blob in [fields.name, fields.comment] {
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
    out[at..at + 8].copy_from_slice(&fields.category_id.to_be_bytes());
    at += 8;
    out[at] = fields.size;
    at += 1;
    for value in [
        fields.source_archive_id,
        fields.source_data_type_id,
        fields.source_sync_time,
        fields.last_change_time,
    ] {
        out[at..at + 8].copy_from_slice(&value.to_be_bytes());
        at += 8;
    }
    Ok(at)
}

/// One decoded `Enumeration Data Type Values` row (4 columns, schema
/// version 1); blobs are `None` for null columns. Body column order:
/// Name, Value, Enum ID, Comment.
pub(crate) struct LeafEnumValueFields<'a> {
    pub name: Option<&'a [u8]>,
    pub value: i64,
    pub enum_id: i64,
    pub comment: Option<&'a [u8]>,
}

pub(crate) fn decode_leaf_enum_value(body: &[u8]) -> Result<LeafEnumValueFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let name = r.blob("leaf_enum_value.name")?;
    let value = r.i64("leaf_enum_value.value")?;
    let enum_id = r.i64("leaf_enum_value.enum_id")?;
    let comment = r.blob("leaf_enum_value.comment")?;
    r.finish("leaf_enum_value.trailing")?;
    Ok(LeafEnumValueFields {
        name,
        value,
        enum_id,
        comment,
    })
}

/// Field values for one `Enumeration Data Type Values` row; the inverse of
/// [`decode_leaf_enum_value`].
pub(crate) struct LeafEnumValueBody<'a> {
    pub name: Option<&'a [u8]>,
    pub value: i64,
    pub enum_id: i64,
    pub comment: Option<&'a [u8]>,
}

/// Exact body length of an `Enumeration Data Type Values` row, validating
/// the i32 length prefixes.
pub(crate) fn leaf_enum_value_body_len(
    fields: &LeafEnumValueBody<'_>,
) -> Result<usize, ProjectError> {
    let mut total = 4 + 8 + 8 + 4;
    for blob in [fields.name, fields.comment] {
        if let Some(bytes) = blob {
            i32::try_from(bytes.len())
                .map_err(|_| ProjectError::Malformed("leaf_enum_value.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Enumeration Data Type Values` body: STRING field (`-1` for
/// null), i64be value, i64be enum id, STRING field (`-1` for null).
pub(crate) fn encode_leaf_enum_value(
    fields: &LeafEnumValueBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_enum_value_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_enum_value.out"));
    }
    let mut at = 0usize;
    match fields.name {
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
    out[at..at + 8].copy_from_slice(&fields.value.to_be_bytes());
    at += 8;
    out[at..at + 8].copy_from_slice(&fields.enum_id.to_be_bytes());
    at += 8;
    match fields.comment {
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
    Ok(at)
}

/// One decoded `Built-in datatypes` row (3 columns, schema version 0);
/// blobs are `None` for null columns. Body column order: Name,
/// Class Name, Category ID.
pub(crate) struct LeafBuiltinFields<'a> {
    pub name: Option<&'a [u8]>,
    pub class_name: Option<&'a [u8]>,
    pub category_id: i64,
}

pub(crate) fn decode_leaf_builtin(body: &[u8]) -> Result<LeafBuiltinFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let name = r.blob("leaf_builtin.name")?;
    let class_name = r.blob("leaf_builtin.class_name")?;
    let category_id = r.i64("leaf_builtin.category_id")?;
    r.finish("leaf_builtin.trailing")?;
    Ok(LeafBuiltinFields {
        name,
        class_name,
        category_id,
    })
}

/// Field values for one `Built-in datatypes` row; the inverse of
/// [`decode_leaf_builtin`].
pub(crate) struct LeafBuiltinBody<'a> {
    pub name: Option<&'a [u8]>,
    pub class_name: Option<&'a [u8]>,
    pub category_id: i64,
}

/// Exact body length of a `Built-in datatypes` row, validating the i32
/// length prefixes.
pub(crate) fn leaf_builtin_body_len(fields: &LeafBuiltinBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 4 + 4 + 8;
    for blob in [fields.name, fields.class_name] {
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("leaf_builtin.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Built-in datatypes` body: two STRING fields (`-1` for null),
/// i64be category id.
pub(crate) fn encode_leaf_builtin(
    fields: &LeafBuiltinBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = leaf_builtin_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("leaf_builtin.out"));
    }
    let mut at = 0usize;
    for blob in [fields.name, fields.class_name] {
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
    out[at..at + 8].copy_from_slice(&fields.category_id.to_be_bytes());
    Ok(at + 8)
}
