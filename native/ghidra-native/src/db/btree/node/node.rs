use super::*;

/// A validated node whose bytes remain owned by its operation-scoped cache.
/// Repeated gets share the bytes; `write` only marks them dirty until the final
/// release, so Bm never sees duplicate dirty releases for one buffer id.
pub(crate) struct Node {
    pub(crate) buffer_id: i32,
    pub(crate) cell: Rc<RefCell<NodeCell>>,
    /// Undo records for this operation. `None` for reads, tests and nodes
    /// created by this operation (an abort frees those instead of restoring).
    pub(crate) undo: Option<Rc<RefCell<UndoLog>>>,
}

impl Node {
    #[cfg(test)]
    pub(crate) fn read(bytes: Vec<u8>) -> Result<Self, i32> {
        Self::from_bytes(-1, bytes)
    }

    pub(crate) fn from_bytes(buffer_id: i32, bytes: Vec<u8>) -> Result<Self, i32> {
        Self::parse(buffer_id, &bytes)?;
        Ok(Self::from_validated(buffer_id, bytes))
    }

    /// A node that borrows a validated store image without copying it. Reads run
    /// directly on the image; the first mutation promotes it to a private
    /// buffer (see [`Node::bytes_mut`]).
    pub(crate) fn from_shared(buffer_id: i32, image: Arc<Vec<u8>>) -> Self {
        Self::from_storage(buffer_id, NodeBytes::Shared(image))
    }

    pub(crate) fn from_validated(buffer_id: i32, bytes: Vec<u8>) -> Self {
        Self::from_storage(buffer_id, NodeBytes::Owned(bytes))
    }

    pub(crate) fn from_storage(buffer_id: i32, bytes: NodeBytes) -> Self {
        Node {
            buffer_id,
            cell: Rc::new(RefCell::new(NodeCell {
                bytes,
                original: None,
                dirty: false,
            })),
            undo: None,
        }
    }

    /// Shared read view of the working bytes.
    pub(crate) fn bytes(&self) -> std::cell::Ref<'_, NodeBytes> {
        std::cell::Ref::map(self.cell.borrow(), |cell| &cell.bytes)
    }

    /// Exclusive view used by the write primitives.
    pub(crate) fn bytes_mut_raw(&self) -> std::cell::RefMut<'_, NodeBytes> {
        std::cell::RefMut::map(self.cell.borrow_mut(), |cell| &mut cell.bytes)
    }

    pub(crate) fn mark_dirty(&self) {
        self.cell.borrow_mut().dirty = true;
    }

    /// Share the operation's undo log with this node. Created nodes stay
    /// unattached: an abort frees them empty, so they need no restore records.
    pub(crate) fn with_undo(mut self, undo: Rc<RefCell<UndoLog>>) -> Self {
        self.undo = Some(undo);
        self
    }

    /// Validate before taking ownership so a caller can clean-release the
    /// original Bm buffer on a parse error without making another working copy.
    /// Structural sizes and the type are checked here; separator/key order and
    /// child ids are validated by `stats::check_tree` instead of on every read.
    pub(crate) fn parse(_buffer_id: i32, bytes: &[u8]) -> Result<(), i32> {
        if bytes.len() < NODE_HEADER_SIZE {
            return Err(internal("truncated node header"));
        }
        let key_count = read_i32(&bytes, 1);
        if key_count < 0 {
            return Err(internal("negative node key count"));
        }
        let key_count = key_count as usize;
        match bytes[0] {
            0 => {
                let count = key_count
                    .checked_mul(INTERIOR_ENTRY_SIZE)
                    .ok_or_else(|| internal("node key count overflow"))?;
                if count > bytes.len() - NODE_HEADER_SIZE {
                    return Err(internal("interior entries exceed buffer"));
                }
            }
            2 => {
                if bytes.len() < FIXED_LEAF_HEADER_SIZE
                    || key_count
                        .checked_mul(KEY_SIZE)
                        .is_none_or(|size| size > bytes.len() - FIXED_LEAF_HEADER_SIZE)
                {
                    return Err(internal("leaf entries exceed buffer"));
                }
            }
            1 => {
                let entries_end = key_count
                    .checked_mul(VAR_LEAF_ENTRY_SIZE)
                    .and_then(|size| size.checked_add(VAR_LEAF_HEADER_SIZE))
                    .ok_or_else(|| internal("node key count overflow"))?;
                if entries_end > bytes.len() {
                    return Err(internal("variable leaf entries exceed buffer"));
                }
                let mut data_start = bytes.len();
                let mut previous_key = None;
                for index in 0..key_count {
                    let entry = VAR_LEAF_HEADER_SIZE + index * VAR_LEAF_ENTRY_SIZE;
                    let key = read_i64(&bytes, entry);
                    let offset = read_i32(&bytes, entry + KEY_SIZE) as usize;
                    if offset < entries_end
                        || offset > data_start
                        || previous_key.is_some_and(|last| key <= last)
                    {
                        return Err(internal("invalid variable leaf key or record offset"));
                    }
                    let indirect = bytes[entry + KEY_SIZE + 4] != 0;
                    let length = data_start - offset;
                    if (indirect && (length != 4 || read_i32(&bytes, offset) < 0))
                        || (!indirect && length > i32::MAX as usize)
                    {
                        return Err(internal("invalid variable leaf record storage"));
                    }
                    previous_key = Some(key);
                    data_start = offset;
                }
            }
            _ => return Err(internal("unsupported or corrupt node type")),
        }
        Ok(())
    }

    pub(crate) fn key_count(&self) -> usize {
        read_i32(&self.bytes(), 1) as usize
    }

    pub(crate) fn set_key_count(&self, count: usize) {
        let count = i32::try_from(count).expect("node key count exceeds i32");
        self.write_bytes(1, &count.to_be_bytes());
    }

    pub(crate) fn buffer_id(&self) -> i32 {
        self.buffer_id
    }

    pub(crate) fn buffer(&self) -> std::cell::Ref<'_, [u8]> {
        std::cell::Ref::map(self.bytes(), |bytes| bytes.as_slice())
    }

    /// The shared image this node borrows, when it has one. A view can only be
    /// handed out for an image-backed node: cloning the `Arc` keeps the bytes
    /// alive after the operation ends, while a privately owned working buffer
    /// cannot be lent past the call that produced it.
    pub(crate) fn shared_bytes(&self) -> Option<Arc<Vec<u8>>> {
        match &*self.bytes() {
            NodeBytes::Shared(image) => Some(Arc::clone(image)),
            NodeBytes::Owned(_) => None,
        }
    }

    /// Overwrite `[offset, offset+data.len())` and record the bytes it replaces
    /// in the operation undo log (no record for a node created by this
    /// operation, whose abort frees it instead of restoring it).
    pub(crate) fn write_bytes(&self, offset: usize, data: &[u8]) {
        self.promote_to_owned();
        let mut bytes = self.bytes_mut_raw();
        if let Some(undo) = &self.undo {
            let old = &bytes.as_slice()[offset..offset + data.len()];
            undo.borrow_mut().record_bytes(self.buffer_id, offset, old);
        }
        bytes.as_mut_slice()[offset..offset + data.len()].copy_from_slice(data);
    }

    /// Record the old bytes of `[offset, offset+len)` once. Later
    /// [`Node::write_bytes_unlogged`] calls inside that span need no records of
    /// their own; use this for a batch of small writes (e.g. the per-entry
    /// record-offset fixups of a variable leaf) so the undo log stays at one
    /// record per batch instead of one per field.
    pub(crate) fn save_range(&self, offset: usize, len: usize) {
        if let Some(undo) = &self.undo {
            let bytes = self.bytes();
            undo.borrow_mut().record_bytes(
                self.buffer_id,
                offset,
                &bytes.as_slice()[offset..offset + len],
            );
        }
    }

    /// Write without recording. Only for bytes already covered by
    /// [`Node::save_range`].
    pub(crate) fn write_bytes_unlogged(&self, offset: usize, data: &[u8]) {
        self.promote_to_owned();
        let mut bytes = self.bytes_mut_raw();
        bytes.as_mut_slice()[offset..offset + data.len()].copy_from_slice(data);
    }

    /// `copy_within(start..end, dest)` plus an undo record for exactly the bytes
    /// the move overwrites outside the moved span.
    pub(crate) fn shift_bytes(&self, start: usize, end: usize, dest: usize) {
        if start == dest || start >= end {
            return;
        }
        self.promote_to_owned();
        let mut bytes = self.bytes_mut_raw();
        if let Some(undo) = &self.undo {
            let old = if dest > start {
                &bytes.as_slice()[end..dest + (end - start)]
            } else {
                &bytes.as_slice()[dest..start]
            };
            undo.borrow_mut()
                .record_shift(self.buffer_id, start, end, dest, old);
        }
        bytes.as_mut_slice().copy_within(start..end, dest);
    }

    /// Snapshot the pre-mutation bytes exactly once, before any mutable borrow.
    /// Kept for tests and for a caller that hands out an arbitrary mutable slice;
    /// production writes record ranges in the operation [`UndoLog`] instead.
    #[cfg(test)]
    pub(crate) fn bytes_mut(&self) -> std::cell::RefMut<'_, [u8]> {
        self.snapshot_original_once();
        self.promote_to_owned();
        std::cell::RefMut::map(self.bytes_mut_raw(), |bytes| bytes.as_mut_slice())
    }

    #[cfg(test)]
    pub(crate) fn snapshot_original_once(&self) {
        let mut cell = self.cell.borrow_mut();
        if cell.original.is_some() {
            return;
        }
        cell.original = Some(match &cell.bytes {
            NodeBytes::Owned(bytes) => NodeBytes::Owned(bytes.clone()),
            NodeBytes::Shared(image) => NodeBytes::Shared(Arc::clone(image)),
        });
    }

    /// Copy-on-write: the image becomes a private working buffer once, and every
    /// later mutation in this operation reuses it.
    pub(crate) fn promote_to_owned(&self) {
        let mut bytes = self.bytes_mut_raw();
        if let NodeBytes::Shared(image) = &*bytes {
            let copy = image.as_ref().clone();
            *bytes = NodeBytes::Owned(copy);
        }
    }

    #[cfg(test)]
    pub(crate) fn shares_cell(&self, other: &Node) -> bool {
        Rc::ptr_eq(&self.cell, &other.cell)
    }

    #[cfg(test)]
    pub(crate) fn buffer_mut(&mut self) -> std::cell::RefMut<'_, [u8]> {
        self.bytes_mut()
    }

    #[cfg(test)]
    pub(crate) fn has_original_snapshot(&self) -> bool {
        self.cell.borrow().original.is_some()
    }

    /// Whether the node still reads directly from `image`, i.e. is copy-free.
    #[cfg(test)]
    pub(crate) fn borrows_image(&self, image: &Arc<Vec<u8>>) -> bool {
        matches!(&*self.bytes(), NodeBytes::Shared(shared) if Arc::ptr_eq(shared, image))
    }

    /// Whether the node already holds a private working buffer.
    #[cfg(test)]
    pub(crate) fn owns_bytes(&self) -> bool {
        matches!(&*self.bytes(), NodeBytes::Owned(_))
    }

    #[cfg(test)]
    pub(crate) fn original_snapshot(&self) -> std::cell::Ref<'_, NodeBytes> {
        std::cell::Ref::map(self.cell.borrow(), |cell| {
            cell.original.as_ref().expect("original snapshot")
        })
    }

    pub(crate) fn as_interior(&self) -> Option<Interior<'_>> {
        (self.bytes()[0] == 0).then_some(Interior { node: self })
    }

    pub(crate) fn as_var_leaf(&self, cache: &OpJournal) -> Option<VarLeaf<'_>> {
        let is_variable = self.bytes()[0] == 1;
        is_variable.then(|| VarLeaf::new(self, cache))
    }

    pub(crate) fn as_fixed_leaf(&self, record_length: usize) -> Option<FixedLeaf<'_>> {
        if self.bytes()[0] != 2 {
            return None;
        }
        let entry_size = KEY_SIZE
            .checked_add(record_length)
            .ok_or_else(|| internal("record length overflow"))
            .ok()?;
        let key_count = self.key_count();
        let end = key_count
            .checked_mul(entry_size)
            .and_then(|size| size.checked_add(FIXED_LEAF_HEADER_SIZE));
        let bytes = self.bytes();
        if end.is_none_or(|end| end > bytes.len()) {
            return None;
        }
        // Key order is not rescanned here: every read-path opening would repeat
        // an O(keyCount) scan. `stats::check_tree` remains the order validator.
        Some(FixedLeaf {
            node: self,
            entry_size,
        })
    }

    pub(crate) fn write(&self, cache: &mut OpJournal, dirty: bool) -> Result<(), i32> {
        cache.mark_dirty(self.buffer_id, dirty)
    }
}
