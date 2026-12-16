use super::*;

/// Staged field-key write transaction (DA133): node images are loaded
/// once, manipulated purely, and written back at the end, so any refusal
/// before commit leaves the tree untouched. Every loaded/created buffer
/// is released exactly once -- dirty at commit, clean on abort -- because
/// `get_buffer` locks the node and a leaked lock wedges the table.
pub(crate) struct FieldkeyTxn {
    pub(crate) bm: Arc<Mutex<Bm>>,
    pub(crate) images: std::collections::HashMap<i32, Vec<u8>>,
    pub(crate) dirty: Vec<i32>,
    pub(crate) loaded: Vec<i32>,
    pub(crate) created: Vec<i32>,
    /// Chained buffers created by this transaction (G7). Their bytes live in
    /// ordinary buffers the txn never stages, so an abort has to delete them
    /// explicitly or the file keeps an orphan chain.
    pub(crate) chains: Vec<i32>,
}

/// Borrowed [`FieldkeyTxn::images`] entry handed out by
/// [`FieldkeyTxn::load`]. The caller mutates the slice in place and calls
/// [`FieldkeyTxn::stage_image`] when done; the page itself is never copied
/// on the way in or out.
pub(crate) enum TxnImage<'a> {
    Borrowed(&'a mut Vec<u8>),
}

impl FieldkeyTxn {
    /// Borrow the staged image for `id`, loading it on first touch. The
    /// caller mutates and hands the image back through
    /// [`Self::stage_image`]; the previous `load`/`stage` pair cloned the
    /// whole page twice per node (once to hand out, once to stage back), so
    /// a steady-state write paid ~2d+1 whole-page copies for d levels.
    pub(crate) fn load(&mut self, id: i32) -> Result<TxnImage<'_>, i32> {
        if self.images.contains_key(&id) {
            return Ok(TxnImage::Borrowed(self.images.get_mut(&id).unwrap()));
        }
        let image = lock_bm(&self.bm)
            .get_buffer(id)
            .map_err(|error| internal(&error.message().to_owned()))?;
        self.loaded.push(id);
        self.images.insert(id, image);
        Ok(TxnImage::Borrowed(self.images.get_mut(&id).unwrap()))
    }

    /// Borrow the (possibly staged) image for an already-touched `id` when
    /// the caller needs it without handing it back. Falls back to
    /// [`Self::load`] (and therefore records the page in `loaded`) when the
    /// id was never touched.
    pub(crate) fn image(&mut self, id: i32) -> Result<Vec<u8>, i32> {
        match self.load(id)? {
            TxnImage::Borrowed(image) => Ok(image.clone()),
        }
    }

    /// Hand a mutated borrowed image back: the image stays in `images`, so
    /// this only records dirtiness. The borrow must have come from
    /// [`Self::load`] for the same `id`.
    pub(crate) fn stage_image(&mut self, id: i32) {
        if !self.dirty.contains(&id) {
            self.dirty.push(id);
        }
    }

    pub(crate) fn stage(&mut self, id: i32, image: Vec<u8>) {
        if !self.dirty.contains(&id) {
            self.dirty.push(id);
        }
        self.images.insert(id, image);
    }

    pub(crate) fn alloc_zeroed(&mut self) -> Result<(i32, Vec<u8>), i32> {
        // A fresh file manager can hand out buffer 0, which is never a
        // valid table root (the long-key open path consumes the low ids
        // for its system tables first; the field-key open does not yet).
        // Skip it: released dirty like any created buffer, so it stays
        // allocated-but-unused and the next allocation is ours to link.
        let (id, mut buf) = loop {
            let allocated = lock_bm(&self.bm)
                .create_buffer()
                .map_err(|error| internal(&error.message().to_owned()))?;
            if allocated.0 != 0 {
                break allocated;
            }
            lock_bm(&self.bm)
                .release_buffer(allocated.0, &allocated.1, true, false)
                .map_err(|error| internal(&error.message().to_owned()))?;
        };
        buf.fill(0);
        self.created.push(id);
        self.images.insert(id, buf.clone());
        Ok((id, buf))
    }

    pub(crate) fn abort(&mut self) {
        for id in std::mem::take(&mut self.chains) {
            let mut bm = lock_bm(&self.bm);
            if let Ok(mut chain) = crate::db::chained::ChainedBuffer::open(&mut bm, id) {
                let _ = chain.delete(&mut bm);
            }
        }
        let ids: Vec<i32> = self
            .created
            .iter()
            .chain(self.loaded.iter())
            .copied()
            .collect();
        let mut released: Vec<i32> = Vec::new();
        for id in ids {
            if !released.contains(&id) {
                released.push(id);
                if let Some(image) = self.images.remove(&id) {
                    let _ = lock_bm(&self.bm).release_buffer_owned(id, image, false, false);
                }
            }
        }
    }

    pub(crate) fn commit(&mut self) -> Result<(), i32> {
        let dirty: Vec<i32> = self.dirty.clone();
        for id in &dirty {
            match self.images.remove(id) {
                Some(image) => lock_bm(&self.bm)
                    .release_buffer_owned(*id, image, true, false)
                    .map_err(|error| internal(&error.message().to_owned()))?,
                None => lock_bm(&self.bm)
                    .release_buffer(*id, &[], true, false)
                    .map_err(|error| internal(&error.message().to_owned()))?,
            }
        }
        for id in self.loaded.clone() {
            if !dirty.contains(&id) {
                match self.images.remove(&id) {
                    Some(image) => {
                        let _ = lock_bm(&self.bm).release_buffer_owned(id, image, false, false);
                    }
                    None => {
                        let _ = lock_bm(&self.bm).release_buffer(id, &[], false, false);
                    }
                }
            }
        }
        // Created chains stay live at commit; only the abort list is dropped.
        self.chains.clear();
        Ok(())
    }

    /// Create a chained buffer holding `body` and return its id (G7). The id
    /// goes into the leaf record in place of the body.
    pub(crate) fn create_chain(&mut self, body: &[u8]) -> Result<i32, i32> {
        let id = {
            let mut bm = lock_bm(&self.bm);
            let mut chain = crate::db::chained::ChainedBuffer::new(body.len() as i32, &mut bm)
                .map_err(crate::db::ffi_bmgr::map_bm)?;
            chain
                .put(&mut bm, 0, body)
                .map_err(crate::db::ffi_bmgr::map_bm)?;
            chain.buffer_id()
        };
        self.chains.push(id);
        Ok(id)
    }

    /// Resize an existing chain and rewrite its bytes (Java
    /// `updateRecord` reuse branch, `VarKeyRecordNode.java:690-693`).
    pub(crate) fn rewrite_chain(&mut self, id: i32, body: &[u8]) -> Result<(), i32> {
        let mut bm = lock_bm(&self.bm);
        let mut chain = crate::db::chained::ChainedBuffer::open(&mut bm, id)
            .map_err(crate::db::ffi_bmgr::map_bm)?;
        chain
            .set_size(&mut bm, body.len() as i32, false)
            .map_err(crate::db::ffi_bmgr::map_bm)?;
        chain
            .put(&mut bm, 0, body)
            .map_err(crate::db::ffi_bmgr::map_bm)?;
        Ok(())
    }

    /// Release a chain the leaf no longer references (body shrank back inline,
    /// or the row was deleted).
    pub(crate) fn release_chain(&mut self, id: i32) -> Result<(), i32> {
        let mut bm = lock_bm(&self.bm);
        let mut chain = crate::db::chained::ChainedBuffer::open(&mut bm, id)
            .map_err(crate::db::ffi_bmgr::map_bm)?;
        chain.delete(&mut bm).map_err(crate::db::ffi_bmgr::map_bm)?;
        Ok(())
    }
}

/// Lazily create the chained buffer for one write call, caching the id in
/// `slot` so a retried attempt (split, alternate leaf) reuses the chain.
pub(crate) fn ensure_chain(txn: &mut FieldkeyTxn, slot: &mut Option<i32>, body: &[u8]) -> Result<i32, i32> {
    match *slot {
        Some(id) => Ok(id),
        None => {
            let id = txn.create_chain(body)?;
            *slot = Some(id);
            Ok(id)
        }
    }
}

pub(crate) fn fieldkey_write(table: u64, key: &[u8], body: Option<&[u8]>) -> Result<(i32, bool), i32> {
    let cell = table_cell(table)?;
    let mut engine = lock(&cell);
    validate_bm(&engine)?;
    ensure_usable(&engine)?;
    let outcome = fieldkey_write_in(&mut engine, key, body);
    // G6 (A13): every successful field-key write records one event, including
    // an in-place same-key update (`inserted = false`) — the event names the
    // operation, not whether a row appeared. A refused write records nothing,
    // which is what Java does: it traces nothing when the write throws
    // (`db/Table.java:1319-1321` is reached only after success for the
    // field-keyed path, `:871-879`). A field-keyed record has no long key,
    // so the event carries `GN_EVENT_NO_KEY` rather than a fabricated number.
    if outcome.is_ok() {
        let table_num = table_number(&engine);
        let bm = Arc::clone(&engine.bm);
        match body {
            Some(body) => crate::db::events::emit(
                &bm,
                crate::db::events::GN_EV_PUT_FIELDKEY,
                table_num,
                crate::db::events::GN_EVENT_NO_KEY,
                body.len() as i32,
            ),
            None => crate::db::events::emit(
                &bm,
                crate::db::events::GN_EV_DELETE_FIELDKEY,
                table_num,
                crate::db::events::GN_EVENT_NO_KEY,
                0,
            ),
        }
    }
    outcome
}
