use super::*;

impl Bm {

    /* -------------------------------------------------------------- *
     * Open `ChainedBuffer` handles (C1, M1)
     * -------------------------------------------------------------- */

    /// Register a freshly created chain under the id of its first node
    /// (`gn_chained_create`).
    ///
    /// The creator is the first owner (`refs = 1`). Java creates the object and
    /// hands it to exactly one caller, so a live entry under a freshly allocated
    /// id would mean the index provider handed out an id that is still open —
    /// refused rather than silently shared. An expired entry (its chain was
    /// freed under it) is replaced: the ids it describes are gone, this chain is
    /// a new one.
    pub fn chained_register(&mut self, chained: ChainedBuffer) -> BmResult<i32> {
        let id = chained.get_id();
        if id < 0 {
            return Err(BmError::illegal_state("Invalid Buffer"));
        }
        if let Some(existing) = self.chained_handles.get(&id) {
            if !existing.expired && existing.epoch == self.chained_epoch {
                return Err(BmError::illegal_state(format!(
                    "Chained buffer in use: {}",
                    id
                )));
            }
        }
        let epoch = self.chained_epoch;
        self.chained_handles.insert(
            id,
            ChainedHandle {
                chained,
                refs: 1,
                epoch,
                expired: false,
            },
        );
        Ok(id)
    }

    /// Add one owner to an already open chain (`gn_chained_open` on an id that
    /// is open). Returns `false` when there is no live handle, so the caller
    /// builds a fresh one from the pages.
    ///
    /// Java never closes a `ChainedBuffer`, and nothing stops two objects from
    /// being built over one id; native must follow that model or `gn_chained_open`
    /// would fail on the second one. Both owners share the handle's id tables,
    /// which is safe precisely because neither can diverge from the other.
    pub fn chained_ref(&mut self, id: i32) -> bool {
        let stale = match self.chained_handles.get(&id) {
            Some(handle) => handle.expired || handle.epoch != self.chained_epoch,
            None => return false,
        };
        if stale {
            // Dropped here, not returned as an error: this is an `open`, and a
            // stale entry must not stop the caller from reading the pages.
            self.chained_handles.remove(&id);
            return false;
        }
        if let Some(handle) = self.chained_handles.get_mut(&id) {
            handle.refs += 1;
        }
        true
    }

    /// Number of open chained-buffer handles (diagnostics / tests).
    pub fn chained_handle_count(&self) -> usize {
        self.chained_handles.len()
    }

    /// Number of owners of handle `id` (0 when it is not open).
    pub fn chained_ref_count(&self, id: i32) -> u32 {
        self.chained_handles
            .get(&id)
            .map(|handle| handle.refs)
            .unwrap_or(0)
    }

    /// `Bm`-level epoch the handles are compared against.
    pub fn chained_epoch(&self) -> u64 {
        self.chained_epoch
    }

    /// Every open handle's id tables may now be stale: some operation freed or
    /// reassigned buffer ids behind their backs.
    pub(crate) fn bump_chained_epoch(&mut self) {
        self.chained_epoch = self.chained_epoch.wrapping_add(1);
        // Nobody holds a handle today, so nothing to check; the bump is the
        // whole record. `u64` wraps only after 2^64 invalidating operations, at
        // which point a handle opened at epoch 0 would be accepted again — that
        // is 5.8e11 years of undos per second, so the wrap is not defended.
    }

    /// Buffer id `id` was freed from the outside: expire every open chain that
    /// addresses it.
    ///
    /// One id at a time, not a global epoch bump: `delete_buffer` is called once
    /// per node by a chain delete, and invalidating every handle each time would
    /// make an unrelated `close`/`length` fail for no reason. The lookup is the
    /// chain's own id tables (`ChainedBuffer::owns_id`), which is why the root
    /// *and* a freed data/index node count — a freed id can be reallocated to a
    /// foreign page, and the cached table would then read or write somebody
    /// else's bytes instead of failing.
    ///
    /// Called from the one place where a single id becomes free
    /// (`release_buffer_inner` with `empty`, which is the tail of
    /// `delete_buffer`); bulk invalidations bump [`Bm::chained_epoch`] instead.
    pub(crate) fn chained_expire_point(&mut self, id: i32) {
        for handle in self.chained_handles.values_mut() {
            if handle.chained.owns_id(id) {
                handle.expired = true;
            }
        }
    }

    /// Run `f` with the open handle `id`, which is taken out of the registry for
    /// the duration so `f` can hold `&mut Bm` **and** `&mut ChainedBuffer` at the
    /// same time — the chain's read/write paths need both.
    ///
    /// The handle goes back on every path, so a call that fails (bad range,
    /// corrupt node) leaves the chain exactly as usable as before. An id that is
    /// not open is `IllegalState`, which is what a closed or never-opened handle
    /// reports.
    ///
    /// A handle whose id tables may no longer describe this chain is **not**
    /// repaired: it is dropped from the registry and the call fails with
    /// `Chained buffer handle expired: <id>`. That is the only honest answer —
    /// `length` would otherwise keep returning the old size and `get`/`put`
    /// would address freed or reused nodes, i.e. silently read or write the wrong
    /// pages. Dropping it makes the failure recoverable: the caller reopens the
    /// id and gets a handle built from the current pages.
    pub fn with_chained<T>(
        &mut self,
        id: i32,
        f: impl FnOnce(&mut Bm, &mut ChainedBuffer) -> BmResult<T>,
    ) -> BmResult<T> {
        let mut handle = match self.chained_handles.remove(&id) {
            Some(handle) => handle,
            None => {
                return Err(BmError::illegal_state(format!(
                    "Chained buffer not open: {}",
                    id
                )))
            }
        };
        if handle.expired || handle.epoch != self.chained_epoch {
            return Err(BmError::illegal_state(format!(
                "Chained buffer handle expired: {}",
                id
            )));
        }
        let result = f(self, &mut handle.chained);
        self.chained_handles.insert(id, handle);
        result
    }

    /// Mark an open handle as no longer describing a chain.
    ///
    /// `append` frees the source chain's nodes and leaves its head id pointing at
    /// nothing, so the kernel must not keep serving reads from the tables it
    /// still holds. Marking it expired makes every later call fail like an
    /// external delete does — the shell then drops its object, which is exactly
    /// the Java state (`firstBufferId == -1`, both tables null).
    pub fn chained_absorb(&mut self, id: i32) {
        if let Some(handle) = self.chained_handles.get_mut(&id) {
            handle.expired = true;
        }
    }

    /// Drop one owner of the handle; the last one removes it (Java `ChainedBuffer`
    /// has no close, but the shell's `dispose` needs one).
    ///
    /// Only the registry entry goes away — every write already went through
    /// `release_buffer`, so the chain on disk is complete and the id can be
    /// reopened. Idempotent: an id that is not open is not an error. A stale
    /// handle is dropped outright (there is nothing left to release).
    pub fn chained_close(&mut self, id: i32) {
        let stale = match self.chained_handles.get(&id) {
            Some(handle) => handle.expired || handle.epoch != self.chained_epoch,
            None => return,
        };
        if stale {
            self.chained_handles.remove(&id);
            return;
        }
        let mut last = false;
        if let Some(handle) = self.chained_handles.get_mut(&id) {
            handle.refs = handle.refs.saturating_sub(1);
            last = handle.refs == 0;
        }
        if last {
            self.chained_handles.remove(&id);
        }
    }

    /// Delete the whole chain (Java `ChainedBuffer.delete()`) and drop its
    /// handle.
    ///
    /// Each node goes through `delete_buffer`, so the deletion is checkpointed
    /// like the Java `deleteBuffer` loop and an `undo` brings the chain back.
    /// On failure the handle goes back with its owner count intact: the chain is
    /// only partly deleted (`delete` frees data nodes first, index nodes last),
    /// so the caller must be able to retry or leak the remainder deliberately.
    ///
    /// **Delete wins over owners.** Java's `delete()` destroys the chain for
    /// everybody — the other `ChainedBuffer` objects built over the id keep their
    /// now-meaningless ids and fail on their next read. Leaving the handle
    /// registered with `refs - 1` would instead keep a chain that no longer
    /// exists addressable, which is the silent-wrong-pages mode this whole epoch
    /// machinery exists to prevent. The observable consequence is that the other
    /// owners get `Chained buffer not open: <id>` (state error, retryable by
    /// reopening — which fails on the freed first node) rather than a partial
    /// chain.
    pub fn chained_delete(&mut self, id: i32) -> BmResult<()> {
        let mut handle = match self.chained_handles.remove(&id) {
            Some(handle) => handle,
            None => {
                return Err(BmError::illegal_state(format!(
                    "Chained buffer not open: {}",
                    id
                )))
            }
        };
        if handle.expired || handle.epoch != self.chained_epoch {
            return Err(BmError::illegal_state(format!(
                "Chained buffer handle expired: {}",
                id
            )));
        }
        match handle.chained.delete(self) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.chained_handles.insert(id, handle);
                Err(e)
            }
        }
    }

    /// Read `len` bytes of chain `id` into the zero-copy plane of the page
    /// `plane_id` (`gn_chained_get_into`, C1 M1).
    ///
    /// `plane_id` must be a page the caller already holds as a view
    /// ([`Bm::create_buffer_view`] / [`Bm::pin_buffer_view`]). The plane is moved
    /// out of `views` for the duration and put back on every path, so the pointer
    /// the caller was given stays valid, the node stays locked and the page stays
    /// as dirty as it was. Nothing here releases the page: `unpin_buffer_view`
    /// still owns the dirty/unpin accounting, so a write that lands through this
    /// entry is checkpointed exactly like one that went through `put`.
    pub fn chained_get_into(
        &mut self,
        id: i32,
        offset: i32,
        plane_id: i32,
        dst_offset: i32,
        len: i32,
    ) -> BmResult<()> {
        let plane_len = match self.views.get(&plane_id) {
            Some(plane) => plane.len(),
            None => {
                return Err(BmError::illegal_state(format!(
                    "Invalid buffer: {}",
                    plane_id
                )))
            }
        };
        // The destination range is checked before anything leaves `self`, and the
        // chain range is checked by `get_into` before it writes a byte, so a bad
        // request leaves the view, the handle and the lock count exactly as they
        // were (the plane goes back into `views` on that error path).
        let start = dst_offset as i64;
        let end = start + len as i64;
        if dst_offset < 0 || len < 0 || end > plane_len as i64 {
            return Err(BmError::illegal_arg("Bad buffer size"));
        }
        let (start, end) = (start as usize, end as usize);
        let mut plane = match self.views.remove(&plane_id) {
            Some(plane) => plane,
            None => {
                return Err(BmError::illegal_state(format!(
                    "Invalid buffer: {}",
                    plane_id
                )))
            }
        };
        let result = self.with_chained(id, |m, chained| {
            chained.get_into(m, offset, &mut plane[start..end])
        });
        self.views.insert(plane_id, plane);
        result
    }

    pub(crate) fn delete_cache_file(&mut self) {
        if let Some(mut f) = self.cache_file.take() {
            let _ = f.close();
            let _ = f.delete();
        }
        if !self.cache_file_path.as_os_str().is_empty() && self.cache_file_path.exists() {
            let _ = fs::remove_file(&self.cache_file_path);
        }
    }
}
