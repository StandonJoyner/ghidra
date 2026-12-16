use super::*;

/// An interior node of the fixed-key (5) or var-key (3) family.
pub(crate) struct FieldInterior<'a> {
    bytes: &'a [u8],
    /// Node type byte, kept for diagnostics.
    #[allow(dead_code)]
    node_type: u8,
    var_key: bool,
    key_size: usize,
    /// Primary-key width for an `IndexField` key, `None` for a plain string key.
    pk_len: Option<usize>,
}

impl<'a> FieldInterior<'a> {
    pub(crate) fn new(bytes: &'a [u8], shape: KeyShape) -> Result<Self, i32> {
        let node_type = *bytes.first().ok_or_else(|| internal("empty node buffer"))?;
        match node_family(node_type)? {
            NodeFamily::Interior => {}
            _ => return Err(internal("expected an interior node")),
        }
        let key_size = match shape {
            KeyShape::Fixed(size) => size,
            KeyShape::Var { .. } => 0,
        };
        let pk_len = match shape {
            KeyShape::Var { pk_len } => pk_len,
            KeyShape::Fixed(_) => None,
        };
        let value = FieldInterior {
            bytes,
            node_type,
            var_key: is_var_key_family(node_type),
            key_size,
            pk_len,
        };
        let header = if value.var_key {
            VARKEY_HEADER_SIZE
        } else {
            FIXED_HEADER_SIZE
        };
        let end = header
            .checked_add(value.key_count().saturating_mul(value.entry_size()))
            .ok_or_else(|| internal("node offset overflow"))?;
        if end > bytes.len() {
            return Err(internal("interior key count exceeds node buffer"));
        }
        Ok(value)
    }

    /// Node type byte, kept for diagnostics.
    #[allow(dead_code)]
    pub(crate) fn node_type(&self) -> u8 {
        self.node_type
    }

    pub(crate) fn key_count(&self) -> usize {
        read_u32(self.bytes, key_count_offset(self.var_key)).unwrap_or(0)
    }

    fn entry_size(&self) -> usize {
        if self.var_key {
            // [KeyOff:4][Child:4]
            8
        } else {
            self.key_size + 4
        }
    }

    /// Leftmost child pointer (entry 0 of an interior node).
    pub(crate) fn first_child(&self) -> Result<i32, i32> {
        self.child(0)
    }

    /// Rightmost child pointer: keys at or above the last separator live in the
    /// last child (`btree/interior.rs:25-26`, "keys below separator 0 use child 0").
    pub(crate) fn last_child(&self) -> Result<i32, i32> {
        let count = self.key_count();
        if count == 0 {
            return Err(internal("interior node has no children"));
        }
        self.child(count - 1)
    }

    /// Child pointer at `index`. Interior entries are `(key, child)` pairs, so a node
    /// with `n` keys has `n` children and the leftmost child lives at index 0
    /// (`interior.rs:19-22` for the long-key sibling of this layout).
    pub(crate) fn child(&self, index: usize) -> Result<i32, i32> {
        if index >= self.key_count() {
            return Err(internal("interior child index out of range"));
        }
        let header = if self.var_key {
            VARKEY_HEADER_SIZE
        } else {
            FIXED_HEADER_SIZE
        };
        let entry = header
            .checked_add(index.saturating_mul(self.entry_size()))
            .ok_or_else(|| internal("node offset overflow"))?;
        let offset = if self.var_key {
            entry + 4
        } else {
            entry + self.key_size
        };
        read_i32(self.bytes, offset)
    }

    /// Key bytes of entry `index`, decoded the same way [`FieldLeaf::key`] decodes
    /// leaf keys (a var-key entry points at a length-prefixed `StringField`).
    pub(crate) fn key(&self, index: usize) -> Result<&'a [u8], i32> {
        if index >= self.key_count() {
            return Err(internal("interior key index out of range"));
        }
        let entry = self.entry_offset(index)?;
        if !self.var_key {
            return self
                .bytes
                .get(entry..entry + self.key_size)
                .ok_or_else(|| internal("key exceeds node buffer"));
        }
        let offset = read_u32(self.bytes, entry)?;
        let encoded = var_key_len(self.pk_len, self.bytes, offset)?;
        let end = offset
            .checked_add(encoded)
            .ok_or_else(|| internal("key length overflow"))?;
        if encoded < 4 || end > self.bytes.len() {
            return Err(internal("key exceeds node buffer"));
        }
        // Full stored encoding, length prefix included -- see FieldLeaf::key.
        Ok(&self.bytes[offset..end])
    }

    /// Child that owns `key`: the first entry whose separator is at or above it, else the
    /// last child (Ghidra's interior keys are the maximum key of the child they point
    /// at, so the rightmost child owns every key above the last separator).
    pub(crate) fn find_child(&self, key: &[u8]) -> Result<usize, i32> {
        let count = self.key_count();
        if count == 0 {
            return Err(internal("interior node has no children"));
        }
        let mut low = 0usize;
        let mut high = count;
        while low < high {
            let middle = (low + high) / 2;
            if self.key(middle)? >= key {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        Ok(low.min(count - 1))
    }

    /// Child whose key range contains `key` when the node's separators are the first
    /// key of each child (which is what Ghidra's index tables store): the last separator
    /// at or below `key`, or the first child when `key` sorts before every separator.
    ///
    /// [`Self::find_child`] answers a different question - the first separator at or
    /// above the key - which lands on the right child only when the key exists verbatim.
    pub(crate) fn find_child_floor(&self, key: &[u8], order: KeyOrder) -> Result<usize, i32> {
        let count = self.key_count();
        if count == 0 {
            return Err(internal("interior node has no children"));
        }
        let mut low = 0usize;
        let mut high = count;
        while low < high {
            let middle = (low + high) / 2;
            if compare_keys(&self.key(middle)?, key, order) != std::cmp::Ordering::Greater {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        Ok(low.saturating_sub(1))
    }

    /// Byte offset of entry `index` from the start of the node.
    fn entry_offset(&self, index: usize) -> Result<usize, i32> {
        let header = if self.var_key {
            VARKEY_HEADER_SIZE
        } else {
            FIXED_HEADER_SIZE
        };
        header
            .checked_add(index.saturating_mul(self.entry_size()))
            .ok_or_else(|| internal("node offset overflow"))
    }
}
