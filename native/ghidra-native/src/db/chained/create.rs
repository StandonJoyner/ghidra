use super::*;

impl ChainedBuffer {
    /// Java `ChainedBuffer.getId`: the chain's first buffer id, which is what
    /// an indirect record stores in place of its body.
    pub fn buffer_id(&self) -> i32 {
        self.first_buffer_id
    }

    /// Create a chained buffer without XOR obfuscation.
    pub fn new(size: i32, mgr: &mut Bm) -> Result<Self, BmError> {
        Self::create(size, mgr)
    }

    /// Create a chained buffer using Java's single-node or indexed layout.
    pub fn create(size: i32, mgr: &mut Bm) -> Result<Self, BmError> {
        if size == 0 {
            return Err(BmError::illegal_arg("Zero length buffer not permitted"));
        }
        if size < 0 {
            return Err(BmError::illegal_arg(format!(
                "Maximum bufer size is {}; given size of {}",
                i32::MAX,
                size
            )));
        }

        let (id, mut buffer) = mgr.create_buffer()?;
        let data_space = mgr.buffer_size() - DATA_BASE_OFFSET_NONINDEXED as i32;
        if data_space <= 0 {
            let error = invalid_buffer();
            mgr.release_buffer(id, &buffer, true, true)?;
            return Err(error);
        }
        if size <= data_space {
            buffer.fill(0);
            buffer[NODE_TYPE_OFFSET] = NODE_TYPE_DATA;
            write_i32(
                &mut buffer,
                DATA_LENGTH_OFFSET,
                encode_data_length(size, false),
            )?;
            mgr.release_buffer(id, &buffer, true, false)?;
            return Ok(Self {
                size,
                first_buffer_id: id,
                use_xor_mask: false,
                index_buffer_id_table: Vec::new(),
                data_buffer_id_table: vec![id],
                indexes_per_buffer: 0,
                data_base_offset: DATA_BASE_OFFSET_NONINDEXED,
                data_space,
            });
        }

        Self::create_index(mgr, id, size, buffer, false)
    }

    pub(crate) fn create_index(
        mgr: &mut Bm,
        first_id: i32,
        size: i32,
        mut buffer: Vec<u8>,
        use_xor_mask: bool,
    ) -> Result<Self, BmError> {
        let (data_space, indexes_per_buffer, index_count, index_buffer_count) =
            index_layout(buffer.len(), size)?;
        let mut index_buffer_id_table = Vec::with_capacity(index_buffer_count);
        let mut current_id = first_id;
        // Java `createIndex` writes only the node type, the length field, the
        // next-id and the index slots of a page: a buffer recycled from the
        // free list keeps whatever the bytes past the last slot still hold, so
        // clearing the page here would change the saved file.
        buffer[NODE_TYPE_OFFSET] = NODE_TYPE_INDEX;
        write_i32(
            &mut buffer,
            DATA_LENGTH_OFFSET,
            encode_data_length(size, use_xor_mask),
        )?;
        write_i32(&mut buffer, NEXT_INDEX_ID_OFFSET, -1)?;

        let result: Result<(), BmError> = loop {
            for slot in 0..indexes_per_buffer as usize {
                if let Err(error) = write_i32(&mut buffer, INDEX_BASE_OFFSET + slot * 4, -1) {
                    mgr.release_buffer(current_id, &buffer, false, true)?;
                    return Err(error);
                }
            }
            index_buffer_id_table.push(current_id);
            if index_buffer_id_table.len() == index_buffer_count {
                mgr.release_buffer(current_id, &buffer, true, false)?;
                break Ok(());
            }

            let (next_id, mut next) = match mgr.create_buffer() {
                Ok(next) => next,
                Err(error) => {
                    // This fresh allocation has no Bm version node until its
                    // first dirty release. Clean release cannot unlock it.
                    let _ = mgr.release_buffer(current_id, &buffer, true, true);
                    return Err(error);
                }
            };
            // Java `appendIndexBuffer` writes only the type, the length field
            // and the next-id of the fresh page; its slots are written by the
            // caller. The page keeps the bytes Java would keep, so it is not
            // cleared here either.
            next[NODE_TYPE_OFFSET] = NODE_TYPE_INDEX;
            let init_result = (|| {
                write_i32(&mut next, DATA_LENGTH_OFFSET, -1)?;
                write_i32(&mut next, NEXT_INDEX_ID_OFFSET, -1)?;
                write_i32(&mut buffer, NEXT_INDEX_ID_OFFSET, next_id)
            })();
            if let Err(error) = init_result {
                mgr.release_buffer(next_id, &next, true, true)?;
                mgr.release_buffer(current_id, &buffer, false, true)?;
                return Err(error);
            }
            if let Err(error) = mgr.release_buffer(current_id, &buffer, true, false) {
                mgr.release_buffer(next_id, &next, true, true)?;
                return Err(error);
            }
            current_id = next_id;
            buffer = next;
        };
        result?;

        Ok(Self {
            size,
            first_buffer_id: first_id,
            use_xor_mask,
            index_buffer_id_table,
            data_buffer_id_table: vec![-1; index_count],
            indexes_per_buffer,
            data_base_offset: DATA_BASE_OFFSET_INDEXED,
            data_space,
        })
    }

    /// Open an existing data node or index-node chain without cancellation.
    pub fn open(mgr: &mut Bm, buffer_id: i32) -> Result<Self, BmError> {
        Self::open_with_cancel(mgr, buffer_id, &|| false)
    }

    /// Open an existing data node or index-node chain, checking cancellation
    /// while each index buffer is pinned. Every return path releases its pin.
    pub fn open_with_cancel(
        mgr: &mut Bm,
        buffer_id: i32,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self, BmError> {
        if cancel() {
            return Err(BmError::cancelled());
        }
        let first = match mgr.get_buffer(buffer_id) {
            Ok(buffer) => buffer,
            Err(error) => return Err(cancelled_or(cancel, error)),
        };
        let header = match decode_node_header(&first) {
            Ok(header) => header,
            Err(error) => {
                release_open_buffer(mgr, buffer_id, &first, cancel)?;
                return Err(cancelled_or(cancel, error));
            }
        };
        let size = header.data_length;
        if size <= 0 {
            release_open_buffer(mgr, buffer_id, &first, cancel)?;
            return Err(cancelled_or(cancel, invalid_buffer()));
        }
        match header.node_type {
            NODE_TYPE_DATA => {
                let data_space = first.len() as i32 - DATA_BASE_OFFSET_NONINDEXED as i32;
                if size > data_space {
                    release_open_buffer(mgr, buffer_id, &first, cancel)?;
                    return Err(cancelled_or(cancel, invalid_buffer()));
                }
                release_open_buffer(mgr, buffer_id, &first, cancel)?;
                if cancel() {
                    return Err(BmError::cancelled());
                }
                Ok(Self {
                    size,
                    first_buffer_id: buffer_id,
                    use_xor_mask: header.use_xor_mask,
                    index_buffer_id_table: Vec::new(),
                    data_buffer_id_table: vec![buffer_id],
                    indexes_per_buffer: 0,
                    data_base_offset: DATA_BASE_OFFSET_NONINDEXED,
                    data_space,
                })
            }
            NODE_TYPE_INDEX => Self::open_index(mgr, buffer_id, first, header, cancel),
            _ => unreachable!("decode_node_header validates the node type"),
        }
    }

    fn open_index(
        mgr: &mut Bm,
        buffer_id: i32,
        first: Vec<u8>,
        header: NodeHeader,
        cancel: &dyn Fn() -> bool,
    ) -> Result<Self, BmError> {
        let (data_space, indexes_per_buffer, index_count, index_buffer_count) =
            match index_layout(first.len(), header.data_length) {
                Ok(layout) => layout,
                Err(error) => {
                    release_open_buffer(mgr, buffer_id, &first, cancel)?;
                    return Err(cancelled_or(cancel, error));
                }
            };
        let mut index_buffer_id_table = Vec::with_capacity(index_buffer_count);
        let mut data_buffer_id_table = vec![0; index_count];
        let mut index_ids = HashSet::with_capacity(index_buffer_count);
        let mut data_ids = HashSet::with_capacity(index_count);
        let mut current = Some(first);
        let mut current_id = buffer_id;

        let result = (|| {
            let mut data_index = 0usize;
            for index_buffer in 0..index_buffer_count {
                if cancel() {
                    return Err(BmError::cancelled());
                }
                let bytes = current.as_ref().expect("current index buffer is locked");
                if bytes.first() != Some(&NODE_TYPE_INDEX)
                    || !index_ids.insert(current_id)
                    || (index_buffer > 0 && read_i32(bytes, DATA_LENGTH_OFFSET)? != -1)
                {
                    return Err(invalid_buffer());
                }
                index_buffer_id_table.push(current_id);
                let count =
                    (indexes_per_buffer as usize).min(data_buffer_id_table.len() - data_index);
                for slot in 0..count {
                    let id = read_i32(bytes, INDEX_BASE_OFFSET + slot * 4)?;
                    // A slot inside the used range may still name a node the owning chain has
                    // already released: the Java engine only rewrites a slot when it allocates
                    // the node (ChainedBuffer.addBuffer) and leaves the stale id behind when it
                    // shrinks, because it never reads the slot again once its in-memory table
                    // says -1. Such a slot is unallocated for everyone - the node is gone and
                    // the Java engine reads zeros from it - so a released id inside the range
                    // is treated as -1 here instead of being reported as corruption. An id
                    // outside the range is still corruption, because the Java engine would
                    // address it and fail.
                    let id = if id >= 0 && id < mgr.index_count() && !mgr.is_allocated(id) {
                        -1
                    } else {
                        id
                    };
                    if id < -1 || (id >= 0 && !data_ids.insert(id)) {
                        return Err(invalid_buffer());
                    }
                    data_buffer_id_table[data_index + slot] = id;
                }
                data_index += count;
                let next_id = read_i32(bytes, NEXT_INDEX_ID_OFFSET)?;
                if index_buffer + 1 == index_buffer_count {
                    if next_id != -1 {
                        return Err(invalid_buffer());
                    }
                    break;
                }
                if next_id < 0 || index_ids.contains(&next_id) {
                    return Err(invalid_buffer());
                }
                let bytes = current.take().expect("current index buffer is locked");
                release_open_buffer(mgr, current_id, &bytes, cancel)?;
                current_id = next_id;
                current = Some(mgr.get_buffer(current_id)?);
            }
            Ok(())
        })();
        if let Some(bytes) = current {
            release_open_buffer(mgr, current_id, &bytes, cancel)?;
        }
        result.map_err(|error| cancelled_or(cancel, error))?;
        if cancel() {
            return Err(BmError::cancelled());
        }

        for &id in &data_buffer_id_table {
            if cancel() {
                return Err(BmError::cancelled());
            }
            if id >= 0 && (!mgr.is_allocated(id) || index_ids.contains(&id)) {
                return Err(cancelled_or(cancel, invalid_buffer()));
            }
        }

        let chained = Self {
            size: header.data_length,
            first_buffer_id: buffer_id,
            use_xor_mask: header.use_xor_mask,
            index_buffer_id_table,
            data_buffer_id_table,
            indexes_per_buffer,
            data_base_offset: DATA_BASE_OFFSET_INDEXED,
            data_space,
        };
        chained
            .validate_layout()
            .map_err(|error| cancelled_or(cancel, error))?;
        if cancel() {
            return Err(BmError::cancelled());
        }
        Ok(chained)
    }

    fn validate_layout(&self) -> Result<(), BmError> {
        let expected_data_nodes = if self.index_buffer_id_table.is_empty() {
            1
        } else {
            ((self.size - 1) / self.data_space + 1) as usize
        };
        let expected_index_buffers = if self.index_buffer_id_table.is_empty() {
            0
        } else {
            (expected_data_nodes - 1) / self.indexes_per_buffer as usize + 1
        };
        if self.size <= 0
            || self.data_space <= 0
            || self.data_buffer_id_table.len() != expected_data_nodes
            || self.index_buffer_id_table.len() != expected_index_buffers
            || (!self.index_buffer_id_table.is_empty()
                && self.index_buffer_id_table[0] != self.first_buffer_id)
            || self.data_buffer_id_table.iter().any(|&id| id < -1)
        {
            return Err(invalid_buffer());
        }
        Ok(())
    }

    /// Maximum buffer count, including not-yet-allocated data-node slots.
    pub const fn buffer_count(&self) -> i32 {
        self.data_buffer_id_table.len() as i32 + self.index_buffer_id_table.len() as i32
    }
}
