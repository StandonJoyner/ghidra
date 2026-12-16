use super::*;

/* ------------------------------------------------------------------ *
 * C2h: kernel-derived mirror metadata (FileBytes layers + mapped subs)
 * ------------------------------------------------------------------ */

pub(crate) const NATIVE_KEY_LONG: u8 = 3;
pub(crate) const V3_SUB_SCHEMA: [u8; 6] = [3, 0, 3, 3, 2, 3];
pub(crate) const FILE_BYTES_SCHEMA: [u8; 5] = [4, 3, 3, 5, 5];

/// One V3 sub-block row, decoded from its 37-byte body.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SubRowV3 {
    parent_id: i64,
    kind: u8,
    length: i64,
    start_offset: i64,
    data1: i32,
    data2: i64,
}

/// The `FileBytes` layer arrays of one FileBytes row.
#[derive(Clone, Debug, Default)]
pub(crate) struct FileBytesLayers {
    original: Vec<i32>,
    layered: Vec<i32>,
}

pub(crate) fn be_i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_be_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

pub(crate) fn be_i64_at(bytes: &[u8], at: usize) -> Option<i64> {
    Some(i64::from_be_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

pub(crate) fn parse_sub_row_v3(body: &[u8]) -> Option<SubRowV3> {
    if body.len() != 37 {
        return None;
    }
    let kind = *body.get(8)?;
    Some(SubRowV3 {
        parent_id: be_i64_at(body, 0)?,
        kind,
        length: be_i64_at(body, 9)?,
        start_offset: be_i64_at(body, 17)?,
        data1: be_i32_at(body, 25)?,
        data2: be_i64_at(body, 29)?,
    })
}

pub(crate) fn skip_be_string(body: &[u8], at: usize) -> Option<usize> {
    let len = be_i32_at(body, at)?;
    if len < 0 {
        return Some(at + 4);
    }
    (at + 4)
        .checked_add(len as usize)
        .filter(|end| *end <= body.len())
}

/// Read a binary field: BE4 length (`-1` = NULL) followed by the bytes.
pub(crate) fn read_binary_field(body: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let len = be_i32_at(body, at)?;
    if len < 0 {
        return Some((&[], at + 4));
    }
    let start = at + 4;
    let end = start.checked_add(len as usize)?;
    Some((body.get(start..end)?, end))
}

/// Java `BinaryCodedField` holding an `int[]`: type byte 4, null flag byte
/// (`-1` when null), then BIG-ENDIAN ints. An empty or absent field is an
/// empty array; any other type/shape is not decodable here.
pub(crate) fn parse_binary_int_array(bytes: &[u8]) -> Option<Vec<i32>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if bytes.len() < 2 || bytes[0] != 4 {
        return None;
    }
    if (bytes[1] as i8) < 0 {
        return Some(Vec::new());
    }
    let payload = &bytes[2..];
    if payload.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(payload.len() / 4);
    for chunk in payload.chunks_exact(4) {
        out.push(i32::from_be_bytes(chunk.try_into().ok()?));
    }
    Some(out)
}

pub(crate) fn parse_file_bytes_row(body: &[u8]) -> Option<FileBytesLayers> {
    // String name, Long file offset, Long length, Binary original ids,
    // Binary layered ids.
    let after_name = skip_be_string(body, 0)?;
    let after_longs = after_name.checked_add(16)?;
    if after_longs > body.len() {
        return None;
    }
    let (original, next) = read_binary_field(body, after_longs)?;
    let (layered, _) = read_binary_field(body, next)?;
    Some(FileBytesLayers {
        original: parse_binary_int_array(original)?,
        layered: parse_binary_int_array(layered)?,
    })
}

pub(crate) fn read_i32_args(ptr: *const i32, len: i32, what: &str) -> Result<Vec<i32>, i32> {
    if len < 0 {
        return Err(illegal_arg(&format!("negative {what} length {len}")));
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if ptr.is_null() {
        return Err(illegal_arg(&format!("null {what} pointer")));
    }
    if ptr as usize % std::mem::align_of::<i32>() != 0 {
        return Err(illegal_arg(&format!("misaligned {what} pointer")));
    }
    // Safety: non-null, aligned, and the caller passes `len` readable ints.
    Ok(unsafe { slice::from_raw_parts(ptr, len as usize) }.to_vec())
}

pub(crate) fn read_table_rows(
    bm: u64,
    root: i32,
    schema_version: u8,
    field_types: &[u8],
) -> Result<Vec<(i64, Vec<u8>)>, i32> {
    if root < 0 {
        return Ok(Vec::new());
    }
    let fixed_length = crate::db::ffi_table::parse_schema(NATIVE_KEY_LONG, field_types)?;
    let table = table::open_table_typed(
        bm,
        root,
        schema_version,
        field_types,
        fixed_length,
        NATIVE_KEY_LONG,
    )?;
    let rows = scan_table_rows(table);
    let _ = table::dispose_table(table);
    rows
}

pub(crate) fn scan_table_rows(table: u64) -> Result<Vec<(i64, Vec<u8>)>, i32> {
    let cursor = table::open_cursor(
        table,
        Bounds {
            min_key: i64::MIN,
            max_key: i64::MAX,
            start_key: i64::MIN,
            start_inclusive: true,
        },
    )?;
    let mut rows = Vec::new();
    loop {
        let page = table::next_page(cursor, Direction::Forward, 4096)?;
        let mut at = 0usize;
        for _ in 0..page.count {
            let key = be_i64_at(&page.bytes, at).ok_or(GN_MEM_ILLEGAL_ARG)?;
            let len = be_i32_at(&page.bytes, at + 8).ok_or(GN_MEM_ILLEGAL_ARG)?;
            if len < 0 {
                return Err(GN_MEM_ILLEGAL_ARG);
            }
            let body_start = at + 12;
            let body_end = body_start
                .checked_add(len as usize)
                .filter(|end| *end <= page.bytes.len())
                .ok_or(GN_MEM_ILLEGAL_ARG)?;
            rows.push((key, page.bytes[body_start..body_end].to_vec()));
            at = body_end;
        }
        if !page.has_more {
            break;
        }
    }
    let _ = table::close_cursor(cursor);
    Ok(rows)
}

pub(crate) fn block_sub_rows(bm: u64, sources: &MemSources, block_id: i32) -> Result<Vec<SubRowV3>, i32> {
    let rows = read_table_rows(bm, sources.subs_root, 3, &V3_SUB_SCHEMA)?;
    let mut out = Vec::new();
    for (_, body) in rows {
        let row = parse_sub_row_v3(&body).ok_or(GN_MEM_ILLEGAL_ARG)?;
        if row.parent_id == i64::from(block_id) {
            out.push(row);
        }
    }
    Ok(out)
}

pub(crate) fn read_file_bytes_table(
    bm: u64,
    sources: &MemSources,
) -> Result<HashMap<i32, FileBytesLayers>, i32> {
    let rows = read_table_rows(bm, sources.file_bytes_root, 0, &FILE_BYTES_SCHEMA)?;
    let mut out = HashMap::new();
    for (key, body) in rows {
        let layers = parse_file_bytes_row(&body).ok_or(GN_MEM_ILLEGAL_ARG)?;
        let id = i32::try_from(key).map_err(|_| GN_MEM_ILLEGAL_ARG)?;
        out.insert(id, layers);
    }
    Ok(out)
}

/// Turn an encoded source address from a mapped sub-block row into the Java
/// space offset + space id pair `GnMemMappedSub` carries.
pub(crate) fn mapped_source(sources: &MemSources, encoded: i64) -> Option<(i64, u32)> {
    let store = sources.address_map.as_ref()?;
    let decoded = store.decode(encoded).ok()?;
    let rank_space = |rank: i32| -> Option<u32> {
        let index = usize::try_from(rank).ok()?;
        u32::try_from(*sources.space_ids.get(index)?).ok()
    };
    let special =
        |index: usize| -> Option<u32> { u32::try_from(*sources.special_ids.get(index)?).ok() };
    match decoded.kind {
        address_map::KIND_OLD => {
            // AddressFactory.oldGetAddressFromLong: space id in the top 16
            // bits, offset in the low 32.
            let space = ((encoded >> 48) as i32) as u32;
            let offset = encoded & 0xffff_ffff;
            Some((offset, space))
        }
        address_map::KIND_ABSOLUTE => {
            let base = store.bases.get(usize::try_from(decoded.base_index).ok()?)?;
            Some((
                base.offset.wrapping_add(decoded.offset),
                rank_space(base.rank)?,
            ))
        }
        address_map::KIND_RELOCATABLE => {
            let base = store.bases.get(usize::try_from(decoded.base_index).ok()?)?;
            Some((
                base.offset.wrapping_add(decoded.offset),
                rank_space(base.rank)?,
            ))
        }
        address_map::KIND_VARIABLE => Some((decoded.offset, special(0)?)),
        address_map::KIND_REGISTER => Some((decoded.offset, special(1)?)),
        address_map::KIND_STACK => Some((decoded.offset, special(2)?)),
        address_map::KIND_EXTERNAL => Some((decoded.offset, special(3)?)),
        address_map::KIND_HASH => Some((decoded.offset, special(4)?)),
        address_map::KIND_NO_ADDRESS => {
            if decoded.flags & address_map::DECODE_FLAG_EXT_FROM != 0 {
                Some((0, special(6)?))
            } else {
                Some((0, special(5)?))
            }
        }
        _ => None,
    }
}

pub(crate) fn derive_mapped_records(
    rows: &[SubRowV3],
    sources: &MemSources,
    block_id: i32,
) -> Vec<GnMemMappedSub> {
    let mut out = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if row.kind > 1 {
            continue;
        }
        let Some((source_base, source_space_id)) = mapped_source(sources, row.data2) else {
            continue;
        };
        let record = GnMemMappedSub {
            kind: u32::from(row.kind),
            flags: 0,
            block_id,
            sub_index: i32::try_from(index).unwrap_or(i32::MAX),
            sub_offset: row.start_offset,
            sub_length: row.length,
            source_base,
            source_space_id,
            mapping_scheme: if row.kind == 1 { row.data1 as u32 } else { 0 },
            length_bits: if row.kind == 0 { row.length } else { 0 },
            reserved: 0,
        };
        if validate_record(&record).is_ok() {
            out.push(record);
        }
    }
    out
}

pub(crate) fn derive_file_bytes_records(
    bm: u64,
    rows: &[SubRowV3],
    used_originals: &BTreeSet<i32>,
    sources: &MemSources,
) -> Vec<GnMemFileBytesChain> {
    if used_originals.is_empty() {
        return Vec::new();
    }
    // FileBytes ids in the order the block's sub-block rows first name them.
    // The V3 row's data1 is the FileBytes id for kind 4.
    let mut file_bytes_ids: Vec<i32> = Vec::new();
    for row in rows {
        if row.kind == 4 && row.data1 >= 0 && !file_bytes_ids.contains(&row.data1) {
            file_bytes_ids.push(row.data1);
        }
    }
    if file_bytes_ids.is_empty() {
        return Vec::new();
    }
    let layers = match read_file_bytes_table(bm, sources) {
        Ok(layers) => layers,
        Err(_) => return Vec::new(),
    };
    let mut records = Vec::new();
    for file_bytes_id in file_bytes_ids {
        let Some(layers) = layers.get(&file_bytes_id) else {
            continue;
        };
        let count = layers.original.len().min(layers.layered.len());
        for layer in 0..count {
            let original = layers.original[layer];
            if !used_originals.contains(&original) {
                continue;
            }
            let layered = layers.layered[layer];
            if original < 0 || layered < 0 {
                continue;
            }
            // `layer_size` is the real length of both chains; a chain that is
            // not open here means the push cannot describe this image, so the
            // derived set is abandoned (the image's own open records the
            // chain as unavailable and reads report -13).
            let Ok(layer_size) = chain_length(bm, original) else {
                return Vec::new();
            };
            records.push(GnMemFileBytesChain {
                layer: records.len() as i32,
                original_chain_id: original,
                layered_chain_id: layered,
                layer_size,
            });
        }
    }
    records
}

pub(crate) fn derive_committed_image(
    bm: u64,
    block_id: i32,
    image_epoch: u64,
    file_bytes: bool,
    mapped: bool,
    used_originals: &BTreeSet<i32>,
) {
    let sources = {
        let registry = stores();
        registry.get(&bm).and_then(|store| store.sources.clone())
    };
    let Some(sources) = sources else {
        return;
    };
    let rows = match block_sub_rows(bm, &sources, block_id) {
        Ok(rows) => rows,
        Err(_) => return,
    };
    if file_bytes {
        let records = derive_file_bytes_records(bm, &rows, used_originals, &sources);
        if !records.is_empty() && records.len() <= MAX_FILE_BYTES_LAYERS {
            let _ = set_file_bytes_chains_at(
                bm,
                block_id,
                records.as_ptr(),
                records.len() as i32,
                Some(image_epoch),
            );
        }
    }
    if mapped {
        let records = derive_mapped_records(&rows, &sources, block_id);
        let mut registry = stores();
        if let Some(store) = registry.get_mut(&bm) {
            if store.image_epoch.get(&block_id) == Some(&image_epoch) && !records.is_empty() {
                store.mapped.insert(block_id, records);
                store.generation = store.generation.wrapping_add(1);
            }
        }
    }
}
