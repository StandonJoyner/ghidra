use super::*;

impl ChainedBuffer {
    /// Create a chain using Java's single-node or indexed layout, carrying the
    /// XOR bit into the length field and into the mask fill of a single node.
    pub fn create_with_xor(size: i32, mgr: &mut Bm, use_xor_mask: bool) -> Result<Self, BmError> {
        if !use_xor_mask {
            return Self::create(size, mgr);
        }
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
                encode_data_length(size, true),
            )?;
            // Java `initializeAllocatedBuffer` masks `min(size, dataSpace)` bytes.
            let mask_len = size.min(data_space) as usize;
            let start = DATA_BASE_OFFSET_NONINDEXED;
            for (offset, byte) in buffer[start..start + mask_len].iter_mut().enumerate() {
                *byte = XOR_MASK_BYTES[offset % XOR_MASK_BYTES.len()];
            }
            mgr.release_buffer(id, &buffer, true, false)?;
            return Ok(Self {
                size,
                first_buffer_id: id,
                use_xor_mask: true,
                index_buffer_id_table: Vec::new(),
                data_buffer_id_table: vec![id],
                indexes_per_buffer: 0,
                data_base_offset: DATA_BASE_OFFSET_NONINDEXED,
                data_space,
            });
        }

        Self::create_index(mgr, id, size, buffer, true)
    }

    /// Java `ChainedBuffer.setSize`: grow or shrink in place.
    ///
    /// The kernel owns the id tables, so no handle is closed and no page is
    /// re-read: every structural step below is applied to the nodes directly.
    pub fn set_size(
        &mut self,
        mgr: &mut Bm,
        new_size: i32,
        preserve_data: bool,
    ) -> Result<(), BmError> {
        // Deliberate divergence from the Java implementation: Java's `setSize(0)` reaches
        // `shrink(0, ...)` and succeeds, leaving a zero length chain that the same object
        // can no longer be opened from (the constructor and `create` reject a zero length
        // chain). The kernel keeps the constructor's rule here, because a zero length chain
        // has no meaning in this format and no product code asks for one (the shared test
        // case set does not either); the divergence is pinned by
        // `ChainedBufferNativeDifferentialTest.testKnownDivergenceOnZeroLengthSetSize`.
        if new_size == 0 {
            return Err(BmError::illegal_arg("Zero length buffer not permitted"));
        }
        if new_size < 0 {
            return Err(BmError::illegal_arg(format!(
                "Maximum bufer size is {}; given size of {}",
                i32::MAX,
                new_size
            )));
        }
        if new_size > self.size {
            self.grow(mgr, new_size, preserve_data)
        } else {
            self.shrink(mgr, new_size, preserve_data)
        }
    }

    /// Java `ChainedBuffer.grow`.
    fn grow(&mut self, mgr: &mut Bm, new_size: i32, preserve_data: bool) -> Result<(), BmError> {
        let old_size = self.size;
        self.size = new_size;
        let buffer_size = mgr.buffer_size() as usize;
        let single_space = buffer_size as i32 - DATA_BASE_OFFSET_NONINDEXED as i32;
        if self.index_buffer_id_table.is_empty() {
            if new_size > single_space {
                return self.promote_to_index(mgr, old_size, preserve_data);
            }
            // Still a single data node: only the length field changes.
            let value = encode_data_length(new_size, self.use_xor_mask);
            return self.write_length_field(mgr, value);
        }

        // Already indexed: widen the data table, then extend the index chain.
        let (data_space, indexes_per_buffer, index_count, index_buffer_count) =
            index_layout(buffer_size, new_size)?;
        let old_index_count = self.index_buffer_id_table.len();
        self.indexes_per_buffer = indexes_per_buffer;
        self.data_base_offset = DATA_BASE_OFFSET_INDEXED;
        self.data_space = data_space;
        if index_count > self.data_buffer_id_table.len() {
            self.data_buffer_id_table.resize(index_count, -1);
        }
        if index_buffer_count > old_index_count {
            self.append_index_pages(mgr, index_buffer_count)?;
        }
        let value = encode_data_length(new_size, self.use_xor_mask);
        self.write_length_field(mgr, value)
    }

    /// Java `ChainedBuffer.grow` single-node branch: the first page is turned
    /// into the first index node *in place*, keeping its trailing bytes.
    fn promote_to_index(
        &mut self,
        mgr: &mut Bm,
        old_size: i32,
        preserve_data: bool,
    ) -> Result<(), BmError> {
        let buffer_size = mgr.buffer_size() as usize;
        let (data_space, indexes_per_buffer, index_count, index_buffer_count) =
            index_layout(buffer_size, self.size)?;
        let first_id = self.first_buffer_id;
        let mut first = mgr.get_buffer(first_id)?;
        if first.first() != Some(&NODE_TYPE_DATA) {
            let error = invalid_buffer();
            mgr.release_buffer(first_id, &first, false, false)?;
            return Err(error);
        }

        // 1. New data node holding the old payload (Java allocates it first).
        let mut new_data_id = -1;
        if preserve_data {
            let (id, mut data) = match mgr.create_buffer() {
                Ok(next) => next,
                Err(error) => {
                    mgr.release_buffer(first_id, &first, false, false)?;
                    return Err(error);
                }
            };
            data.fill(0);
            data[NODE_TYPE_OFFSET] = NODE_TYPE_DATA;
            let copied = (|| -> Result<(), BmError> {
                let len = old_size as usize;
                let old_start = DATA_BASE_OFFSET_NONINDEXED;
                let new_start = DATA_BASE_OFFSET_INDEXED;
                if old_start + len > first.len() || new_start + len > data.len() {
                    return Err(invalid_buffer());
                }
                data[new_start..new_start + len]
                    .copy_from_slice(&first[old_start..old_start + len]);
                for offset in len..data_space as usize {
                    data[DATA_BASE_OFFSET_INDEXED + offset] = if self.use_xor_mask {
                        XOR_MASK_BYTES[offset % XOR_MASK_BYTES.len()]
                    } else {
                        0
                    };
                }
                Ok(())
            })();
            if let Err(error) = copied {
                let _ = mgr.release_buffer(id, &data, true, true);
                let _ = mgr.release_buffer(first_id, &first, false, false);
                return Err(error);
            }
            if let Err(error) = mgr.release_buffer(id, &data, true, false) {
                let _ = mgr.release_buffer(first_id, &first, false, false);
                return Err(error);
            }
            new_data_id = id;
        }

        // 2. Convert the first page in place: Java `createIndex` never clears
        //    it, so bytes past the last index slot stay as they were.
        let value = encode_data_length(self.size, self.use_xor_mask);
        first[NODE_TYPE_OFFSET] = NODE_TYPE_INDEX;
        write_i32(&mut first, DATA_LENGTH_OFFSET, value)?;
        write_i32(&mut first, NEXT_INDEX_ID_OFFSET, -1)?;
        for slot in 0..indexes_per_buffer as usize {
            write_i32(&mut first, INDEX_BASE_OFFSET + slot * 4, -1)?;
        }
        mgr.release_buffer(first_id, &first, true, false)?;

        self.index_buffer_id_table = vec![first_id];
        self.indexes_per_buffer = indexes_per_buffer;
        self.data_base_offset = DATA_BASE_OFFSET_INDEXED;
        self.data_space = data_space;
        self.data_buffer_id_table = vec![-1; index_count];

        // 3. Further index pages, then the data node in slot 0.
        self.append_index_pages(mgr, index_buffer_count)?;
        if new_data_id >= 0 {
            self.write_index_slot(mgr, 0, new_data_id)?;
            self.data_buffer_id_table[0] = new_data_id;
        }
        Ok(())
    }

    /// Java `appendIndexBuffer`: link fresh index pages after the last one.
    fn append_index_pages(&mut self, mgr: &mut Bm, target_count: usize) -> Result<(), BmError> {
        let last = self.index_buffer_id_table.len() - 1;
        let mut current_id = self.index_buffer_id_table[last];
        let mut current = mgr.get_buffer(current_id)?;
        if current.first() != Some(&NODE_TYPE_INDEX) {
            let error = invalid_buffer();
            mgr.release_buffer(current_id, &current, false, false)?;
            return Err(error);
        }
        let indexes_per_buffer = self.indexes_per_buffer as usize;
        while self.index_buffer_id_table.len() < target_count {
            let (next_id, mut next) = match mgr.create_buffer() {
                Ok(next) => next,
                Err(error) => {
                    let _ = mgr.release_buffer(current_id, &current, true, true);
                    return Err(error);
                }
            };
            // Java `appendIndexBuffer` touches only type, length field and
            // next-id of the fresh page and lets the caller write its slots,
            // so bytes past the last slot keep the content of the recycled
            // page and are not cleared here.
            next[NODE_TYPE_OFFSET] = NODE_TYPE_INDEX;
            let initialised = (|| -> Result<(), BmError> {
                write_i32(&mut next, DATA_LENGTH_OFFSET, -1)?;
                write_i32(&mut next, NEXT_INDEX_ID_OFFSET, -1)?;
                for slot in 0..indexes_per_buffer {
                    write_i32(&mut next, INDEX_BASE_OFFSET + slot * 4, -1)?;
                }
                write_i32(&mut current, NEXT_INDEX_ID_OFFSET, next_id)
            })();
            if let Err(error) = initialised {
                let _ = mgr.release_buffer(next_id, &next, true, true);
                let _ = mgr.release_buffer(current_id, &current, false, false);
                return Err(error);
            }
            if let Err(error) = mgr.release_buffer(current_id, &current, true, false) {
                let _ = mgr.release_buffer(next_id, &next, true, true);
                return Err(error);
            }
            self.index_buffer_id_table.push(next_id);
            current_id = next_id;
            current = next;
        }
        mgr.release_buffer(current_id, &current, true, false)
    }

    /// Write one data-node id into the index page that holds `index`.
    fn write_index_slot(&mut self, mgr: &mut Bm, index: usize, id: i32) -> Result<(), BmError> {
        let index_buffer_index = index / self.indexes_per_buffer as usize;
        let index_id = *self
            .index_buffer_id_table
            .get(index_buffer_index)
            .ok_or_else(invalid_buffer)?;
        let slot = INDEX_BASE_OFFSET + (index % self.indexes_per_buffer as usize) * 4;
        let mut buffer = mgr.get_buffer(index_id)?;
        if buffer.first() != Some(&NODE_TYPE_INDEX) {
            let error = invalid_buffer();
            mgr.release_buffer(index_id, &buffer, false, false)?;
            return Err(error);
        }
        match write_i32(&mut buffer, slot, id) {
            Ok(()) => mgr.release_buffer(index_id, &buffer, true, false),
            Err(error) => {
                mgr.release_buffer(index_id, &buffer, false, false)?;
                Err(error)
            }
        }
    }

    /// Rewrite the length field of the first node.
    fn write_length_field(&mut self, mgr: &mut Bm, value: i32) -> Result<(), BmError> {
        let first_id = self.first_buffer_id;
        let mut first = mgr.get_buffer(first_id)?;
        match first.first().copied() {
            Some(NODE_TYPE_INDEX) | Some(NODE_TYPE_DATA) => {}
            _ => {
                let error = invalid_buffer();
                mgr.release_buffer(first_id, &first, false, false)?;
                return Err(error);
            }
        }
        match write_i32(&mut first, DATA_LENGTH_OFFSET, value) {
            Ok(()) => mgr.release_buffer(first_id, &first, true, false),
            Err(error) => {
                mgr.release_buffer(first_id, &first, false, false)?;
                Err(error)
            }
        }
    }

    /// Java `ChainedBuffer.shrink`.
    fn shrink(&mut self, mgr: &mut Bm, new_size: i32, preserve_data: bool) -> Result<(), BmError> {
        self.size = new_size;
        if self.index_buffer_id_table.is_empty() {
            // A single data node keeps its content; only the length changes.
            let value = encode_data_length(new_size, self.use_xor_mask);
            return self.write_length_field(mgr, value);
        }
        if self.shrink_to_single(mgr, preserve_data)? {
            return Ok(());
        }

        let buffer_size = mgr.buffer_size() as usize;
        let (data_space, indexes_per_buffer, new_index_count, new_index_buffer_count) =
            index_layout(buffer_size, new_size)?;
        // Java deletes the tail data nodes first, then truncates, then the tail
        // index nodes; the freed index slots keep their stale ids.
        for index in new_index_count..self.data_buffer_id_table.len() {
            let id = self.data_buffer_id_table[index];
            if id >= 0 {
                mgr.delete_buffer(id)?;
            }
        }
        self.data_buffer_id_table.truncate(new_index_count);
        self.data_space = data_space;
        self.indexes_per_buffer = indexes_per_buffer;
        if new_index_buffer_count < self.index_buffer_id_table.len() {
            for index in new_index_buffer_count..self.index_buffer_id_table.len() {
                mgr.delete_buffer(self.index_buffer_id_table[index])?;
            }
            self.index_buffer_id_table.truncate(new_index_buffer_count);
        }
        let value = encode_data_length(new_size, self.use_xor_mask);
        self.write_length_field(mgr, value)
    }

    /// Java `ChainedBuffer.shrinkToSingleBuffer`; `Ok(false)` when the chain
    /// stays indexed.
    fn shrink_to_single(&mut self, mgr: &mut Bm, preserve_data: bool) -> Result<bool, BmError> {
        let buffer_size = mgr.buffer_size() as usize;
        let single_space = buffer_size as i32 - DATA_BASE_OFFSET_NONINDEXED as i32;
        if self.size > single_space {
            return Ok(false);
        }
        let first_id = self.first_buffer_id;
        let mut first = mgr.get_buffer(first_id)?;
        if first.first() != Some(&NODE_TYPE_INDEX) {
            let error = invalid_buffer();
            mgr.release_buffer(first_id, &first, false, false)?;
            return Err(error);
        }
        first[NODE_TYPE_OFFSET] = NODE_TYPE_DATA;
        let value = encode_data_length(self.size, self.use_xor_mask);
        let copied = (|| -> Result<(), BmError> {
            write_i32(&mut first, DATA_LENGTH_OFFSET, value)?;
            if !preserve_data {
                return Ok(());
            }
            let source_id = match self.data_buffer_id_table.first() {
                Some(id) if *id >= 0 => *id,
                _ => return Ok(()),
            };
            // Java copies exactly `size` bytes: the rest of the page keeps the
            // bytes the index node left there.
            let source = mgr.get_buffer(source_id)?;
            if source.first() != Some(&NODE_TYPE_DATA) {
                let error = invalid_buffer();
                mgr.release_buffer(source_id, &source, false, false)?;
                return Err(error);
            }
            let len = self.size as usize;
            let target = DATA_BASE_OFFSET_NONINDEXED;
            let origin = DATA_BASE_OFFSET_INDEXED;
            if target + len > first.len() || origin + len > source.len() {
                let error = invalid_buffer();
                mgr.release_buffer(source_id, &source, false, false)?;
                return Err(error);
            }
            first[target..target + len].copy_from_slice(&source[origin..origin + len]);
            mgr.release_buffer(source_id, &source, false, false)
        })();
        if let Err(error) = copied {
            let _ = mgr.release_buffer(first_id, &first, false, false);
            return Err(error);
        }
        mgr.release_buffer(first_id, &first, true, false)?;

        // Java deletes every data node (its content was just copied) and every
        // index node but the first, which became the data node.
        for index in 0..self.data_buffer_id_table.len() {
            let id = self.data_buffer_id_table[index];
            if id >= 0 {
                mgr.delete_buffer(id)?;
            }
        }
        for index in 1..self.index_buffer_id_table.len() {
            mgr.delete_buffer(self.index_buffer_id_table[index])?;
        }
        self.data_base_offset = DATA_BASE_OFFSET_NONINDEXED;
        self.data_space = single_space;
        self.data_buffer_id_table = vec![first_id];
        self.index_buffer_id_table.clear();
        self.indexes_per_buffer = 0;
        Ok(true)
    }

    /// Java `ChainedBuffer.split`: copy the tail into a brand new chain, free
    /// the source nodes that lie entirely behind the split point, then shrink
    /// the source to the split point.
    pub fn split(&mut self, mgr: &mut Bm, offset: i32) -> Result<Self, BmError> {
        if self.first_buffer_id < 0 {
            return Err(BmError::illegal_state("Invalid Buffer"));
        }
        if offset < 0 || offset >= self.size {
            return Err(BmError::illegal_arg("ChainedBuffer offset out of bounds"));
        }
        let mut tail = Self::create_with_xor(self.size - offset, mgr, self.use_xor_mask)?;

        let mut remaining = self.size - offset;
        let mut new_offset = 0;
        let mut buffer_data_offset = (offset % self.data_space) as usize;
        let mut data_size = self.data_space - buffer_data_offset as i32;
        let mut index = (offset / self.data_space) as usize;
        let mut data = vec![0u8; self.data_space as usize];
        while index < self.data_buffer_id_table.len() {
            if remaining < data_size {
                data_size = remaining;
            }
            let id = self.data_buffer_id_table[index];
            if id >= 0 {
                let source = mgr.get_buffer(id)?;
                if source.first() != Some(&NODE_TYPE_DATA) {
                    let error = invalid_buffer();
                    mgr.release_buffer(id, &source, false, false)?;
                    return Err(error);
                }
                let start = self.data_base_offset + buffer_data_offset;
                let end = start + data_size as usize;
                if end > source.len() {
                    let error = invalid_buffer();
                    mgr.release_buffer(id, &source, false, false)?;
                    return Err(error);
                }
                data[..data_size as usize].copy_from_slice(&source[start..end]);
                if self.use_xor_mask {
                    for (i, byte) in data[..data_size as usize].iter_mut().enumerate() {
                        *byte ^= XOR_MASK_BYTES[(buffer_data_offset + i) % XOR_MASK_BYTES.len()];
                    }
                }
                mgr.release_buffer(id, &source, false, false)?;
                tail.put(mgr, new_offset, &data[..data_size as usize])?;
                if buffer_data_offset == 0 {
                    mgr.delete_buffer(id)?;
                    self.data_buffer_id_table[index] = -1;
                }
            }
            remaining -= data_size;
            new_offset += data_size;
            buffer_data_offset = 0;
            data_size = self.data_space;
            index += 1;
        }

        self.shrink(mgr, offset, true)?;
        Ok(tail)
    }

    /// Java `ChainedBuffer.append`: grow, free the source chain's nodes and move
    /// its bytes in, leaving the source empty and invalid.
    pub fn append(&mut self, mgr: &mut Bm, other: &mut ChainedBuffer) -> Result<(), BmError> {
        if self.first_buffer_id < 0 {
            return Err(BmError::illegal_state("Invalid Buffer"));
        }
        if other.first_buffer_id < 0 || self.first_buffer_id == other.first_buffer_id {
            return Err(BmError::illegal_arg("Illegal DBBuffer argument"));
        }
        let new_size = self
            .size
            .checked_add(other.size)
            .ok_or_else(|| BmError::illegal_arg("Maximum bufer size is exceeded"))?;
        let mut offset = self.size;
        self.grow(mgr, new_size, true)?;

        // Java frees the source's index nodes first and invalidates its head.
        for id in other.index_buffer_id_table.iter() {
            mgr.delete_buffer(*id)?;
        }
        other.index_buffer_id_table.clear();
        other.first_buffer_id = -1;

        let mut data = vec![0u8; other.data_space as usize];
        for index in 0..other.data_buffer_id_table.len() {
            let data_size = other
                .data_space
                .min(other.size - index as i32 * other.data_space);
            if data_size <= 0 {
                continue;
            }
            let id = other.data_buffer_id_table[index];
            if id < 0 {
                offset += data_size;
                continue;
            }
            let source = mgr.get_buffer(id)?;
            if source.first() != Some(&NODE_TYPE_DATA) {
                let error = invalid_buffer();
                mgr.release_buffer(id, &source, false, false)?;
                return Err(error);
            }
            let start = other.data_base_offset;
            let end = start + data_size as usize;
            if end > source.len() {
                let error = invalid_buffer();
                mgr.release_buffer(id, &source, false, false)?;
                return Err(error);
            }
            data[..data_size as usize].copy_from_slice(&source[start..end]);
            if other.use_xor_mask {
                for (i, byte) in data[..data_size as usize].iter_mut().enumerate() {
                    *byte ^= XOR_MASK_BYTES[i % XOR_MASK_BYTES.len()];
                }
            }
            mgr.release_buffer(id, &source, false, false)?;
            self.put(mgr, offset, &data[..data_size as usize])?;
            mgr.delete_buffer(id)?;
            offset += data_size;
        }

        other.data_buffer_id_table.clear();
        other.size = 0;
        Ok(())
    }
}
