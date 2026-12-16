use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * Save plane (S3)
     * -------------------------------------------------------------- */

    /// `canSave()` (JavaBufferMgr.java:1469-1477): corruption returns `false`
    /// instead of throwing.
    ///
    /// The native kernel owns a plain buffer file, so the Java
    /// `ManagedBufferFile` branch (`((ManagedBufferFile)sourceFile).canSave()`)
    /// is answered by the host: it is `true` exactly when a source exists and
    /// the manager is not corrupted.
    pub fn can_save(&self) -> bool {
        if self.corrupted_state {
            return false;
        }
        self.source.is_some()
    }

    /// The free-index list of the current generation, ascending — the value
    /// `JavaBufferMgr.doSave` passes to `outFile.setFreeIndexes(...)`
    /// (`indexProvider.getFreeIndexes()`).
    pub fn get_free_indexes(&self) -> Vec<i32> {
        self.index_provider.free_indexes()
    }

    /// Extend or truncate the source logical index extent (L1 B2 recovery).
    pub fn set_index_count(&mut self, count: i32) -> BmResult<()> {
        self.check_recovery_target()?;
        if count < 0 || count > super::super::gbf::MAX_BUFFER_INDEX {
            return Err(BmError::illegal_arg("Bad index count"));
        }
        let wanted = count as usize + INITIAL_BUFFER_TABLE_SIZE as usize;
        self.buffer_table
            .try_reserve_exact(wanted.saturating_sub(self.buffer_table.len()))
            .map_err(|_| BmError::io("Unable to allocate buffer table"))?;
        let old_count = self.index_provider.index_count();
        self.index_provider.restore_index_count(count);
        if count < old_count {
            self.dispose_out_of_range_buffers(count);
        }
        if self.buffer_table.len() < wanted {
            self.buffer_table.resize(wanted, None);
        } else if count < old_count {
            self.buffer_table.truncate(wanted);
        }
        // The extent changed: ids at or above the new count are gone, and any
        // open chain may reference one of them.
        self.bump_chained_epoch();
        Ok(())
    }

    /// Replace the source logical free stack after validating every entry.
    pub fn set_free_index_list(&mut self, indexes: &[i32]) -> BmResult<()> {
        self.check_recovery_target()?;
        let count = self.index_provider.index_count();
        let mut seen = std::collections::HashSet::with_capacity(indexes.len());
        for &index in indexes {
            if index < 0 || index >= count || !seen.insert(index) {
                return Err(BmError::io("Recovery file is corrupt - bad free list"));
            }
        }
        let mut restored = Vec::new();
        restored
            .try_reserve_exact(indexes.len())
            .map_err(|_| BmError::io("Unable to allocate free index list"))?;
        restored.extend_from_slice(indexes);
        self.index_provider.free_indexes = restored;
        // Ids the recovery file calls free may be ids an open chain is using.
        self.bump_chained_epoch();
        Ok(())
    }

    /// Clear the snapshot dirty flag after a successful recovery checkpoint.
    pub fn reset_modified_since_snapshot(&mut self) -> BmResult<()> {
        self.check_recovery_target()?;
        self.modified_since_snapshot = false;
        Ok(())
    }

    pub(crate) fn check_recovery_target(&self) -> BmResult<()> {
        if self.disposed {
            return Err(BmError::closed("Buffer manager is closed"));
        }
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        Ok(())
    }

    /// Recovery is a new baseline: discard all target undo/redo/current
    /// checkpoint history while retaining the current version of each live id.
    /// Mapped/free ids are reconciled afterwards by `apply_recovery_inner`.
    pub(crate) fn clear_recovery_history(&mut self) {
        self.dispose_redo_checkpoints();
        let heads: Vec<NodeId> = self.buffer_table.iter().flatten().copied().collect();
        for head in heads {
            let current = match self.nodes[head].next_version {
                Some(node) if self.nodes[node].id != TAIL => node,
                _ => continue,
            };
            let mut version = self.nodes[current].next_version;
            while let Some(node) = version {
                if self.nodes[node].id == TAIL {
                    break;
                }
                let next = self.nodes[node].next_version;
                self.dispose_node(node, true);
                version = next;
            }
            self.remove_from_checkpoint(current);
            self.nodes[current].checkpoint = 0;
            self.nodes[current].clear_snapshot_taken();
            self.add_to_checkpoint(current, self.baseline_checkpoint_head);
        }
        if let Some(head) = self.current_checkpoint_head.take() {
            self.dispose_node_list(head);
        }
        let old: Vec<NodeId> = self.checkpoint_heads.drain(1..).collect();
        for head in old {
            self.dispose_node_list(head);
        }
        self.current_checkpoint = 0;
        self.has_non_undoable_changes = false;
    }

    pub(crate) fn dispose_out_of_range_buffers(&mut self, count: i32) {
        // Undone nodes are detached from their version chains but remain in the
        // redo checkpoint lists. Remove only entries outside the restored extent
        // so in-range redo remains available without allowing redo to grow it.
        for checkpoint in 0..self.redo_checkpoint_heads.len() {
            let head = self.redo_checkpoint_heads[checkpoint];
            let mut node = self.nodes[head].next_in_checkpoint;
            while let Some(n) = node {
                if self.nodes[n].id == TAIL {
                    break;
                }
                node = self.nodes[n].next_in_checkpoint;
                if self.nodes[n].id >= count {
                    self.dispose_node(n, false);
                }
            }
        }
        for id in count..self.buffer_table.len() as i32 {
            let Some(head) = self.table_get(id) else {
                continue;
            };
            self.table_remove(id);
            let mut version = self.nodes[head].next_version;
            while let Some(node) = version {
                if self.nodes[node].id == TAIL {
                    break;
                }
                let next = self.nodes[node].next_version;
                self.dispose_node(node, true);
                version = next;
            }
            self.dispose_node(head, false);
            if let Some(node) = self.nodes[head].next_version {
                self.dispose_node(node, false);
            }
        }
    }

    /// Apply a fully staged recovery snapshot in design §5 order.
    ///
    /// Validation and all variable-size reservations happen before the first
    /// state change. Cache writes are the only fallible publication step; any
    /// error (including cancellation between stages) makes the corruption flag
    /// sticky, so no caller can use a partially recovered manager.
    pub fn apply_recovery(
        &mut self,
        index_count: i32,
        free_indexes: &[i32],
        mut buffers: Vec<(i32, Vec<u8>)>,
        cancel: &dyn Fn() -> bool,
    ) -> BmResult<()> {
        let result = self.apply_recovery_inner(index_count, free_indexes, &mut buffers, cancel);
        if result.is_err() {
            self.corrupted_state = true;
        } else {
            // Recovery replaces the whole id space; no pre-recovery handle can
            // describe what came out of the file.
            self.bump_chained_epoch();
        }
        result
    }

    pub(crate) fn apply_recovery_inner(
        &mut self,
        index_count: i32,
        free_indexes: &[i32],
        buffers: &mut Vec<(i32, Vec<u8>)>,
        cancel: &dyn Fn() -> bool,
    ) -> BmResult<()> {
        if cancel() {
            return Err(BmError::cancelled());
        }
        self.check_recovery_target()?;
        if index_count < 0 || index_count > super::super::gbf::MAX_BUFFER_INDEX {
            return Err(BmError::illegal_arg("Bad index count"));
        }
        if self.lock_count != 0 {
            return Err(BmError::illegal_state(
                "Attempted recovery while buffers are locked",
            ));
        }
        let mut free = std::collections::HashSet::with_capacity(free_indexes.len());
        for &index in free_indexes {
            if index < 0 || index >= index_count || !free.insert(index) {
                return Err(BmError::io("Recovery file is corrupt - bad free list"));
            }
        }
        let mut source_ids = std::collections::HashSet::with_capacity(buffers.len());
        for (id, data) in buffers.iter() {
            if data.len() != self.buffer_size.max(0) as usize {
                return Err(BmError::illegal_arg("Bad buffer size"));
            }
            if *id < 0 || *id >= index_count || free.contains(id) || !source_ids.insert(*id) {
                return Err(BmError::io("Recovery file is corrupt - bad buffer map"));
            }
        }
        buffers.sort_unstable_by_key(|(id, _)| *id);

        #[cfg(test)]
        {
            self.recovery_cache_writes = 0;
        }
        // Reserve everything needed by index/free restoration and node creation
        // before publishing even the index count.
        let wanted_table = index_count as usize + INITIAL_BUFFER_TABLE_SIZE as usize;
        self.buffer_table
            .try_reserve_exact(wanted_table.saturating_sub(self.buffer_table.len()))
            .map_err(|_| BmError::io("Unable to allocate buffer table"))?;
        self.nodes
            .try_reserve_exact(buffers.len().saturating_mul(3))
            .map_err(|_| BmError::io("Unable to allocate buffer nodes"))?;
        let mut restored_free = Vec::new();
        restored_free
            .try_reserve_exact(free_indexes.len())
            .map_err(|_| BmError::io("Unable to allocate free index list"))?;
        restored_free.extend_from_slice(free_indexes);
        self.index_provider.restore_index_count(index_count);
        self.dispose_out_of_range_buffers(index_count);
        self.buffer_table.truncate(wanted_table);
        if self.buffer_table.len() < wanted_table {
            self.buffer_table.resize(wanted_table, None);
        }
        if cancel() {
            return Err(BmError::cancelled());
        }
        self.index_provider.free_indexes = restored_free;
        self.clear_recovery_history();

        // A restored free id must not expose a populated target node. Keep the
        // node and its bytes for Java-compatible reuse, but make it unreadable.
        for &id in free_indexes {
            if let Some(node) = self.get_cached_buffer_node(id)? {
                self.nodes[node].empty = true;
                self.nodes[node].buf_empty = true;
                self.nodes[node].modified = true;
                self.nodes[node].is_dirty = true;
            }
        }

        let baseline = self.baseline_checkpoint_head;
        for (id, data) in buffers {
            if cancel() {
                return Err(BmError::cancelled());
            }
            let cache_index = self.cache_index_provider.allocate_index();
            #[cfg(test)]
            {
                self.recovery_cache_writes += 1;
                if self.cache_write_fail_at == Some(self.recovery_cache_writes) {
                    return Err(BmError::io("injected cache write failure"));
                }
            }
            {
                let cache = self
                    .cache_file
                    .as_mut()
                    .ok_or_else(|| BmError::io("Cache file closed"))?;
                cache.put_buffer(cache_index, *id, false, Some(data))?;
            }
            let node = match self.get_cached_buffer_node(*id)? {
                Some(node) => {
                    if self.nodes[node].buffer.is_some() {
                        drop(self.take_from_cache(node));
                    }
                    if self.nodes[node].disk_cache_index >= 0 {
                        self.cache_index_provider
                            .free_index(self.nodes[node].disk_cache_index);
                    }
                    self.remove_from_checkpoint(node);
                    self.add_to_checkpoint(node, baseline);
                    node
                }
                None => self.create_new_buffer_node(*id, baseline, None),
            };
            self.nodes[node].checkpoint = 0;
            self.nodes[node].disk_cache_index = cache_index;
            self.nodes[node].buf_empty = false;
            self.nodes[node].locked = false;
            self.nodes[node].empty = false;
            self.nodes[node].modified = true;
            self.nodes[node].is_dirty = false;
            self.nodes[node].clear_snapshot_taken();
        }
        if cancel() {
            return Err(BmError::cancelled());
        }
        self.checkpoint()?;
        if cancel() {
            return Err(BmError::cancelled());
        }
        self.reset_modified_since_snapshot()?;
        Ok(())
    }

    /// `save(comment, monitor)` (JavaBufferMgr.java:1845-1916), kernel side.
    ///
    /// Writes the current generation into `out_path` (the file the host
    /// obtained from `ManagedBufferFile.getSaveFile()`), then leaves the
    /// rebaselining of the in-memory state to the host, exactly where Java
    /// `BufferMgr.save` calls `doSetSourceFile` after `saveCompleted`.
    ///
    /// The comment never reaches the buffer file (Java only stores it in the
    /// version file), so it is not part of the kernel ABI.
    pub fn save(&mut self, out_path: &Path, cancel: &dyn Fn() -> bool) -> BmResult<()> {
        if self.disposed {
            return Err(BmError::closed("Buffer manager is closed"));
        }
        self.unpin_all();
        if self.source.is_none() {
            return Err(BmError::io("Save not allowed"));
        }
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        if self.lock_count != 0 {
            return Err(BmError::io("Attempted save while buffers are locked"));
        }
        self.transfer_to_out_file(out_path, false, cancel)
    }

    /// `saveAs(outFile, associate, monitor)` (JavaBufferMgr.java:1930-1973),
    /// kernel side.  The target must be empty; `associate` stays host-side.
    pub fn save_as(&mut self, out_path: &Path, cancel: &dyn Fn() -> bool) -> BmResult<()> {
        if self.disposed {
            return Err(BmError::closed("Buffer manager is closed"));
        }
        self.unpin_all();
        if self.corrupted_state {
            return Err(BmError::io("Corrupted BufferMgr state"));
        }
        if self.lock_count != 0 {
            return Err(BmError::io("Attempted saveAs while buffers are locked"));
        }
        self.transfer_to_out_file(out_path, true, cancel)
    }

    /// `JavaBufferMgr.doSave` (JavaBufferMgr.java:1982-2052): write every
    /// dirty/allocated buffer of the current generation into `out_path`, then
    /// the free chain (`setFreeIndexes`) and every cache-file parameter.
    ///
    /// `require_empty` selects the `saveAs` check on the target
    /// (`outFile.getIndexCount() != 0`).
    pub(crate) fn transfer_to_out_file(
        &mut self,
        out_path: &Path,
        require_empty: bool,
        cancel: &dyn Fn() -> bool,
    ) -> BmResult<()> {
        if cancel() {
            return Err(BmError::cancelled());
        }
        // A Java `new LocalBufferFile(file, bufferSize)` never writes the
        // header (LocalBufferFile.java:244-266), so an empty file is a fresh
        // buffer file.  The save() target is the session's pre-save scratch
        // file, whose Java side writes whole buffers before the header exists
        // (LocalManagedBufferFile.PreSaveTask copies through put()), so a
        // non-empty target that is not a buffer file yet is restarted: the
        // kernel streams every allocated buffer anyway.
        let mut out = if fs::metadata(out_path).map(|m| m.len()).unwrap_or(0) == 0 {
            BufferFile::create(out_path, self.buffer_size)?
        } else {
            match BufferFile::open(out_path, false) {
                Ok(f) => f,
                Err(_e) if !require_empty => BufferFile::create(out_path, self.buffer_size)?,
                Err(e) => return Err(e.into()),
            }
        };
        if require_empty && out.index_count() != 0 {
            return Err(BmError::illegal_arg("Empty buffer file must be provided"));
        }
        let pre_save_cnt = out.index_count();
        let index_cnt = self.index_provider.index_count();
        for id in 0..index_cnt {
            if cancel() {
                return Err(BmError::cancelled());
            }
            let n = match self.get_cached_buffer_node(id)? {
                Some(n) => n,
                None if id >= pre_save_cnt && !self.index_provider.is_free(id) => {
                    self.get_buffer_node(id, true)?
                }
                None => continue,
            };
            // `if (!node.empty && (id >= preSaveCnt || node.checkpoint != 0 ||
            //  node.modified))` — JavaBufferMgr.java:2003/2031.  Empty buffers
            // are never streamed (the free list carries them).
            let write = {
                let nd = &self.nodes[n];
                !(nd.empty || nd.buf_empty)
                    && (id >= pre_save_cnt || nd.checkpoint != 0 || nd.modified)
            };
            if !write {
                continue;
            }
            self.load_cached_node(n)?;
            if let Some(data) = self.nodes[n].buffer.as_deref() {
                out.put_buffer(id, id, false, Some(data))?;
            }
        }
        if cancel() {
            return Err(BmError::cancelled());
        }
        let free = self.index_provider.free_indexes();
        out.set_free_indexes(&free)?;
        // `for (String name : cacheFile.getParameterNames()) outFile.setParameter(...)`
        let params: Vec<(String, i32)> = match self.cache_file.as_ref() {
            Some(cache) => cache
                .param_names()
                .into_iter()
                .filter_map(|name| cache.get_param(&name).map(|value| (name, value)))
                .collect(),
            None => Vec::new(),
        };
        for (name, value) in params {
            out.set_param(&name, value)?;
        }
        out.close()?;
        Ok(())
    }
}
