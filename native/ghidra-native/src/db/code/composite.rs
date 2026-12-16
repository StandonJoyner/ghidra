use super::*;

/* ---- LS-5a M2 datatype first leg --------------------------------------- *
 *
 * Three row shapes for the datatype slice, in schema order: `ParentChild`
 * (key "KEY": Parent ID, Child ID — both LONG, a pure 16-byte scalar body),
 * `Category` (key "Category ID": Name STRING, Parent ID LONG), and
 * `ArchiveIDs` (key "Archive ID": Domain File ID STRING, Name STRING,
 * Type BYTE, Last Sync Time LONG, Dirty Flag BOOLEAN). Same wire contract
 * as the other codecs above: big-endian integers, STRING = i32 len
 * (-1 null) | bytes, BOOLEAN = one byte.
 */

/// Decode a `ParentChild` body into `(parent, child)`.
pub(crate) fn decode_parent(body: &[u8]) -> Result<(i64, i64), ProjectError> {
    let mut r = Reader::new(body);
    let parent = r.i64("parent.parent_id")?;
    let child = r.i64("parent.child_id")?;
    r.finish("parent.trailing")?;
    Ok((parent, child))
}

/// Write the `ParentChild` body: parent (i64be) followed by child (i64be).
pub(crate) fn encode_parent(
    parent: i64,
    child: i64,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    if out.len() < 16 {
        return Err(ProjectError::MalformedOut("parent.out"));
    }
    out[..8].copy_from_slice(&parent.to_be_bytes());
    out[8..16].copy_from_slice(&child.to_be_bytes());
    Ok(16)
}

/// One decoded `Category` row; `name` is `None` for a null column.
pub(crate) struct CategoryFields<'a> {
    pub name: Option<&'a [u8]>,
    pub parent: i64,
}

pub(crate) fn decode_category(body: &[u8]) -> Result<CategoryFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let name = r.blob("category.name")?;
    let parent = r.i64("category.parent")?;
    r.finish("category.trailing")?;
    Ok(CategoryFields { name, parent })
}

/// Field values for one `Category` row; the inverse of [`decode_category`].
pub(crate) struct CategoryBody<'a> {
    pub name: Option<&'a [u8]>,
    pub parent: i64,
}

/// Exact body length of a `Category` row, validating the i32 length prefix.
pub(crate) fn category_body_len(fields: &CategoryBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 4 + 8;
    if let Some(bytes) = fields.name {
        i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("category.len"))?;
        total += bytes.len();
    }
    Ok(total)
}

/// Write the `Category` body: one STRING field (`-1` for null), i64be parent.
pub(crate) fn encode_category(
    fields: &CategoryBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = category_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("category.out"));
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
    out[at..at + 8].copy_from_slice(&fields.parent.to_be_bytes());
    Ok(at + 8)
}

/// One decoded `ArchiveIDs` row; blobs are `None` for null columns.
pub(crate) struct ArchiveFields<'a> {
    pub domain: Option<&'a [u8]>,
    pub name: Option<&'a [u8]>,
    pub type_b: u8,
    pub last_sync: i64,
    pub dirty: bool,
}

pub(crate) fn decode_archive(body: &[u8]) -> Result<ArchiveFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let domain = r.blob("archive.domain_file_id")?;
    let name = r.blob("archive.name")?;
    let type_b = r.u8("archive.type")?;
    let last_sync = r.i64("archive.last_sync_time")?;
    let dirty = r.u8("archive.dirty_flag")?;
    r.finish("archive.trailing")?;
    // Lenient like `decode_prototype`: Java writes 0/1, but any nonzero byte
    // is accepted as true rather than rejecting the whole body.
    Ok(ArchiveFields {
        domain,
        name,
        type_b,
        last_sync,
        dirty: dirty != 0,
    })
}

/// Field values for one `ArchiveIDs` row; the inverse of [`decode_archive`].
pub(crate) struct ArchiveBody<'a> {
    pub domain: Option<&'a [u8]>,
    pub name: Option<&'a [u8]>,
    pub type_b: u8,
    pub last_sync: i64,
    pub dirty: bool,
}

/// Exact body length of an `ArchiveIDs` row, validating the i32 length prefixes.
pub(crate) fn archive_body_len(fields: &ArchiveBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 1 + 8 + 1;
    for blob in [fields.domain, fields.name] {
        total += 4;
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("archive.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `ArchiveIDs` body: two STRING fields (`-1` for null), one byte
/// type, i64be last sync time, one byte boolean dirty flag.
pub(crate) fn encode_archive(
    fields: &ArchiveBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = archive_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("archive.out"));
    }
    let mut at = 0usize;
    for blob in [fields.domain, fields.name] {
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
    out[at] = fields.type_b;
    at += 1;
    out[at..at + 8].copy_from_slice(&fields.last_sync.to_be_bytes());
    at += 8;
    out[at] = u8::from(fields.dirty);
    Ok(at + 1)
}

/// One decoded `Composite Data Types` row (13 columns, schema version 6);
/// blobs are `None` for null columns. Body column order: Name, Comment,
/// Is Union, Category ID, Length, Alignment, Number Of Components,
/// Source Archive ID, Source Data Type ID, Source Sync Time,
/// Last Change Time, Pack, MinAlign.
pub(crate) struct CompositeFields<'a> {
    pub name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub is_union: bool,
    pub category_id: i64,
    pub length: i32,
    pub alignment: i32,
    pub num_components: i32,
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
    pub pack: i32,
    pub min_align: i32,
}

pub(crate) fn decode_composite(body: &[u8]) -> Result<CompositeFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let name = r.blob("composite.name")?;
    let comment = r.blob("composite.comment")?;
    let is_union = r.u8("composite.is_union")?;
    let category_id = r.i64("composite.category_id")?;
    let length = r.i32("composite.length")?;
    let alignment = r.i32("composite.alignment")?;
    let num_components = r.i32("composite.num_components")?;
    let source_archive_id = r.i64("composite.source_archive_id")?;
    let source_data_type_id = r.i64("composite.source_data_type_id")?;
    let source_sync_time = r.i64("composite.source_sync_time")?;
    let last_change_time = r.i64("composite.last_change_time")?;
    let pack = r.i32("composite.pack")?;
    let min_align = r.i32("composite.min_align")?;
    r.finish("composite.trailing")?;
    // Lenient like `decode_prototype`: Java writes 0/1, but any nonzero byte
    // is accepted as true rather than rejecting the whole body.
    Ok(CompositeFields {
        name,
        comment,
        is_union: is_union != 0,
        category_id,
        length,
        alignment,
        num_components,
        source_archive_id,
        source_data_type_id,
        source_sync_time,
        last_change_time,
        pack,
        min_align,
    })
}

/// Field values for one `Composite Data Types` row; the inverse of
/// [`decode_composite`]. Note: the fixed part of this body is
/// 1+8+4+4+4+8+8+8+8+4+4 = 61 bytes (the task spec's "69" does not match
/// its own column list; 61 is the sum of the Java schema's field widths).
pub(crate) struct CompositeBody<'a> {
    pub name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub is_union: bool,
    pub category_id: i64,
    pub length: i32,
    pub alignment: i32,
    pub num_components: i32,
    pub source_archive_id: i64,
    pub source_data_type_id: i64,
    pub source_sync_time: i64,
    pub last_change_time: i64,
    pub pack: i32,
    pub min_align: i32,
}

/// Exact body length of a `Composite Data Types` row, validating the i32
/// length prefixes.
pub(crate) fn composite_body_len(fields: &CompositeBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 4 + 4 + 1 + 8 + 4 + 4 + 4 + 8 + 8 + 8 + 8 + 4 + 4;
    for blob in [fields.name, fields.comment] {
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("composite.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Composite Data Types` body: two STRING fields (`-1` for
/// null), one byte boolean, i64be category id, three i32be ints, four
/// i64be longs, two i32be ints.
pub(crate) fn encode_composite(
    fields: &CompositeBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = composite_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("composite.out"));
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
    out[at] = u8::from(fields.is_union);
    at += 1;
    out[at..at + 8].copy_from_slice(&fields.category_id.to_be_bytes());
    at += 8;
    out[at..at + 4].copy_from_slice(&fields.length.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.alignment.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.num_components.to_be_bytes());
    at += 4;
    out[at..at + 8].copy_from_slice(&fields.source_archive_id.to_be_bytes());
    at += 8;
    out[at..at + 8].copy_from_slice(&fields.source_data_type_id.to_be_bytes());
    at += 8;
    out[at..at + 8].copy_from_slice(&fields.source_sync_time.to_be_bytes());
    at += 8;
    out[at..at + 8].copy_from_slice(&fields.last_change_time.to_be_bytes());
    at += 8;
    out[at..at + 4].copy_from_slice(&fields.pack.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.min_align.to_be_bytes());
    Ok(at + 4)
}

/// One decoded `Component Data Types` row (7 columns, schema version 0);
/// blobs are `None` for null columns. Body column order: Parent, Offset,
/// Data Type ID, Field Name, Comment, Component Size, Ordinal.
pub(crate) struct ComponentFields<'a> {
    pub parent: i64,
    pub offset: i32,
    pub data_type_id: i64,
    pub field_name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub size: i32,
    pub ordinal: i32,
}

pub(crate) fn decode_component(body: &[u8]) -> Result<ComponentFields<'_>, ProjectError> {
    let mut r = Reader::new(body);
    let parent = r.i64("component.parent")?;
    let offset = r.i32("component.offset")?;
    let data_type_id = r.i64("component.data_type_id")?;
    let field_name = r.blob("component.field_name")?;
    let comment = r.blob("component.comment")?;
    let size = r.i32("component.size")?;
    let ordinal = r.i32("component.ordinal")?;
    r.finish("component.trailing")?;
    Ok(ComponentFields {
        parent,
        offset,
        data_type_id,
        field_name,
        comment,
        size,
        ordinal,
    })
}

/// Field values for one `Component Data Types` row; the inverse of
/// [`decode_component`].
pub(crate) struct ComponentBody<'a> {
    pub parent: i64,
    pub offset: i32,
    pub data_type_id: i64,
    pub field_name: Option<&'a [u8]>,
    pub comment: Option<&'a [u8]>,
    pub size: i32,
    pub ordinal: i32,
}

/// Exact body length of a `Component Data Types` row, validating the i32
/// length prefixes.
pub(crate) fn component_body_len(fields: &ComponentBody<'_>) -> Result<usize, ProjectError> {
    let mut total = 8 + 4 + 8 + 4 + 4 + 4 + 4;
    for blob in [fields.field_name, fields.comment] {
        if let Some(bytes) = blob {
            i32::try_from(bytes.len()).map_err(|_| ProjectError::Malformed("component.len"))?;
            total += bytes.len();
        }
    }
    Ok(total)
}

/// Write the `Component Data Types` body: i64be parent, i32be offset,
/// i64be data type id, two STRING fields (`-1` for null), two i32be ints.
pub(crate) fn encode_component(
    fields: &ComponentBody<'_>,
    out: &mut [u8],
) -> Result<usize, ProjectError> {
    let need = component_body_len(fields)?;
    if out.len() < need {
        return Err(ProjectError::MalformedOut("component.out"));
    }
    let mut at = 0usize;
    out[at..at + 8].copy_from_slice(&fields.parent.to_be_bytes());
    at += 8;
    out[at..at + 4].copy_from_slice(&fields.offset.to_be_bytes());
    at += 4;
    out[at..at + 8].copy_from_slice(&fields.data_type_id.to_be_bytes());
    at += 8;
    for blob in [fields.field_name, fields.comment] {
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
    out[at..at + 4].copy_from_slice(&fields.size.to_be_bytes());
    at += 4;
    out[at..at + 4].copy_from_slice(&fields.ordinal.to_be_bytes());
    Ok(at + 4)
}
