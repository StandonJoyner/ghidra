use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * Simple accessors
     * -------------------------------------------------------------- */

    pub fn buffer_size(&self) -> i32 {
        self.buffer_size
    }

    /// Number of buffer planes the cache can ever grow to. Read-lease pin
    /// budgets are derived from this so a lease can never exhaust the manager.
    pub fn max_cache_pages(&self) -> usize {
        self.max_cache_size.max(1) as usize
    }

    #[cfg(test)]
    pub fn fail_next_dirty_release_after_io(&mut self) {
        self.fail_next_dirty_release_after_io = true;
    }

    #[cfg(test)]
    pub fn fail_next_delete_after_io(&mut self) {
        self.fail_next_delete_after_io = true;
    }

    pub fn lock_count(&self) -> i32 {
        self.lock_count
    }

    pub fn is_corrupted(&self) -> bool {
        self.corrupted_state
    }

    /// Sticky corruption flag (recon R8).
    pub fn set_corrupted_state(&mut self) {
        self.corrupted_state = true;
    }

    pub fn is_disposed(&self) -> bool {
        self.disposed
    }

    pub fn source_path(&self) -> Option<&Path> {
        self.source_path.as_deref()
    }

    /// Number of live native managers registered on this manager's source file
    /// (0 for an in-memory cache manager with no source file).
    pub fn shared_handle_count(&self) -> usize {
        self.share.as_ref().map_or(0, PathShare::handles)
    }

    /// True when another native manager is open on the same source file. A
    /// native table engine must not use its cross-operation image cache then:
    /// the two managers do not share a `mod_count`, so neither can observe the
    /// other's writes.
    pub fn is_shared(&self) -> bool {
        self.shared_handle_count() > 1
    }

    pub fn cache_file_path(&self) -> &Path {
        &self.cache_file_path
    }

    /// Read a user parameter from the manager's cache-file parameter table.
    pub fn get_parameter(&self, name: &str) -> Option<i32> {
        self.cache_file.as_ref()?.get_param(name)
    }

    /// Set a user parameter in the manager's cache-file parameter table.
    ///
    /// `save_as` serializes this table, matching `BufferMgr.setParameter`.
    pub fn set_parameter(&mut self, name: &str, value: i32) -> BmResult<()> {
        self.check_recovery_target()?;
        match self.cache_file.as_mut() {
            Some(cache) => Ok(cache.set_param(name, value)?),
            None => Err(BmError::closed("Cache file closed")),
        }
    }

    /// Set the explicit header parameter order supplied by the Java facade.
    pub fn set_parameter_order(&mut self, names: &[&str]) -> BmResult<()> {
        self.check_recovery_target()?;
        match self.cache_file.as_mut() {
            Some(cache) => {
                cache.set_param_order(names.iter().map(|name| (*name).to_owned()).collect());
                Ok(())
            }
            None => Err(BmError::closed("Cache file closed")),
        }
    }

    /// `IndexProvider.getIndexCount()` — logical extent, including free indexes.
    pub fn index_count(&self) -> i32 {
        self.index_provider.index_count()
    }

    /// Whether `id` names an allocated buffer index, excluding free and
    /// out-of-range indexes without pinning or loading the buffer.
    pub fn is_allocated(&self, id: i32) -> bool {
        id >= 0 && id < self.index_provider.index_count() && !self.index_provider.is_free(id)
    }

    /// `getAllocatedBufferCount()` (BufferMgr.java:2114).
    pub fn allocated_count(&self) -> i32 {
        self.index_provider.index_count() - self.index_provider.free_index_count()
    }

    /// `getFreeBufferCount()` (BufferMgr.java:2118).
    pub fn free_count(&self) -> i32 {
        self.index_provider.free_index_count()
    }

    /// `getMaxUndos()` (BufferMgr.java:597) — returns `maxCheckpoints`, which
    /// already carries the upstream `+1`.
    pub fn max_undos(&self) -> i32 {
        self.max_checkpoints
    }

    pub fn mod_count(&self) -> i64 {
        self.mod_count
    }

    /// Stamp of the current version of `id`, or `None` when the manager has no
    /// readable version for it. A page image cached outside BufferMgr is valid
    /// only while this value is unchanged. Unlike `mod_count`, the stamp is per
    /// page, so a write to another table's page does not invalidate this one.
    pub fn page_version(&self, id: i32) -> Option<u64> {
        // A pinned page cannot be replaced or dirty-released until the pin set
        // is flushed, so the version recorded at pin time stays valid and costs
        // one hash lookup instead of the two below.
        if let Some(version) = self.pinned.get(&id) {
            return Some(*version);
        }
        let head = self.table_get(id)?;
        let current = self.nodes[head].next_version?;
        Some(self.nodes[current].stamp)
    }

    /* ---- L1′ step 3: transaction-scoped page pins ---- */

    /// Enable transaction pinning with at most `limit` pages; `0` disables and
    /// flushes. The caller (a table session) sets this from its own switch.
    pub fn set_pin_limit(&mut self, limit: usize) -> BmResult<()> {
        self.pin_limit = limit;
        if limit == 0 {
            self.unpin_all();
        }
        Ok(())
    }

    pub fn pin_limit(&self) -> usize {
        self.pin_limit
    }

    pub fn pinned_count(&self) -> usize {
        self.pinned.len()
    }

    pub fn pin_epoch(&self) -> u64 {
        self.pin_epoch
    }

    /// Pin an already-cached page until the next flush. Never loads from the
    /// source file: pinning must not turn a cache hit into I/O. Returns true
    /// when the page is now pinned; false when pinning is disabled, the page is
    /// not cached, or the pin set is full.
    pub fn pin_buffer_cached(&mut self, id: i32) -> bool {
        if self.pin_limit == 0 {
            return false;
        }
        if self.pinned.contains_key(&id) {
            return true;
        }
        if self.pinned.len() >= self.pin_limit {
            return false;
        }
        let Ok(Some(node)) = self.get_cached_buffer_node(id) else {
            return false;
        };
        let nodes = &self.nodes[node];
        if nodes.locked || nodes.empty || nodes.buf_empty || nodes.buffer.is_none() {
            return false;
        }
        // Record the version this pin freezes. Only a readable version can be
        // pinned; an unversioned page keeps the per-operation path.
        let Some(current) = self.nodes[node].next_version else {
            return false;
        };
        let version = self.nodes[current].stamp;
        self.nodes[node].locked = true;
        self.lock_count += 1;
        self.pinned.insert(id, version);
        true
    }

    /// Release every transaction pin. Idempotent and safe at any boundary
    /// (checkpoint, undo, redo, save, close), so `lock_count` can return to zero.
    pub fn unpin_all(&mut self) {
        let ids: Vec<i32> = self.pinned.drain().map(|(id, _)| id).collect();
        for id in ids {
            // The pin was taken on the current version node, not the chain head.
            let node = self.get_cached_buffer_node(id).ok().flatten();
            if let Some(node) = node {
                if self.nodes[node].locked {
                    self.nodes[node].locked = false;
                    self.lock_count -= 1;
                }
            }
        }
        self.pin_epoch = self.pin_epoch.wrapping_add(1);
    }

    /// Drop one pin, used before handing its plane back to a write path.
    pub(crate) fn unpin_buffer(&mut self, id: i32) {
        if self.pinned.remove(&id).is_some() {
            let node = self.get_cached_buffer_node(id).ok().flatten();
            if let Some(node) = node {
                if self.nodes[node].locked {
                    self.nodes[node].locked = false;
                    self.lock_count -= 1;
                }
            }
            self.pin_epoch = self.pin_epoch.wrapping_add(1);
        }
    }

    /// JavaBufferMgr.java:1237 — `currentCheckpoint != 0 || currentCheckpointHead
    /// != null || hasNonUndoableChanges`.  The `!= 0` test is against the
    /// 0-based baseline id, so a fresh manager (currentCheckpoint == 0, no open
    /// checkpoint, nothing packed) reports `false`.
    pub fn is_changed(&self) -> bool {
        self.current_checkpoint != 0
            || self.current_checkpoint_head.is_some()
            || self.has_non_undoable_changes
    }

    pub fn modified_since_snapshot(&self) -> bool {
        self.modified_since_snapshot
    }

    /// Exposed for the S1 fidelity tests (BufferMgr.java:509/2059/473).
    pub fn has_non_undoable_changes(&self) -> bool {
        self.has_non_undoable_changes
    }

    pub fn cache_stats(&self) -> CacheStats {
        CacheStats {
            hits: self.cache_hits,
            misses: self.cache_misses,
            low_water: self.low_water_mark,
            cache_size: self.cache_size,
            buffers_on_hand: self.buffers_on_hand,
        }
    }

    /// BufferMgr.java:2079-2083.
    pub fn reset_cache_stats(&mut self) {
        self.cache_hits = 0;
        self.cache_misses = 0;
        self.low_water_mark = self.cache_size - 1;
    }

    /// BufferMgr.java:2085-2112.
    pub fn status_info(&self) -> String {
        let mut s = String::new();
        if self.corrupted_state {
            s.push_str("BufferMgr is Corrupt!\n");
        }
        s.push_str(&format!("Checkpoints: {}", self.current_checkpoint));
        if let Some(p) = &self.source_path {
            s.push_str(&format!("\n Source file: {}", p.display()));
        }
        s.push_str(&format!(
            "\n Cache file: {}",
            self.cache_file_path.display()
        ));
        s.push_str(&format!("\n Buffer size: {}", self.buffer_size));
        s.push_str(&format!("\n Cache size: {}", self.cache_size));
        s.push_str(&format!("\n Cache hits: {}", self.cache_hits));
        s.push_str(&format!("\n Cache misses: {}", self.cache_misses));
        s.push_str(&format!("\n Locked buffers: {}", self.lock_count));
        s.push_str(&format!(
            "\n Low water buffer count: {}",
            self.low_water_mark
        ));
        s.push('\n');
        s
    }
}
