use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * Node creation (BufferMgr.java:850-904)
     * -------------------------------------------------------------- */

    /// `createNewBufferNode(id, checkpointHead, versionHead)`.
    pub(crate) fn create_new_buffer_node(
        &mut self,
        id: i32,
        checkpoint_head: NodeId,
        version_head: Option<NodeId>,
    ) -> NodeId {
        let checkpoint = self.nodes[checkpoint_head].checkpoint;
        let node = self.new_node(id, checkpoint);
        self.add_to_checkpoint(node, checkpoint_head);
        match version_head {
            None => {
                self.create_new_buffer_list(id, node);
            }
            Some(head) => self.add_to_version(node, head),
        }
        node
    }

    /// `createNewBufferList(id, node)`.
    pub(crate) fn create_new_buffer_list(&mut self, id: i32, node: NodeId) -> NodeId {
        let head = self.new_node(HEAD, -1);
        let tail = self.new_node(TAIL, -1);
        self.nodes[head].next_version = Some(node);
        self.nodes[node].prev_version = Some(head);
        self.nodes[node].next_version = Some(tail);
        self.nodes[tail].prev_version = Some(node);
        self.table_put(id, head);
        head
    }

    /// `getCachedBufferNode(id)` — the head of the version list is always the
    /// current version (invariant I4).
    pub(crate) fn get_cached_buffer_node(&self, id: i32) -> BmResult<Option<NodeId>> {
        if self.disposed {
            return Err(BmError::closed("Buffer manager is closed"));
        }
        Ok(self
            .table_get(id)
            .and_then(|head| self.nodes[head].next_version))
    }

    /// `getBufferNode(id, load)`.
    pub(crate) fn get_buffer_node(&mut self, id: i32, load: bool) -> BmResult<NodeId> {
        if let Some(node) = self.get_cached_buffer_node(id)? {
            if self.nodes[node].locked {
                return Err(BmError::io(format!("Locked buffer: {}", id)));
            }
            if load {
                self.load_cached_node(node)?;
            }
            return Ok(node);
        }

        // First request for this buffer: read it from the source file.
        if self.source.is_none() {
            return Err(BmError::io("Invalid buffer"));
        }
        let mut buf = self.get_cache_buffer()?;
        let read = {
            let src = match self.source.as_mut() {
                Some(s) => s,
                None => {
                    self.return_free_buffer(buf);
                    return Err(BmError::io("Invalid buffer"));
                }
            };
            src.get_buffer(id, &mut buf)
        };
        let info: BufInfo = match read {
            Ok(i) => i,
            Err(e) => {
                self.return_free_buffer(buf);
                return Err(BmError::from(e));
            }
        };

        let baseline = self.baseline_checkpoint_head;
        let node = self.create_new_buffer_node(id, baseline, None);
        self.nodes[node].buf_empty = info.empty;
        self.return_to_cache(node, buf)?;
        Ok(node)
    }

    /* -------------------------------------------------------------- *
     * §2.1 buffer plane
     * -------------------------------------------------------------- */

    /// `getBuffer(int id)` — the returned bytes are owned by the caller until
    /// `release_buffer` gives them back (recon R1).
    pub fn get_buffer(&mut self, id: i32) -> BmResult<Vec<u8>> {
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        if id < 0 || id >= self.index_provider.index_count() {
            return Err(BmError::illegal_arg("Buffer index out of range"));
        }
        if self.index_provider.is_free(id) {
            return Err(BmError::io(format!("Invalid buffer: {}", id)));
        }
        // A pinned page is released before its plane is handed to a write path;
        // reads normally never reach here because the image store serves them.
        self.unpin_buffer(id);
        let node = self.get_buffer_node(id, true)?;
        if self.nodes[node].empty || self.nodes[node].buf_empty || self.nodes[node].buffer.is_none()
        {
            return Err(BmError::io(format!("Invalid buffer: {}", id)));
        }
        // Invariant I3: a buffer from an older checkpoint must be flushed to the
        // disk cache before its bytes leave the manager.
        if self.nodes[node].checkpoint != self.current_checkpoint
            || self.current_checkpoint_head.is_none()
        {
            self.unload_cached_node(node)?;
        }
        let buf = match self.take_from_cache(node) {
            Some(b) => b,
            None => return Err(BmError::io(format!("Invalid buffer: {}", id))),
        };
        self.nodes[node].locked = true;
        self.lock_count += 1;
        Ok(buf)
    }

    /// [`Bm::get_buffer`], with the bytes copied straight into the caller's
    /// plane instead of handed over as an owned `Vec`.
    ///
    /// The plane that carried the bytes out of the memory cache is pooled
    /// (`pooled_planes`) once it has been copied out, so the matching
    /// [`Bm::release_buffer`] fills that same plane back in: the steady-state
    /// get/release cycle allocates no memory and copies the payload exactly
    /// twice (cache -> caller here, caller -> cache on release).
    pub fn copy_buffer_into(&mut self, id: i32, dst: &mut [u8]) -> BmResult<()> {
        let buf = self.get_buffer(id)?;
        if buf.len() != dst.len() {
            self.pool_plane(buf);
            return Err(BmError::illegal_arg("Bad buffer size"));
        }
        dst.copy_from_slice(&buf);
        self.pool_plane(buf);
        Ok(())
    }

    /// `createBuffer()` — returns the new id and its (dirty, non-empty) bytes.
    /// Reused buffers keep their previous content, exactly like Java.
    pub fn create_buffer(&mut self) -> BmResult<(i32, Vec<u8>)> {
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        let id = self.index_provider.allocate_index();
        let mut reused: Option<Vec<u8>> = None;
        if let Some(node) = self.get_cached_buffer_node(id)? {
            reused = self.take_from_cache(node);
            self.nodes[node].locked = true;
        }
        let buf = match reused {
            Some(b) => b,
            None => self.get_cache_buffer()?,
        };
        self.lock_count += 1;
        Ok((id, buf))
    }

    /// `createBuffer()` handed out as a zero-copy view: the new buffer id and a
    /// pointer to its page in the cache. The page stays `locked` and its plane
    /// lives in `views` until [`Bm::unpin_buffer_view`] releases it. Reused
    /// buffers keep their previous content, exactly like Java.
    pub fn create_buffer_view(&mut self) -> BmResult<(i32, *mut u8, usize)> {
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        // Everything up to `allocate_index` is checked on the index the allocator
        // *would* hand out (`peek_index`), so a rejected call cannot drop an id
        // out of the free list (`set_free_index_list` can recycle a viewed id).
        let id = self.index_provider.peek_index();
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state(format!("Buffer in use: {}", id)));
        }
        let reused = self.get_cached_buffer_node(id)?;
        if let Some(node) = reused {
            // `views` and `pinned` are the two legitimate owners of a page whose
            // plane is out, and a page with *no* plane is the ordinary state of a
            // clean page the memory cache evicted: `get_cache_buffer` unloads the
            // page into the disk cache before it takes the bytes
            // (BufferMgr.java:631-636), which leaves `buffer == None`,
            // `locked == false` and `diskCacheIndex >= 0`. Neither is a reason to
            // refuse the recycle — `createBuffer` reuses an allocated id
            // unconditionally and only asks `getCacheBuffer()` for a plane when
            // the node has none (JavaBufferMgr.java:1021-1036), which is exactly
            // what the fallback below does.
            //
            // A page that is `locked` with no pin and no view, by contrast, is a
            // page whose plane went out and never came back (or whose id was
            // freed twice): handing that same node to a view would leave two
            // owners of one page, and the first owner's release would then trip
            // the `views` guard in `release_clean_buffer` /
            // `release_dirty_buffer` and poison the manager with a sticky
            // corruption. Refused here, before any state changes.
            //
            // A *pinned* page is not refused: `createBuffer` reuses a recycled id
            // unconditionally, and `Bm::get_buffer` already drops the pin of the
            // page it hands to a write path. Refusing here surfaced as
            // `IOException: Invalid buffer state` out of `Table.putRecord` while
            // the analysis pinned btree pages (`engine.rs` `pin_buffer_cached`) —
            // a spurious failure, not a real inconsistency.
            if !self.pinned.contains_key(&id) && self.nodes[node].locked {
                return Err(BmError::illegal_state("Invalid buffer state"));
            }
        }
        // The recycled id takes the page over, so a transaction pin on it gives
        // way — same semantics as `get_buffer` for a write path.
        self.unpin_buffer(id);
        let mut plane: Option<Vec<u8>> = None;
        if let Some(node) = reused {
            plane = self.take_from_cache(node);
            self.nodes[node].locked = true;
        }
        let mut plane = match plane {
            Some(b) => b,
            None => self.get_cache_buffer()?,
        };
        // Last step that can still be reached with a valid state: the id is only
        // consumed once its page is in hand.
        let id = self.index_provider.allocate_index();
        self.lock_count += 1;
        let ptr = plane.as_mut_ptr();
        let len = plane.len();
        self.views.insert(id, plane);
        Ok((id, ptr, len))
    }

    /// `getBuffer(id)` handed out as a zero-copy view: give the caller the page
    /// bytes in place, shaped like [`Bm::get_buffer`] (checkpoint loaded, node
    /// locked) except that a transaction pin is refused instead of dropped. The
    /// page stays `locked` and out of the eviction scan until
    /// [`Bm::unpin_buffer_view`].
    pub fn pin_buffer_view(&mut self, id: i32) -> BmResult<(*mut u8, usize, bool)> {
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        if id < 0 || id >= self.index_provider.index_count() {
            return Err(BmError::illegal_arg("Buffer index out of range"));
        }
        if self.index_provider.is_free(id) {
            return Err(BmError::io(format!("Invalid buffer: {}", id)));
        }
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state(format!("Buffer in use: {}", id)));
        }
        // `getBuffer` drops the transaction pin of the page it hands to a write
        // path (`Bm::get_buffer`). A *view* must not: the pin belongs to the
        // transaction reader that took it (see `Bm::pin_buffer_cached`), and
        // unlocking the node behind its back would let the plane be evicted or
        // rewritten under it. The caller is asking for two owners of one plane,
        // so the request is refused before any state changes and the pin stays.
        // The message names the id and the owner class, so it is distinguishable
        // from the generic `Invalid buffer state` the ledger checks report.
        if self.pinned.contains_key(&id) {
            return Err(BmError::illegal_state(format!("Buffer pinned: {}", id)));
        }
        let node = self.get_buffer_node(id, true)?;
        if self.nodes[node].empty || self.nodes[node].buf_empty {
            return Err(BmError::io(format!("Invalid buffer: {}", id)));
        }
        // Invariant I3: a buffer from an older checkpoint must be flushed to the
        // disk cache before its bytes leave the manager.
        if self.nodes[node].checkpoint != self.current_checkpoint
            || self.current_checkpoint_head.is_none()
        {
            self.unload_cached_node(node)?;
        }
        let mut plane = match self.take_from_cache(node) {
            Some(b) => b,
            None => return Err(BmError::io(format!("Invalid buffer: {}", id))),
        };
        let empty = self.nodes[node].buf_empty;
        self.nodes[node].locked = true;
        self.lock_count += 1;
        let ptr = plane.as_mut_ptr();
        let len = plane.len();
        self.views.insert(id, plane);
        Ok((ptr, len, empty))
    }

    /// Release a page handed out by [`Bm::pin_buffer_view`] or
    /// [`Bm::create_buffer_view`]. `data` is set only when the caller had to
    /// materialise the page into an array (Java `DataBuffer.getData()`); those
    /// bytes are copied back once before the page is released. With `data` unset
    /// the page already holds the caller's writes, so no copy happens at all.
    pub fn unpin_buffer_view(
        &mut self,
        id: i32,
        data: Option<&[u8]>,
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        // Shape before state: a caller that materialised the page into a wrongly
        // sized array must be able to retry with the right one, so nothing is
        // pooled, the view stays in `views` and no counter moves. This check has
        // to stay *outside* the corruption wrapper below — a wrong argument is
        // not a damaged ledger.
        if let (Some(src), Some(plane)) = (data, self.views.get(&id)) {
            if plane.len() != src.len() {
                return Err(BmError::illegal_arg("Bad buffer size"));
            }
        }
        match self.unpin_buffer_view_inner(id, data, dirty, empty) {
            Ok(()) => Ok(()),
            Err(e) => Err(self.handle_corruption_exception(e)),
        }
    }

    pub(crate) fn unpin_buffer_view_inner(
        &mut self,
        id: i32,
        data: Option<&[u8]>,
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        self.check_recovery_target()?;
        // Every check runs before the view is touched, so a refused call leaves
        // the page exactly as it was — plane in `views`, node locked, `lock_count`
        // matching — and the caller can retry. (Removing the view first and
        // failing afterwards pooled the plane while the lock stayed: the page was
        // locked forever with no way back.)
        let existing = self.get_cached_buffer_node(id)?;
        let view_len = match self.views.get(&id) {
            Some(plane) => plane.len(),
            None => return Err(BmError::illegal_state(format!("Invalid buffer: {}", id))),
        };
        if let Some(src) = data {
            // The length was validated at entry, before the view left `views`,
            // so this copy cannot be short.
            debug_assert_eq!(src.len(), view_len, "view shape rechecked at entry");
        }
        // Clean release: the page must still be locked with its plane out.
        let clean_node = if dirty {
            None
        } else {
            match existing {
                Some(n) if self.nodes[n].locked && self.nodes[n].buffer.is_none() => Some(n),
                _ => return Err(BmError::illegal_state("Invalid buffer state")),
            }
        };
        if dirty {
            if let Some(n) = existing {
                if !self.nodes[n].locked || self.nodes[n].buffer.is_some() {
                    return Err(BmError::illegal_state("Invalid buffer state"));
                }
            }
            // Dirty release: the same bookkeeping as `release_dirty_buffer`, with
            // the plane already at hand instead of coming in as a copy. A freshly
            // created buffer has no node yet, exactly like the copy path.
            if self.current_checkpoint_head.is_none() {
                self.start_checkpoint();
            }
            if let Some(n) = existing {
                if self.current_checkpoint != self.nodes[n].checkpoint
                    && self.nodes[n].prev_version.map(|h| self.nodes[h].id) != Some(HEAD)
                {
                    return Err(BmError::illegal_state("Head expected"));
                }
            }
        }
        let current_head = self.current_checkpoint_head;

        // Point of no return: from here the view is gone and the bookkeeping is
        // committed on the same path the copy-based release uses.
        let mut plane = match self.views.remove(&id) {
            Some(p) => p,
            None => return Err(BmError::illegal_state(format!("Invalid buffer: {}", id))),
        };
        if let Some(src) = data {
            plane.copy_from_slice(src);
        }
        if let Some(node) = clean_node {
            self.nodes[node].locked = false;
            self.lock_count -= 1;
            self.nodes[node].buf_empty = empty;
            return self.return_to_cache(node, plane);
        }
        self.mod_count += 1;
        self.modified_since_snapshot = true;
        let current_head = match current_head {
            Some(h) => h,
            None => {
                self.pool_plane(plane);
                return Err(BmError::illegal_state("Invalid buffer state"));
            }
        };
        let node = match existing {
            None => self.create_new_buffer_node(id, current_head, None),
            Some(n) => {
                if self.current_checkpoint != self.nodes[n].checkpoint {
                    let head = self.nodes[n].prev_version;
                    self.nodes[n].locked = false;
                    self.create_new_buffer_node(id, current_head, head)
                } else {
                    n
                }
            }
        };
        self.nodes[node].is_dirty = true;
        self.nodes[node].modified = true;
        self.nodes[node].empty = empty;
        self.nodes[node].buf_empty = empty;
        self.nodes[node].locked = false;
        // New bytes become current: any cached image of the previous version
        // must miss on its next lookup.
        self.page_clock += 1;
        self.nodes[node].stamp = self.page_clock;
        if empty {
            self.index_provider.free_index(id);
        }
        self.lock_count -= 1;
        self.return_to_cache(node, plane)
    }

    /// [`Bm::create_buffer`], with the bytes copied into the caller's plane (the
    /// plane is pooled exactly like in [`Bm::copy_buffer_into`]).
    pub fn create_buffer_into(&mut self, dst: &mut [u8]) -> BmResult<i32> {
        let (id, buf) = self.create_buffer()?;
        if buf.len() != dst.len() {
            self.pool_plane(buf);
            return Err(BmError::illegal_arg("Bad buffer size"));
        }
        dst.copy_from_slice(&buf);
        self.pool_plane(buf);
        Ok(id)
    }

    /// `releaseBuffer(DataBuffer buf)` — `dirty` / `empty` are decided by the
    /// caller from its `DataBuffer` (recon R2); the native side never
    /// re-derives them.
    /// Release a buffer whose page plane the caller already owns. The plane is
    /// moved into the cache as-is; `plane_from` consumes it instead of copying.
    pub(crate) fn release_buffer_owned(
        &mut self,
        id: i32,
        data: Vec<u8>,
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        self.pending_owned_plane = Some(data);
        let result = self.release_buffer(id, &[], dirty, empty);
        self.pending_owned_plane = None;
        result
    }

    pub fn release_buffer(
        &mut self,
        id: i32,
        data: &[u8],
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        self.release_buffer_impl(id, data, dirty, empty)
    }

    pub(crate) fn release_buffer_impl(
        &mut self,
        id: i32,
        data: &[u8],
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        self.release_buffer_inner(id, data, dirty, empty)
    }

    pub(crate) fn release_buffer_inner(
        &mut self,
        id: i32,
        data: &[u8],
        dirty: bool,
        empty: bool,
    ) -> BmResult<()> {
        // A page handed out as a zero-copy view has exactly one owner and one
        // exit: `unpin_buffer_view`. Releasing it here would manufacture a new
        // plane from the caller's array, drop the lock count and leave the real
        // plane orphaned in `views`, so the later unpin sees a page it no longer
        // recognises (`Invalid buffer state`, sticky corruption) or silently
        // double-writes. Refuse before any state changes.
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        self.check_recovery_target()?;
        let result = if dirty {
            self.release_dirty_buffer(id, data, empty)
        } else {
            self.release_clean_buffer(id, data, empty)
        };
        match result {
            Ok(()) => {
                #[cfg(test)]
                if dirty && std::mem::take(&mut self.fail_next_dirty_release_after_io) {
                    // Model ClosedException (which Bm does not treat as
                    // corruption) reported after the flush has unlocked the
                    // buffer: no transactional rollback is available.
                    return Err(BmError::closed("injected dirty release failure after I/O"));
                }
                // The one place a single id becomes free (`delete_buffer` ends
                // here). If a chain is rooted at it, that handle's cached id
                // tables now address a node that no longer exists.
                if empty {
                    self.chained_expire_point(id);
                }
                Ok(())
            }
            Err(e) => Err(self.handle_corruption_exception(e)),
        }
    }

    /// BufferMgr.java:1052-1069: a `ClosedException` is *not* corruption.
    pub(crate) fn handle_corruption_exception(&mut self, e: BmError) -> BmError {
        if e.kind() == BmErrorKind::Closed {
            return e;
        }
        self.corrupted_state = true;
        e
    }

    pub(crate) fn release_clean_buffer(&mut self, id: i32, data: &[u8], empty: bool) -> BmResult<()> {
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        let node = match self.get_cached_buffer_node(id)? {
            Some(n) if self.nodes[n].locked => n,
            _ => return Err(BmError::illegal_state("Invalid buffer state")),
        };
        self.nodes[node].locked = false;
        self.lock_count -= 1;
        self.nodes[node].buf_empty = empty;
        let plane = self.plane_from(data);
        self.return_to_cache(node, plane)
    }

    pub(crate) fn release_dirty_buffer(&mut self, id: i32, data: &[u8], empty: bool) -> BmResult<()> {
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        let existing = self.get_cached_buffer_node(id)?;
        if let Some(n) = existing {
            if !self.nodes[n].locked {
                return Err(BmError::illegal_state("Invalid buffer state"));
            }
        }

        self.mod_count += 1;
        self.modified_since_snapshot = true;

        // Establish the current checkpoint if necessary.
        if self.current_checkpoint_head.is_none() {
            self.start_checkpoint();
        }
        let current_head = match self.current_checkpoint_head {
            Some(h) => h,
            None => return Err(BmError::illegal_state("Invalid buffer state")),
        };

        let node = match existing {
            None => self.create_new_buffer_node(id, current_head, None),
            Some(n) => {
                // Buffer should not be in the memory cache.
                if self.nodes[n].buffer.is_some() {
                    return Err(BmError::illegal_state("Invalid buffer state"));
                }
                if self.current_checkpoint != self.nodes[n].checkpoint {
                    let head = self.nodes[n].prev_version;
                    if head.map(|h| self.nodes[h].id) != Some(HEAD) {
                        return Err(BmError::illegal_state("Head expected"));
                    }
                    self.nodes[n].locked = false;
                    self.create_new_buffer_node(id, current_head, head)
                } else {
                    n
                }
            }
        };

        self.nodes[node].is_dirty = true;
        self.nodes[node].modified = true;
        self.nodes[node].empty = empty;
        self.nodes[node].buf_empty = empty;
        self.nodes[node].locked = false;
        // New bytes (or an empty page) become current: any cached image taken
        // from the previous version must miss on its next lookup.
        self.page_clock += 1;
        self.nodes[node].stamp = self.page_clock;

        // Deleted buffer ids go back on the free stack (I5).
        if empty {
            self.index_provider.free_index(id);
        }
        self.lock_count -= 1;
        let plane = self.plane_from(data);
        self.return_to_cache(node, plane)
    }

    /// `deleteBuffer(int id)`.
    ///
    /// A page still handed out as a zero-copy view must go back through
    /// [`Bm::unpin_buffer_view`] first: the view owns the plane, and the delete
    /// path would find the node locked (`Io("Locked buffer: {}")`) and, being
    /// inside the corruption wrapper below, turn a caller mistake into a sticky
    /// corruption. Checked before [`Bm::get_buffer`] and outside the wrapper, so
    /// the rejection leaves `lock_count`, `views`, the node state and
    /// `corrupted_state` untouched and the view stays usable. The corrupted
    /// gate keeps its usual place ahead of this check, so a manager that is
    /// already corrupt still reports `Corrupted BufferMgr state`.
    pub fn delete_buffer(&mut self, id: i32) -> BmResult<()> {
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        if self.views.contains_key(&id) {
            return Err(BmError::illegal_state("Invalid buffer state"));
        }
        let result = (|| -> BmResult<()> {
            let buf = self.get_buffer(id)?;
            self.release_buffer(id, &buf, true, true)
        })();
        match result {
            Ok(()) => {
                #[cfg(test)]
                if std::mem::take(&mut self.fail_next_delete_after_io) {
                    return Err(BmError::closed(
                        "injected physical delete failure after I/O",
                    ));
                }
                Ok(())
            }
            Err(e) => Err(self.handle_corruption_exception(e)),
        }
    }
}
