use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * §2.1 checkpoint plane
     * -------------------------------------------------------------- */

    /// `atCheckpoint()` (invariant I1).
    pub fn at_checkpoint(&self) -> bool {
        self.current_checkpoint_head.is_none()
    }

    /// `checkpoint()`.  Note the upstream javadoc claims the redo stack is
    /// cleared here, but the code only drops `currentCheckpointHead`
    /// (BufferMgr.java:1199); the redo stack is cleared by the next
    /// `startCheckpoint` (BufferMgr.java:1230).  Copied verbatim.
    pub fn checkpoint(&mut self) -> BmResult<bool> {
        self.check_recovery_target()?;
        // Transaction pins are flushed at the commit boundary. Doing it here,
        // rather than trusting each caller, is what guarantees lock_count zero.
        self.unpin_all();
        if self.current_checkpoint_head.is_none() {
            return Ok(false);
        }
        if self.lock_count != 0 {
            return Err(BmError::illegal_state(format!(
                "Can't checkpoint with locked buffers ({} locks found)",
                self.lock_count
            )));
        }
        self.current_checkpoint_head = None;
        Ok(true)
    }

    /// `hasUndoCheckpoints()`.
    pub fn has_undo(&self) -> bool {
        self.checkpoint_heads.len() > 1
    }

    /// `hasRedoCheckpoints()`.
    pub fn has_redo(&self) -> bool {
        !self.redo_checkpoint_heads.is_empty()
    }

    /// `getAvailableUndoCount()`.
    pub fn undo_count(&self) -> i32 {
        self.checkpoint_heads.len() as i32 - 1
    }

    /// `getAvailableRedoCount()`.
    pub fn redo_count(&self) -> i32 {
        self.redo_checkpoint_heads.len() as i32
    }

    /* ------------------------------------------------------------------ *
     * G2 (A04): engine-owned transaction boundary
     * ------------------------------------------------------------------ */

    /// Open (or re-enter) a transaction and return the depth after the call.
    ///
    /// Java's `DBHandle.startTransaction` (`DBHandle.java:480-494`) is
    /// single-level and throws when a transaction is already open; the
    /// same-thread nesting A04 asks for lives one layer up, in
    /// `DomainObjectDBTransaction.activeEntries`
    /// (`DomainObjectDBTransaction.java:37/:129-158`). This is that count sunk
    /// into the engine: the outermost begin records the starting write count
    /// and the cached change state, an inner begin only raises the depth, and
    /// only the outermost commit/abort crosses the checkpoint boundary.
    pub fn txn_begin(&mut self) -> i64 {
        if self.txn_depth == 0 {
            self.txn_starting_mod_count = self.mod_count;
            self.txn_cached_changed = self.is_changed();
        }
        self.txn_depth += 1;
        self.txn_depth
    }

    /// Current nesting depth; `0` means no transaction is open.
    pub fn txn_depth(&self) -> i64 {
        self.txn_depth
    }

    /// G6 (A13): record one row-level event at its production point.
    ///
    /// The transaction number and the visibility flag are stamped by the queue
    /// as it appends; the depth is the live G2 depth, so an event produced
    /// inside a nested transaction proves its own nesting (`design §1.2`).
    pub(crate) fn record_event(&mut self, kind: i32, table_num: i64, key: i64, len: i32) {
        let depth = self.txn_depth;
        self.events.push(kind, table_num, key, len, depth as i32);
    }

    /// U7 (A14/A15): record one memory-domain event together with its full
    /// parameters (design §4.3). Same stamping as [`Bm::record_event`]: the
    /// queue assigns `seq`/`txn`/`visible`, the depth is the live G2 depth.
    pub(crate) fn record_event_detailed(
        &mut self,
        kind: i32,
        table_num: i64,
        key: i64,
        len: i32,
        detail: crate::db::events::GnMemEventDetail,
    ) -> i64 {
        let depth = self.txn_depth;
        self.events
            .push_detailed(kind, table_num, key, len, depth as i32, Some(detail))
    }

    /// LS-2 E1: record one code-domain fact. Same stamping rule as
    /// [`Bm::record_event`] and [`Bm::record_event_detailed`]: `seq`, `txn`,
    /// `visible` and suppression come from the queue, and the depth is the
    /// live G2 depth. Writes no table and changes no cache.
    pub(crate) fn record_code_event_detailed(
        &mut self,
        kind: i32,
        table_num: i64,
        key: i64,
        detail: crate::db::events::GnCodeEventDetail,
    ) -> i64 {
        let depth = self.txn_depth;
        self.events
            .push_code_detailed(kind, table_num, key, depth as i32, detail)
    }

    /// G6 (A13): record a transaction boundary.
    ///
    /// Only the outermost `begin` (`depth == 1`) opens a new transaction
    /// number, mirroring `TraceSink.txnBegin` (`TraceSink.java:121-124`); a
    /// boundary is never attributed to a table or a row.
    pub(crate) fn record_txn_boundary(&mut self, kind: i32) {
        if kind == crate::db::events::GN_EV_TXN_BEGIN {
            self.events.begin_txn();
        }
        self.record_event(kind, 0, crate::db::events::GN_EVENT_NO_KEY, 0);
    }

    /// Whether a transaction is open (`DBHandle.isTransactionActive`, `:439-441`).
    pub fn txn_is_active(&self) -> bool {
        self.txn_depth > 0
    }

    /// Close one transaction level.
    ///
    /// Returns `Ok(true)` when the outermost level committed a checkpoint,
    /// `Ok(false)` when an inner level closed or nothing was pending (Java
    /// `DBHandle.doEndTransaction` `:543` skips the checkpoint when the manager
    /// is already at a checkpoint), and `Err` when no transaction is open
    /// (`DBHandle.checkTransaction` `:417-424`).
    pub fn txn_commit(&mut self) -> BmResult<bool> {
        if self.txn_depth == 0 {
            return Err(BmError::illegal_state("no transaction is open".to_owned()));
        }
        self.txn_depth -= 1;
        if self.txn_depth > 0 {
            return Ok(false);
        }
        // `DBHandle.doEndTransaction` (`DBHandle.java:532-551`): flush native
        // pins, skip the checkpoint when nothing moved, and cache the change
        // state from the checkpoint result.
        self.unpin_all();
        let committed = if self.at_checkpoint() {
            false
        } else {
            self.checkpoint()?
        };
        self.txn_cached_changed = self.is_changed();
        Ok(committed)
    }

    /// Close one transaction level, undoing the outermost level's pages.
    ///
    /// Returns `Ok(true)` when an undo ran (`DBHandle.java:554-557`
    /// `bufferMgr.undo(false)`), `Ok(false)` when there was nothing to undo or
    /// an inner level closed, and `Err` when no transaction is open.
    pub fn txn_abort(&mut self) -> BmResult<bool> {
        if self.txn_depth == 0 {
            return Err(BmError::illegal_state("no transaction is open".to_owned()));
        }
        self.txn_depth -= 1;
        if self.txn_depth > 0 {
            return Ok(false);
        }
        self.unpin_all();
        let undone = if self.at_checkpoint() {
            false
        } else {
            self.undo(false)?
        };
        self.txn_cached_changed = self.is_changed();
        Ok(undone)
    }

    /// Java `DBHandle.isChanged` (`DBHandle.java:790-795`): inside a
    /// transaction the starting write count decides, outside it the state
    /// cached by the last boundary does.
    pub fn txn_is_changed(&self) -> bool {
        if self.txn_cached_changed {
            return true;
        }
        self.txn_depth > 0 && self.txn_starting_mod_count != self.mod_count
    }

    /// Java `DBHandle.canUndo` (`DBHandle.java:653-655`).
    pub fn txn_can_undo(&self) -> bool {
        self.txn_depth == 0 && self.has_undo()
    }

    /// Refresh the cached change state — Java `DBHandle.cacheChangedState`
    /// (`DBHandle.java:566-569`), called after commit, abort, undo and redo.
    pub fn txn_cache_changed(&mut self) {
        self.txn_cached_changed = self.is_changed();
    }

    /// `startCheckpoint()` (JavaBufferMgr.java:1244-1262).  The pre-increment at
    /// :1250 is load-bearing: with `currentCheckpoint` seeded to -1
    /// (JavaBufferMgr.java:67) the constructor's call installs checkpoint 0 as
    /// the baseline, and every later checkpoint is 1, 2, ... as in Java.
    pub(crate) fn start_checkpoint(&mut self) {
        self.dispose_redo_checkpoints();
        self.current_checkpoint += 1;
        let cp = self.current_checkpoint;
        let head = self.new_node(HEAD, cp);
        let tail = self.new_node(TAIL, cp);
        self.nodes[head].next_in_checkpoint = Some(tail);
        self.nodes[tail].prev_in_checkpoint = Some(head);
        self.checkpoint_heads.push(head);
        self.current_checkpoint_head = Some(head);
        self.pack_checkpoints();
    }

    /// `packCheckpoints()` (BufferMgr.java:484-510).
    pub(crate) fn pack_checkpoints(&mut self) {
        if self.checkpoint_heads.len() as i32 <= self.max_checkpoints {
            return;
        }
        let cp_head = self.checkpoint_heads[1]; // oldest checkpoint (not baseline)
        let mut cur = self.nodes[cp_head].next_in_checkpoint;
        while let Some(n) = cur {
            if self.nodes[n].id == TAIL {
                break;
            }
            let baseline = self.nodes[n].next_version;
            let cp_next = self.nodes[n].next_in_checkpoint;
            if let Some(b) = baseline {
                if self.nodes[b].id != TAIL {
                    // Discard the old baseline buffer node.
                    self.dispose_node(b, true);
                }
            }
            // This node becomes the new baseline version.
            self.nodes[n].checkpoint = 0;
            let base_head = self.baseline_checkpoint_head;
            self.add_to_checkpoint(n, base_head);
            cur = cp_next;
        }
        self.checkpoint_heads.remove(1);
        self.has_non_undoable_changes = true;
    }

    /// `disposeNode(node, isVersioned)` (BufferMgr.java:518-531).
    pub(crate) fn dispose_node(&mut self, n: NodeId, is_versioned: bool) {
        self.remove_from_checkpoint(n);
        if is_versioned {
            self.remove_from_version(n);
        }
        if let Some(buf) = self.take_from_cache(n) {
            self.free_buffers.push(buf);
        }
        if self.nodes[n].disk_cache_index >= 0 {
            let idx = self.nodes[n].disk_cache_index;
            self.cache_index_provider.free_index(idx);
            self.nodes[n].disk_cache_index = -1;
        }
    }

    /// `disposeNodeList(head)` (BufferMgr.java:537-544).
    pub(crate) fn dispose_node_list(&mut self, head: NodeId) {
        let mut cur = self.nodes[head].next_in_checkpoint;
        while let Some(n) = cur {
            if self.nodes[n].id == TAIL {
                break;
            }
            let next = self.nodes[n].next_in_checkpoint;
            self.dispose_node(n, false);
            cur = next;
        }
    }

    /// `disposeRedoCheckpoints()` (BufferMgr.java:549-558).
    pub(crate) fn dispose_redo_checkpoints(&mut self) {
        if self.redo_checkpoint_heads.is_empty() {
            return;
        }
        let heads: Vec<NodeId> = self.redo_checkpoint_heads.drain(..).collect();
        for h in heads {
            self.dispose_node_list(h);
        }
    }

    /// `undo(boolean redoable)` (BufferMgr.java:1284-1367 / JavaBufferMgr.java:1301-1384).
    ///
    /// The per-id reconciliation of `node.empty` against the index provider is
    /// invariant I5 (recon §2.2).  It fails loudly exactly where Java fails - a
    /// false return from `indexProvider.allocateIndex(id)` (JavaBufferMgr.java
    /// :1350-1352) - and nowhere else: `indexProvider.freeIndex` is called
    /// unconditionally in Java (:1355-1358) because it has no failure mode.
    pub fn undo(&mut self, redoable: bool) -> BmResult<bool> {
        self.check_recovery_target()?;
        self.unpin_all();
        if self.lock_count != 0 {
            return Err(BmError::illegal_state(format!(
                "Can't undo with locked buffers ({} locks found)",
                self.lock_count
            )));
        }
        let ix = self.checkpoint_heads.len() as i32 - 1;
        if ix < 1 {
            return Ok(false);
        }
        self.modified_since_snapshot = true;

        let cp_head = self.checkpoint_heads.remove(ix as usize);
        let src_index_cnt = match &self.source {
            Some(s) => s.index_count(),
            None => 0,
        };
        let mut revised_index_cnt = self.index_provider.index_count();

        let mut cur = self.nodes[cp_head].next_in_checkpoint;
        while let Some(n) = cur {
            if self.nodes[n].id == TAIL {
                break;
            }
            let id = self.nodes[n].id;
            let old_ver = match self.nodes[n].next_version {
                Some(v) => v,
                None => {
                    return Err(BmError::illegal_state(format!(
                        "Undo aborted: buffer {} has no previous version",
                        id
                    )))
                }
            };
            let cp_next = self.nodes[n].next_in_checkpoint;
            self.remove_from_version(n);
            let old_prev = self.nodes[old_ver].prev_version;
            if old_prev.map(|p| self.nodes[p].id) != Some(HEAD) {
                return Err(BmError::illegal_state(format!(
                    "Undo aborted: Head expected for buffer {}",
                    id
                )));
            }

            if self.nodes[old_ver].id == TAIL {
                // No older version: the buffer did not exist before.
                self.table_remove(id);
                if self.source.is_none() || id >= src_index_cnt {
                    revised_index_cnt = revised_index_cnt.min(id);
                } else if !self.nodes[n].empty {
                    self.index_provider.free_index(id);
                }
            } else {
                if self.nodes[n].empty {
                    // Node was removed within the checkpoint - reallocate if appropriate
                    // (JavaBufferMgr.java:1346-1353).  Java checks the return of
                    // indexProvider.allocateIndex and throws AssertException() when the
                    // index was not free, so that mismatch is a real Java reconciliation
                    // failure; the "previous checkpoint not empty" test mirrors
                    // `if (!oldVer.empty)`.
                    if !self.nodes[old_ver].empty && !self.index_provider.allocate_index_at(id) {
                        return Err(BmError::illegal_state(format!(
                            "Undo index reconciliation failed: buffer {} should be free but is not",
                            id
                        )));
                    }
                } else if self.nodes[old_ver].empty {
                    // Node was re-allocated within this checkpoint
                    // (JavaBufferMgr.java:1355-1358).  Java calls
                    // indexProvider.freeIndex unconditionally: IndexProvider.freeIndex has
                    // no failure mode, so there is no reconciliation to perform here and
                    // no guard may be invented.
                    self.index_provider.free_index(id);
                }
                self.nodes[old_ver].clear_snapshot_taken();
            }
            cur = cp_next;
        }

        self.index_provider.truncate(revised_index_cnt);

        if redoable {
            self.redo_checkpoint_heads.push(cp_head);
        } else {
            self.dispose_node_list(cp_head);
            self.dispose_redo_checkpoints();
        }

        let prev = self.checkpoint_heads[(ix - 1) as usize];
        self.current_checkpoint = self.nodes[prev].checkpoint;
        self.current_checkpoint_head = None;
        // Undo frees and re-allocates ids and truncates the index extent, so
        // every open chain's cached id tables are suspect from here on.
        self.bump_chained_epoch();
        Ok(true)
    }

    /// `redo()` (BufferMgr.java:1374-1446 / JavaBufferMgr.java:1391-1463).
    ///
    /// Same reconciliation rule as `undo`: only a false `allocateIndex` return is a
    /// failure (JavaBufferMgr.java:1418-1420, :1442-1444); the free path
    /// (:1433-1439) is unconditional in Java and has no guard here.
    pub fn redo(&mut self) -> BmResult<bool> {
        self.check_recovery_target()?;
        self.unpin_all();
        if self.lock_count != 0 {
            return Err(BmError::illegal_state(format!(
                "Can't redo with locked buffers ({} locks found)",
                self.lock_count
            )));
        }
        if self.redo_checkpoint_heads.is_empty() {
            return Ok(false);
        }
        self.modified_since_snapshot = true;

        let cp_head = match self.redo_checkpoint_heads.pop() {
            Some(h) => h,
            None => return Ok(false),
        };
        let mut cur = self.nodes[cp_head].next_in_checkpoint;
        while let Some(n) = cur {
            if self.nodes[n].id == TAIL {
                break;
            }
            let id = self.nodes[n].id;
            let cp_next = self.nodes[n].next_in_checkpoint;
            match self.table_get(id) {
                None => {
                    if !self.index_provider.allocate_index_at(id) {
                        return Err(BmError::illegal_state(format!(
                            "Redo index reconciliation failed: buffer {} should be free but is not",
                            id
                        )));
                    }
                    if self.nodes[n].empty {
                        self.index_provider.free_index(id);
                    }
                    self.nodes[n].clear_snapshot_taken();
                    self.create_new_buffer_list(id, n);
                }
                Some(head) => {
                    let cur_ver = self.nodes[head].next_version;
                    let cur_empty = cur_ver.map(|v| self.nodes[v].empty).unwrap_or(false);
                    if self.nodes[n].empty {
                        // Node was removed within checkpoint - free it if appropriate
                        // (JavaBufferMgr.java:1433-1439).  As in undo, Java frees
                        // unconditionally and only asserts on the allocate path below.
                        if !cur_empty {
                            self.index_provider.free_index(id);
                        }
                    } else if cur_empty && !self.index_provider.allocate_index_at(id) {
                        return Err(BmError::illegal_state(format!(
                            "Redo index reconciliation failed: buffer {} should be free but is not",
                            id
                        )));
                    }
                    self.nodes[n].clear_snapshot_taken();
                    self.add_to_version(n, head);
                }
            }
            cur = cp_next;
        }

        self.checkpoint_heads.push(cp_head);
        self.current_checkpoint = self.nodes[cp_head].checkpoint;
        self.current_checkpoint_head = None;
        // Redo re-allocates and frees ids exactly like undo.
        self.bump_chained_epoch();
        Ok(true)
    }

    /// `setMaxUndos(int)` (BufferMgr.java:567-577).  `maxUndos < 0` restores the
    /// default; `maxCheckpoints` is always `maxUndos + 1`.
    pub fn set_max_undos(&mut self, max_undos: i32) -> BmResult<()> {
        self.check_recovery_target()?;
        self.max_checkpoints = if max_undos < 0 {
            DEFAULT_CHECKPOINT_COUNT
        } else {
            max_undos + 1
        };
        while self.checkpoint_heads.len() as i32 > self.max_checkpoints {
            self.pack_checkpoints();
        }
        self.dispose_redo_checkpoints();
        Ok(())
    }

    /// `clearCheckpoints()` (BufferMgr.java:582-591).
    ///
    /// `setMaxUndos(oldMaxCheckpoints)` re-applies the `+1`, so every call
    /// raises the undo cap by one.  That is the upstream behaviour.
    pub fn clear_checkpoints(&mut self) -> BmResult<()> {
        self.check_recovery_target()?;
        // faithful to BufferMgr.clearCheckpoints (DA27-recon §2.4): upstream +1 drift preserved
        let old_max_checkpoints = self.max_checkpoints;
        self.checkpoint()?;
        self.set_max_undos(0)?;
        self.set_max_undos(old_max_checkpoints)?;
        Ok(())
    }
}
