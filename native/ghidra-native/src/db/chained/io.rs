use super::*;

impl ChainedBuffer {
    /// Delete every allocated data node and index node through [`Bm`].
    pub fn delete(&mut self, mgr: &mut Bm) -> Result<(), BmError> {
        if self.first_buffer_id < 0 {
            return Err(BmError::illegal_state("Invalid Buffer"));
        }
        for &id in &self.data_buffer_id_table {
            if id >= 0 {
                mgr.delete_buffer(id)?;
            }
        }
        for &id in &self.index_buffer_id_table {
            mgr.delete_buffer(id)?;
        }
        self.data_buffer_id_table.clear();
        self.index_buffer_id_table.clear();
        self.size = 0;
        self.first_buffer_id = -1;
        Ok(())
    }

    /// Id of the first node, suitable for reopening with [`Self::open`].
    pub const fn get_id(&self) -> i32 {
        self.first_buffer_id
    }

    /// Does this chain address buffer id `id` (its first node, a data node or an
    /// index node)?
    ///
    /// The handle registry uses this to notice that one of its nodes was freed
    /// from the outside: the id can then be reallocated to a foreign page, and a
    /// `get`/`put` through the cached table would read or write somebody else's
    /// bytes instead of failing. Entry `-1` in the tables means "not allocated
    /// yet" and never matches.
    pub(crate) fn owns_id(&self, id: i32) -> bool {
        if id < 0 {
            return false;
        }
        self.first_buffer_id == id
            || self.data_buffer_id_table.contains(&id)
            || self.index_buffer_id_table.contains(&id)
    }

    /// Logical byte length.
    pub const fn length(&self) -> i32 {
        self.size
    }

    /// Read one byte.
    pub fn get_byte(&mut self, mgr: &mut Bm, offset: i32) -> Result<u8, BmError> {
        Ok(self.get(mgr, offset, 1)?[0])
    }

    /// Write one byte without allocating additional data nodes.
    pub fn put_byte(&mut self, mgr: &mut Bm, offset: i32, byte: u8) -> Result<(), BmError> {
        self.put(mgr, offset, &[byte])
    }

    /// Read `len` bytes, returning zeros for unallocated data nodes.
    pub fn get(&mut self, mgr: &mut Bm, offset: i32, len: i32) -> Result<Vec<u8>, BmError> {
        self.check_range(offset, len)?;
        let mut output = vec![0u8; len as usize];
        self.get_into(mgr, offset, &mut output)?;
        Ok(output)
    }

    /// [`ChainedBuffer::get`] written straight into `dst` — the read path behind
    /// `gn_chained_get` / `gn_chained_get_into` (C1, M1).
    ///
    /// Same validation and the same bytes as [`ChainedBuffer::get`]: the range
    /// check runs before a page is touched, so an out-of-range request fails
    /// without locking a buffer, and every page is released clean on every path
    /// (including the corrupt-node ones).
    pub fn get_into(&mut self, mgr: &mut Bm, offset: i32, dst: &mut [u8]) -> Result<(), BmError> {
        let len = i32::try_from(dst.len()).map_err(|_| BmError::illegal_arg("Bad buffer size"))?;
        self.check_range(offset, len)?;
        let mut done = 0usize;
        let mut position = offset;
        while done < dst.len() {
            let node_offset = (position % self.data_space) as usize;
            let count = (self.data_space as usize - node_offset).min(dst.len() - done);
            let id = self.data_id(position)?;
            if id >= 0 {
                let buffer = mgr.get_buffer(id)?;
                if buffer.first() != Some(&NODE_TYPE_DATA) {
                    let error = invalid_buffer();
                    mgr.release_buffer(id, &buffer, false, false)?;
                    return Err(error);
                }
                let start = self.data_base_offset + node_offset;
                let end = start + count;
                if end > buffer.len() {
                    let error = invalid_buffer();
                    mgr.release_buffer(id, &buffer, false, false)?;
                    return Err(error);
                }
                dst[done..done + count].copy_from_slice(&buffer[start..end]);
                mgr.release_buffer(id, &buffer, false, false)?;
                if self.use_xor_mask {
                    for (index, byte) in dst[done..done + count].iter_mut().enumerate() {
                        *byte ^= XOR_MASK_BYTES[(node_offset + index) % XOR_MASK_BYTES.len()];
                    }
                }
            } else {
                // Unallocated node: Java reads zeros here (`ChainedBuffer.getBytes` fills the
                // destination when the table entry is -1), so the caller's bytes must be
                // overwritten rather than left as they were. `get` pre-zeroes its vector and
                // never noticed; `get_into` writes into the caller's memory, where the
                // leftovers of an earlier call would otherwise be read back as data.
                dst[done..done + count].fill(0);
            }
            done += count;
            position += count as i32;
        }
        Ok(())
    }

    /// Write bytes, allocating and zero-filling each new indexed data node.
    pub fn put(&mut self, mgr: &mut Bm, offset: i32, data: &[u8]) -> Result<(), BmError> {
        let len = i32::try_from(data.len())
            .map_err(|_| BmError::illegal_arg("ChainedBuffer input is too large"))?;
        self.check_range(offset, len)?;
        let mut done = 0usize;
        let mut position = offset;
        while done < data.len() {
            let node_offset = (position % self.data_space) as usize;
            let count = (self.data_space as usize - node_offset).min(data.len() - done);
            let index = position / self.data_space;
            let mut id = self.data_id(position)?;
            if id < 0 {
                id = self.allocate_data_buffer(mgr, index as usize)?;
            }
            let mut buffer = mgr.get_buffer(id)?;
            if buffer.first() != Some(&NODE_TYPE_DATA) {
                let error = invalid_buffer();
                mgr.release_buffer(id, &buffer, false, false)?;
                return Err(error);
            }
            let start = self.data_base_offset + node_offset;
            let end = start + count;
            if end > buffer.len() {
                let error = invalid_buffer();
                mgr.release_buffer(id, &buffer, false, false)?;
                return Err(error);
            }
            for (index, byte) in data[done..done + count].iter().enumerate() {
                buffer[start + index] = if self.use_xor_mask {
                    byte ^ XOR_MASK_BYTES[(node_offset + index) % XOR_MASK_BYTES.len()]
                } else {
                    *byte
                };
            }
            mgr.release_buffer(id, &buffer, true, false)?;
            done += count;
            position += count as i32;
        }
        Ok(())
    }

    fn allocate_data_buffer(&mut self, mgr: &mut Bm, index: usize) -> Result<i32, BmError> {
        let (id, mut buffer) = mgr.create_buffer()?;
        buffer.fill(0);
        buffer[NODE_TYPE_OFFSET] = NODE_TYPE_DATA;
        let logical_len = (self.size as i64 - index as i64 * self.data_space as i64)
            .min(self.data_space as i64) as usize;
        if self.use_xor_mask {
            for (offset, byte) in buffer[self.data_base_offset..self.data_base_offset + logical_len]
                .iter_mut()
                .enumerate()
            {
                *byte = XOR_MASK_BYTES[offset % XOR_MASK_BYTES.len()];
            }
        }

        let index_buffer_index = index / self.indexes_per_buffer as usize;
        let index_id = *self
            .index_buffer_id_table
            .get(index_buffer_index)
            .ok_or_else(invalid_buffer)?;
        let result = (|| {
            let mut index_buffer = mgr.get_buffer(index_id)?;
            if index_buffer.first() != Some(&NODE_TYPE_INDEX) {
                let error = invalid_buffer();
                mgr.release_buffer(index_id, &index_buffer, false, false)?;
                return Err(error);
            }
            let slot = INDEX_BASE_OFFSET + (index % self.indexes_per_buffer as usize) * 4;
            write_i32(&mut index_buffer, slot, id)?;
            mgr.release_buffer(index_id, &index_buffer, true, false)
        })();
        if let Err(error) = mgr.release_buffer(id, &buffer, true, false) {
            return Err(error);
        }
        result?;
        self.data_buffer_id_table[index] = id;
        Ok(id)
    }

    /// Range check shared by every read/write path, including the FFI layer
    /// (`gn_chained_get` / `gn_chained_put` validate *before* they turn a caller
    /// pointer into a slice, so a bad request never touches caller memory).
    pub(crate) fn check_range(&self, offset: i32, len: i32) -> Result<(), BmError> {
        if self.first_buffer_id < 0 {
            return Err(BmError::illegal_state("Invalid Buffer"));
        }
        if offset < 0 || len < 0 || offset > self.size || len > self.size - offset {
            return Err(BmError::illegal_arg("ChainedBuffer offset out of bounds"));
        }
        Ok(())
    }

    fn data_id(&self, offset: i32) -> Result<i32, BmError> {
        self.data_buffer_id_table
            .get((offset / self.data_space) as usize)
            .copied()
            .ok_or_else(|| BmError::illegal_arg("ChainedBuffer offset out of bounds"))
    }
}
