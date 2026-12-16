use super::*;

/// Owns all nodes and variable chains touched by one engine operation. Bm pins
/// are retained from the first get/create until the final release, so dirty
/// bytes never require a cache unload/reload cycle. Dirty bytes are flushed
/// exactly once by an explicit successful `release_all`. Aborted operations
/// discard staged bytes, preserve retired chains, and free newly created chains.
/// The journal is operation-local, not a second transaction log.
///
/// With a store attached, a node that is already imaged is taken without a
/// BufferMgr get: a read-only operation keeps it unpinned for its whole life, a
/// write operation re-takes the pin only if the node is actually published
/// (see [`OpJournal::release_all`]).
pub(crate) struct OpJournal {
    pub(crate) bm: Arc<Mutex<Bm>>,
    pub(crate) store: Option<Arc<Mutex<NodeImageStore>>>,
    pub(crate) read_only: bool,
    /// P6: image entries carry the page version they were read at, and a hit
    /// requires it to still match `Bm::page_version`. Off keeps the historical
    /// whole-store generation check.
    pub(crate) page_versions: bool,
    pub(crate) nodes: HashMap<i32, CachedNode>,
    /// Ids handed out by this operation, in first-touch order.
    pub(crate) touched: Vec<i32>,
    /// `Bm::mod_count` growth attributable to this operation's own releases.
    /// Shared with the variable-leaf chain writer, which also dirties buffers.
    pub(crate) mod_delta: Rc<Cell<i64>>,
    pub(crate) chains: Rc<RefCell<ChainJournal>>,
    /// Clean internal pages released by this write, kept as zero-copy images so
    /// the next put can descend without re-taking their pins.
    pub(crate) clean_internal_images: Vec<(i32, Arc<Vec<u8>>)>,
    /// Byte-precise undo records for this operation; see [`UndoLog`].
    pub(crate) undo: Rc<RefCell<UndoLog>>,
    #[cfg(test)]
    pub(crate) fail_chain_put: Rc<Cell<bool>>,
}

impl OpJournal {
    pub(crate) fn new(bm: Arc<Mutex<Bm>>) -> Self {
        Self::build(bm, None, false)
    }

    pub(crate) fn with_store(
        bm: Arc<Mutex<Bm>>,
        store: Arc<Mutex<NodeImageStore>>,
        read_only: bool,
    ) -> Self {
        Self::build(bm, Some(store), read_only)
    }

    pub(crate) fn build(
        bm: Arc<Mutex<Bm>>,
        store: Option<Arc<Mutex<NodeImageStore>>>,
        read_only: bool,
    ) -> Self {
        OpJournal {
            bm,
            store,
            read_only,
            page_versions: false,
            nodes: HashMap::new(),
            touched: Vec::new(),
            mod_delta: Rc::new(Cell::new(0)),
            chains: Rc::new(RefCell::new(ChainJournal::default())),
            clean_internal_images: Vec::new(),
            undo: Rc::new(RefCell::new(if read_only {
                UndoLog::default()
            } else {
                UndoLog::with_capacity(4096)
            })),
            #[cfg(test)]
            fail_chain_put: Rc::new(Cell::new(false)),
        }
    }

    /// P6: validate store hits by page version instead of the store-wide
    /// `mod_count` generation, so a write to another table's page leaves this
    /// table's images alive.
    pub(crate) fn enable_page_versions(&mut self) {
        self.page_versions = true;
    }

    /// Re-arm a pooled journal for the next operation. Every allocation it grew
    /// last time (node map, touched list, undo arena) is kept and cleared, so a
    /// put no longer pays a fresh map + 4 KiB arena + two Vecs.
    pub(crate) fn reset(
        &mut self,
        bm: Arc<Mutex<Bm>>,
        store: Option<Arc<Mutex<NodeImageStore>>>,
        read_only: bool,
    ) {
        self.bm = bm;
        self.store = store;
        self.read_only = read_only;
        self.page_versions = false;
        self.nodes.clear();
        self.touched.clear();
        self.clean_internal_images.clear();
        self.mod_delta.set(0);
        match Rc::get_mut(&mut self.chains) {
            Some(chains) => *chains.borrow_mut() = ChainJournal::default(),
            None => self.chains = Rc::new(RefCell::new(ChainJournal::default())),
        }
        match Rc::get_mut(&mut self.undo) {
            Some(undo) => undo.borrow_mut().reset(),
            None => {
                self.undo = Rc::new(RefCell::new(if read_only {
                    UndoLog::default()
                } else {
                    UndoLog::with_capacity(4096)
                }))
            }
        }
        #[cfg(test)]
        self.fail_chain_put.set(false);
    }

    /// Ids touched by this operation; a committed write evicts their images.
    pub(crate) fn touched(&self) -> &[i32] {
        &self.touched
    }

    /// Clean internal pages released by this write, as images to re-insert after
    /// the operation's own eviction. Empty for reads and for pages that were
    /// dirtied in this operation.
    pub(crate) fn take_clean_internal_images(&mut self) -> Vec<(i32, Arc<Vec<u8>>)> {
        std::mem::take(&mut self.clean_internal_images)
    }

    /// `Bm::mod_count` growth attributable to this operation's own releases.
    pub(crate) fn mod_delta(&self) -> i64 {
        self.mod_delta.get()
    }

    /// The shared counter, so other writers in this operation (variable-record
    /// chains) can report their own `mod_count` growth.
    pub(crate) fn mod_delta_cell(&self) -> Rc<Cell<i64>> {
        Rc::clone(&self.mod_delta)
    }

    /// Run `body` against `Bm` and account for any `mod_count` it produces, so
    /// the caller can tell its own writes apart from a foreign writer's.
    pub(crate) fn with_bm<R>(&mut self, body: impl FnOnce(&mut Bm) -> R) -> R {
        let mut bm = lock(&self.bm);
        let before = bm.mod_count();
        let output = body(&mut bm);
        self.mod_delta
            .set(self.mod_delta.get() + bm.mod_count() - before);
        output
    }

    pub(crate) fn chain_journal(&self) -> Rc<RefCell<ChainJournal>> {
        Rc::clone(&self.chains)
    }

    #[cfg(test)]
    pub(crate) fn fail_next_chain_put(&self) {
        self.fail_chain_put.set(true);
    }

    #[cfg(test)]
    pub(crate) fn chain_put_failure(&self) -> Rc<Cell<bool>> {
        Rc::clone(&self.fail_chain_put)
    }

    /// Best-effort physical cleanup. Keep the first error and continue so one
    /// damaged chain does not pin buffers or prevent cleanup of other chains.
    pub(crate) fn cleanup_chains(&mut self, ids: Vec<i32>) -> Result<(), i32> {
        let mut first_error = None;
        for id in ids {
            let result = self.with_bm(|bm| {
                let mut chain = ChainedBuffer::open(bm, id)
                    .map_err(|error| internal(&error.message().to_owned()))?;
                chain
                    .delete(bm)
                    .map_err(|error| internal(&error.message().to_owned()))
            });
            if let Err(error) = result {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    pub(crate) fn remember(&mut self, id: i32, node: &Node, created: bool, pinned: bool) {
        self.touched.push(id);
        self.nodes.insert(
            id,
            CachedNode {
                cell: Rc::clone(&node.cell),
                created,
                deleted: false,
                pinned,
            },
        );
    }

    pub(crate) fn get(&mut self, id: i32) -> Result<Node, i32> {
        // A read-only operation never mutates a node, so its per-operation map
        // adds nothing: the image store is the cache and the same id is visited
        // once per descent. Skipping the map also skips its allocation.
        if !self.read_only {
            if let Some(cached) = self.nodes.get(&id) {
                let undo = (!cached.created).then(|| Rc::clone(&self.undo));
                return Ok(Node {
                    buffer_id: id,
                    cell: Rc::clone(&cached.cell),
                    undo,
                });
            }
        }

        // A validated image skips BufferMgr and the structural parse entirely.
        // Only reads use it: serving a write from a shared image would force a
        // 16 KiB copy-on-write promotion of the whole page, while a BufferMgr
        // get/release of the same (hot) page costs ~0.07 µs and needs no copy.
        if self.read_only {
            if let Some(store) = &self.store {
                let image = if self.page_versions {
                    // Scoped mode: the image is valid only while the page still
                    // carries the version it was read at. A write to any other
                    // page id leaves this entry alone.
                    let version = lock(&self.bm).page_version(id);
                    lock(store).get_versioned(id, version)
                } else {
                    lock(store).get(id)
                };
                if let Some(image) = image {
                    let node = Node::from_shared(id, image);
                    // Only the touched list is observable: pinning (optional)
                    // and write eviction (not a read). No node-map entry.
                    self.touched.push(id);
                    return Ok(node);
                }
            }
        }

        let page_versions = self.page_versions && self.read_only;
        let (bytes, page_version) = self.with_bm(|bm| {
            let bytes = bm
                .get_buffer(id)
                .map_err(|error| internal(&error.message().to_owned()))?;
            let version = page_versions.then(|| bm.page_version(id)).flatten();
            Ok::<(Vec<u8>, Option<u64>), i32>((bytes, version))
        })?;
        let parsed = Node::parse(id, &bytes);
        if let Err(error) = parsed {
            self.with_bm(|bm| {
                let _ = bm.release_buffer(id, &bytes, false, false);
            });
            return Err(error);
        }

        // Read-only operations hand the pin straight back after caching the
        // image and then read through that same image, so no page is copied.
        // Write operations keep the pin for a single get/dirty-release pair;
        // clean internal pages are turned back into images on release (see
        // `release_all`), dirty ones are evicted at commit.
        let store = self.store.clone();
        let read_only = self.read_only;
        let node = if read_only {
            if let Some(store) = &store {
                let image = Arc::new(bytes);
                self.with_bm(|bm| {
                    bm.release_buffer(id, image.as_slice(), false, false)
                        .map_err(|error| internal(&error.message().to_owned()))
                })?;
                match page_version {
                    Some(version) => {
                        lock(store).insert_versioned(id, Arc::clone(&image), version);
                    }
                    None => {
                        lock(store).insert(id, Arc::clone(&image));
                    }
                }
                Node::from_shared(id, image)
            } else {
                Node::from_validated(id, bytes)
            }
        } else {
            Node::from_validated(id, bytes).with_undo(Rc::clone(&self.undo))
        };
        let pinned = !(read_only && store.is_some());
        if read_only && store.is_some() {
            self.touched.push(id);
        } else {
            self.remember(id, &node, false, pinned);
        }
        Ok(node)
    }

    pub(crate) fn create(
        &mut self,
        node_type: u8,
        previous_leaf: i32,
        next_leaf: i32,
    ) -> Result<Node, i32> {
        if node_type != 0 && node_type != 1 && node_type != 2 {
            return Err(internal("unsupported node type"));
        }
        let (id, mut original_bytes) = self.with_bm(|bm| {
            bm.create_buffer()
                .map_err(|error| internal(&error.message().to_owned()))
        })?;
        original_bytes.fill(0);
        original_bytes[0] = node_type;
        if node_type == 1 || node_type == 2 {
            write_i32(&mut original_bytes, 5, previous_leaf);
            write_i32(&mut original_bytes, 9, next_leaf);
        }
        let mut node = match Node::from_bytes(id, original_bytes.clone()) {
            Ok(node) => node,
            Err(_) => {
                self.with_bm(|bm| {
                    let _ = bm.release_buffer(id, &original_bytes, true, true);
                });
                return Err(internal("failed to initialize node header"));
            }
        };
        self.touched.push(id);
        if let Some(cell) = Rc::get_mut(&mut node.cell) {
            cell.get_mut().original = Some(NodeBytes::Owned(original_bytes));
        }
        self.nodes.insert(
            id,
            CachedNode {
                cell: Rc::clone(&node.cell),
                created: true,
                deleted: false,
                pinned: true,
            },
        );
        node.write(self, true)?;
        Ok(node)
    }

    pub(crate) fn mark_dirty(&mut self, id: i32, dirty: bool) -> Result<(), i32> {
        let cached = self
            .nodes
            .get(&id)
            .ok_or_else(|| internal("node is not owned by this cache"))?;
        cached.cell.borrow_mut().dirty |= dirty;
        Ok(())
    }

    /// Stage deletion until the operation commits. No buffer is pinned here;
    /// BufferMgr performs the physical free and its undo/redo bookkeeping. The
    /// id's image is evicted immediately: `start_checkpoint`/`delete_buffer`
    /// never bump `mod_count`, so no later coherence check would catch it.
    pub(crate) fn delete_buffer(&mut self, id: i32) -> Result<(), i32> {
        if let Some(store) = &self.store {
            lock(store).remove(id);
        }
        let cached = self
            .nodes
            .get_mut(&id)
            .ok_or_else(|| internal("node is not owned by this cache"))?;
        cached.deleted = true;
        cached.cell.borrow_mut().dirty = false;
        Ok(())
    }

    /// Release every staged node exactly once, using modified bytes for dirty
    /// nodes and original bytes for clean or deleted nodes. Deleted nodes are
    /// unlocked before physical deletion. Retired chains are freed only after
    /// every node has published successfully. Any failure quarantines the caller's
    /// table: a post-publication cleanup failure may leave harmless unreachable
    /// chains, while a node failure may be partial and must preserve every chain
    /// for BufferMgr recovery. The caller must not publish a new root on failure.
    ///
    /// Returns the image ids this commit invalidates: everything it touched
    /// except clean internal pages, whose images stay coherent (their page
    /// version did not move) and are re-used by the next operation.
    pub(crate) fn release_all(&mut self) -> Result<Vec<i32>, i32> {
        let mut first_error = None;
        let mut deleted = Vec::new();
        let mut evict = Vec::new();
        let journal = std::mem::take(&mut *self.chains.borrow_mut());
        // Drain instead of take: the map keeps its allocation for the next
        // operation, which is re-armed by `reset`.
        let mut nodes = std::mem::take(&mut self.nodes);
        // Hoisted so the BufferMgr guard below does not conflict with `&mut self`.
        let mut clean_images = std::mem::take(&mut self.clean_internal_images);
        // One BufferMgr lock for the whole release loop instead of one per node.
        let mut bm = lock(&self.bm);
        let mod_before = bm.mod_count();
        for (id, cached) in nodes.drain() {
            let dirty = !cached.deleted && cached.cell.borrow().dirty;
            let deleted_node = cached.deleted;
            if !cached.pinned {
                if deleted_node {
                    // No pin to hand back; the physical free below re-takes it.
                    deleted.push(id);
                    evict.push(id);
                    continue;
                }
                if !dirty {
                    // Image-backed and never published: nothing to write back.
                    // A clean internal page's image is still valid, so the commit
                    // keeps it instead of evicting what it just read.
                    let is_internal = cached.cell.borrow().bytes.as_slice().first() == Some(&0);
                    if !is_internal {
                        evict.push(id);
                    }
                    continue;
                }
                // The image-backed node skipped BufferMgr on the way in. Re-take
                // the pin so this stays a get/dirty-release pair; the plane is
                // only lifted out of the cache and pooled, no bytes are read.
                let acquired = match bm.get_buffer(id) {
                    Ok(plane) => {
                        bm.pool_plane(plane);
                        Ok(())
                    }
                    Err(error) => Err(internal(&error.message().to_owned())),
                };
                if let Err(error) = acquired {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    evict.push(id);
                    continue;
                }
            }
            let node_type = cached
                .cell
                .borrow()
                .bytes
                .as_slice()
                .first()
                .copied()
                .unwrap_or(0);
            let mut restored: Option<Vec<u8>> = None;
            if !dirty && cached.cell.borrow().original.is_none() && self.undo.borrow().has_ops(id) {
                // A mutated node published clean (e.g. deleted this operation):
                // rebuild its pre-operation bytes from the undo records.
                let mut copy = cached.cell.borrow().bytes.as_slice().to_vec();
                self.undo.borrow().restore(id, &mut copy);
                restored = Some(copy);
            }
            let result = if dirty {
                // A dirty node owns its working page; hand that 16 KiB buffer
                // to the cache instead of copying it into a pooled plane.
                let owned = {
                    let mut cell = cached.cell.borrow_mut();
                    match &mut cell.bytes {
                        NodeBytes::Owned(vec) => Some(std::mem::take(vec)),
                        NodeBytes::Shared(_) => None,
                    }
                };
                match owned {
                    Some(plane) => bm.release_buffer_owned(id, plane, true, false),
                    None => {
                        let bytes_ref = cached.cell.borrow();
                        bm.release_buffer(id, bytes_ref.bytes.as_slice(), true, false)
                    }
                }
            } else {
                let cell = cached.cell.borrow();
                let release_bytes: &[u8] = match (&cell.original, &restored) {
                    (Some(original), _) => original.as_slice(),
                    (None, Some(copy)) => copy.as_slice(),
                    (None, None) => cell.bytes.as_slice(),
                };
                bm.release_buffer(id, release_bytes, false, false)
            };
            if let Err(error) = result {
                if first_error.is_none() {
                    first_error = Some(internal(&error.message().to_owned()));
                }
                evict.push(id);
            } else if deleted_node {
                deleted.push(id);
                evict.push(id);
            } else if !dirty && node_type == 0 && self.store.is_some() {
                // A clean internal page is unchanged by this write. Move its
                // working bytes (never copied into BufferMgr on a clean release)
                // into an image so the next put can descend without a pin.
                let mut cell = cached.cell.borrow_mut();
                if let NodeBytes::Owned(vec) = &mut cell.bytes {
                    if !vec.is_empty() {
                        clean_images.push((id, Arc::new(std::mem::take(vec))));
                    }
                }
            } else {
                evict.push(id);
            }
        }
        let mod_after = bm.mod_count();
        drop(bm);
        self.mod_delta
            .set(self.mod_delta.get() + mod_after - mod_before);
        self.clean_internal_images = clean_images;
        self.nodes = nodes;
        // A dirty-release failure means publication may be partial. Do not
        // perform any irreversible physical deletion after that boundary.
        if first_error.is_none() {
            for id in deleted {
                let result = self.with_bm(|bm| bm.delete_buffer(id));
                if let Err(error) = result {
                    first_error = Some(internal(&error.message().to_owned()));
                    break;
                }
            }
        }
        if first_error.is_none() {
            if let Err(error) = self.cleanup_chains(journal.retired) {
                first_error = Some(error);
            }
        }
        first_error.map_or(Ok(evict), Err)
    }

    /// Discard every staged mutation and release all owned buffers. Existing
    /// nodes are restored and clean-released; newly created nodes are freed as
    /// empty through BufferMgr, which retains sole ownership of physical undo/redo
    /// and of the allocation/free records. No populated node or partial linkage
    /// is published by an aborted operation.
    pub(crate) fn abort(&mut self) -> Result<(), i32> {
        let mut first_error = None;
        let journal = std::mem::take(&mut *self.chains.borrow_mut());
        let mut nodes = std::mem::take(&mut self.nodes);
        for (id, cached) in nodes.drain() {
            if !cached.pinned {
                // Image-backed and never pinned by this operation.
                continue;
            }
            // Existing deleted nodes still have their old bytes on disk: release
            // the retained pin cleanly and defer the physical free. New buffers
            // must instead be freed empty, including newly created deleted nodes.
            let cell = cached.cell.borrow();
            let restored =
                (!cached.created && cell.original.is_none() && self.undo.borrow().has_ops(id))
                    .then(|| {
                        // Replay the byte-precise undo records over the working page
                        // instead of keeping a 16 KiB snapshot for every mutation.
                        let mut copy = cell.bytes.as_slice().to_vec();
                        self.undo.borrow().restore(id, &mut copy);
                        copy
                    });
            let release_bytes: &[u8] = cell
                .original
                .as_ref()
                .map(|original| original.as_slice())
                .or(restored.as_deref())
                .unwrap_or_else(|| cell.bytes.as_slice());
            let result = self
                .with_bm(|bm| bm.release_buffer(id, release_bytes, cached.created, cached.created));
            if let Err(error) = result {
                if first_error.is_none() {
                    first_error = Some(internal(&error.message().to_owned()));
                }
            }
        }
        self.nodes = nodes;
        // Retired chains still belong to the original nodes and are untouched.
        // Cleanup errors must not replace the operation error at the caller.
        if let Err(error) = self.cleanup_chains(journal.created) {
            if first_error.is_none() {
                first_error = Some(error);
            }
        }
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for OpJournal {
    fn drop(&mut self) {
        // Never commit implicitly on early return or panic. Successful callers
        // explicitly call `release_all` before publishing their result.
        let _ = self.abort();
    }
}
