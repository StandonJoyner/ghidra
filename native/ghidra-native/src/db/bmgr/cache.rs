use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * Arena / list primitives (BufferNode.java list ops)
     * -------------------------------------------------------------- */

    pub(crate) fn new_node(&mut self, id: i32, checkpoint: i32) -> NodeId {
        let node = Node::new(id, checkpoint);
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    pub(crate) fn unlink_from_cache(&mut self, n: NodeId) {
        let prev = self.nodes[n].prev_cached.take();
        let next = self.nodes[n].next_cached.take();
        if let Some(p) = prev {
            self.nodes[p].next_cached = next;
        }
        if let Some(x) = next {
            self.nodes[x].prev_cached = prev;
        }
    }

    pub(crate) fn add_to_cache(&mut self, n: NodeId, head: NodeId) {
        self.nodes[n].prev_cached = Some(head);
        let next = self.nodes[head].next_cached;
        self.nodes[n].next_cached = next;
        if let Some(x) = next {
            self.nodes[x].prev_cached = Some(n);
        }
        self.nodes[head].next_cached = Some(n);
    }

    pub(crate) fn remove_from_checkpoint(&mut self, n: NodeId) {
        let prev = self.nodes[n].prev_in_checkpoint.take();
        let next = self.nodes[n].next_in_checkpoint.take();
        if let Some(p) = prev {
            self.nodes[p].next_in_checkpoint = next;
        }
        if let Some(x) = next {
            self.nodes[x].prev_in_checkpoint = prev;
        }
    }

    pub(crate) fn add_to_checkpoint(&mut self, n: NodeId, head: NodeId) {
        self.nodes[n].prev_in_checkpoint = Some(head);
        let next = self.nodes[head].next_in_checkpoint;
        self.nodes[n].next_in_checkpoint = next;
        if let Some(x) = next {
            self.nodes[x].prev_in_checkpoint = Some(n);
        }
        self.nodes[head].next_in_checkpoint = Some(n);
    }

    pub(crate) fn remove_from_version(&mut self, n: NodeId) {
        let prev = self.nodes[n].prev_version.take();
        let next = self.nodes[n].next_version.take();
        if let Some(p) = prev {
            self.nodes[p].next_version = next;
        }
        if let Some(x) = next {
            self.nodes[x].prev_version = prev;
        }
    }

    pub(crate) fn add_to_version(&mut self, n: NodeId, head: NodeId) {
        self.nodes[n].prev_version = Some(head);
        let next = self.nodes[head].next_version;
        self.nodes[n].next_version = next;
        if let Some(x) = next {
            self.nodes[x].prev_version = Some(n);
        }
        self.nodes[head].next_version = Some(n);
    }

    pub(crate) fn table_get(&self, id: i32) -> Option<NodeId> {
        if id < 0 {
            return None;
        }
        self.buffer_table.get(id as usize).and_then(|v| *v)
    }

    /// Whether buffer `id` is still in use. A table root id that undo freed
    /// must not be followed any more (G2/A10).
    pub fn has_buffer(&self, id: i32) -> bool {
        self.table_get(id).is_some()
    }

    pub(crate) fn table_put(&mut self, id: i32, node: NodeId) {
        if id < 0 {
            return;
        }
        let idx = id as usize;
        if self.buffer_table.len() <= idx {
            self.buffer_table.resize(idx + 1, None);
        }
        self.buffer_table[idx] = Some(node);
    }

    pub(crate) fn table_remove(&mut self, id: i32) {
        if id < 0 {
            return;
        }
        if let Some(slot) = self.buffer_table.get_mut(id as usize) {
            *slot = None;
        }
    }

    /* -------------------------------------------------------------- *
     * Cache mechanics (BufferMgr.java:607-670 / 911-985)
     * -------------------------------------------------------------- */

    /// `getCacheBuffer()`.
    pub(crate) fn get_cache_buffer(&mut self) -> BmResult<Vec<u8>> {
        if self.cache_size < self.max_cache_size {
            self.cache_size += 1;
            self.low_water_mark = self.cache_size;
            return Ok(vec![0u8; self.buffer_size.max(0) as usize]);
        }

        if let Some(buf) = self.free_buffers.pop() {
            self.buffers_on_hand -= 1;
            if self.buffers_on_hand < self.low_water_mark {
                self.low_water_mark = self.buffers_on_hand;
            }
            return Ok(buf);
        }

        // Walk back from the tail for a page that can be evicted. A page handed
        // out as a zero-copy view is `locked` and its plane lives in `views`, so
        // it must never be chosen here: the caller is reading and writing it.
        let mut cursor = self.cache_tail;
        while let Some(old) = self.nodes[cursor].prev_cached {
            if self.nodes[old].id == HEAD {
                break;
            }
            cursor = old;
            if self.nodes[old].locked || self.nodes[old].buffer.is_none() {
                continue;
            }
            // BufferMgr.java:631-636: unload the oldest buffer, then return its
            // bytes to the caller and unlink it from the memory cache.
            self.unload_cached_node(old)?;
            if let Some(buf) = self.take_from_cache(old) {
                return Ok(buf);
            }
        }
        // Every cached page is live: locked by a caller, or pinned as a zero-copy
        // view. Same answer as the copy path gave when no plane could be found.
        Err(BmError::io("Out of cache buffer space"))
    }

    /// `removeFromCache(node)` (BufferMgr.java:644-654) — unlinks and drops the
    /// bytes, accounting only when a buffer was actually attached.  Returns the
    /// bytes so callers that must keep them (`getBuffer`) can hand them to the
    /// caller instead of discarding them.
    pub(crate) fn take_from_cache(&mut self, n: NodeId) -> Option<Vec<u8>> {
        if self.nodes[n].buffer.is_none() {
            return None;
        }
        self.unlink_from_cache(n);
        let buf = self.nodes[n].buffer.take();
        self.buffers_on_hand -= 1;
        if self.buffers_on_hand < self.low_water_mark {
            self.low_water_mark = self.buffers_on_hand;
        }
        buf
    }

    /// `returnToCache(node, buf)`.
    pub(crate) fn return_to_cache(&mut self, n: NodeId, buf: Vec<u8>) -> BmResult<()> {
        if self.nodes[n].buffer.is_some() {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        self.nodes[n].buffer = Some(buf);
        let head = self.cache_head;
        self.add_to_cache(n, head);
        self.buffers_on_hand += 1;
        Ok(())
    }

    /// Java `returnFreeBuffer(DataBuffer)`.
    pub(crate) fn return_free_buffer(&mut self, buf: Vec<u8>) {
        self.free_buffers.push(buf);
    }

    /// Keep `buf` for reuse by the next [`Bm::release_buffer`] (see
    /// [`MAX_POOLED_PLANES`]).  Planes of any other size are simply dropped.
    pub(crate) fn pool_plane(&mut self, buf: Vec<u8>) {
        if buf.len() == self.buffer_size.max(0) as usize
            && self.pooled_planes.len() < MAX_POOLED_PLANES
        {
            self.pooled_planes.push(buf);
        }
    }

    /// `data` copied into a plane of exactly `data.len()` bytes — a pooled plane
    /// when one is available, a fresh allocation otherwise.  This is the single
    /// copy `release_buffer` makes; the FFI layer no longer copies on its side.
    pub(crate) fn plane_from(&mut self, data: &[u8]) -> Vec<u8> {
        if let Some(buf) = self.pending_owned_plane.take() {
            return buf;
        }
        match self.pooled_planes.pop() {
            Some(mut buf) if buf.len() == data.len() => {
                buf.copy_from_slice(data);
                buf
            }
            _ => data.to_vec(),
        }
    }

    pub(crate) fn cache_write(&mut self, n: NodeId, index: i32) -> BmResult<()> {
        let id = self.nodes[n].id;
        let empty = self.nodes[n].buf_empty;
        // Borrow the plane instead of cloning it: `nodes` and `cache_file` are
        // disjoint fields, so the immutable borrow of the node and the mutable
        // borrow of the cache file coexist (no extra 4 KB copy per disk write).
        let data = self.nodes[n].buffer.as_deref();
        match self.cache_file.as_mut() {
            Some(cf) => cf.put_buffer(index, id, empty, data)?,
            None => return Err(BmError::io("Cache file closed")),
        }
        Ok(())
    }

    /// `unloadCachedNode(node)`.
    pub(crate) fn unload_cached_node(&mut self, n: NodeId) -> BmResult<()> {
        if self.nodes[n].buffer.is_none() {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        let existing = self.nodes[n].disk_cache_index;
        if existing < 0 {
            let idx = self.cache_index_provider.allocate_index();
            self.nodes[n].disk_cache_index = idx;
            self.cache_write(n, idx)?;
        } else if self.nodes[n].is_dirty {
            self.cache_write(n, existing)?;
        }
        self.nodes[n].is_dirty = false;
        Ok(())
    }

    /// `loadCachedNode(node)`.
    pub(crate) fn load_cached_node(&mut self, n: NodeId) -> BmResult<()> {
        if self.nodes[n].buffer.is_none() {
            if self.nodes[n].locked || self.nodes[n].empty {
                return Err(BmError::io("Invalid or locked buffer"));
            }
            let idx = self.nodes[n].disk_cache_index;
            if idx < 0 {
                return Err(BmError::io("Invalid or locked buffer"));
            }
            let mut buf = self.get_cache_buffer()?;
            let info: BufInfo = match self.cache_file.as_mut() {
                Some(cf) => match cf.get_buffer(idx, &mut buf) {
                    Ok(i) => i,
                    Err(e) => {
                        self.return_free_buffer(buf);
                        return Err(BmError::from(e));
                    }
                },
                None => {
                    self.return_free_buffer(buf);
                    return Err(BmError::io("Cache file closed"));
                }
            };
            self.nodes[n].buf_empty = info.empty;
            self.return_to_cache(n, buf)?;
            self.cache_misses += 1;
        } else {
            let head = self.cache_head;
            if self.nodes[n].prev_cached != Some(head) {
                self.unlink_from_cache(n);
                self.add_to_cache(n, head);
            }
            self.cache_hits += 1;
        }
        Ok(())
    }
}
