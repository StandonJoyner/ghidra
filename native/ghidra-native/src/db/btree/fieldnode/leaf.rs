use super::*;

/// A leaf node of the fixed-key (6/7) or var-key (4) family.
pub(crate) struct FieldLeaf<'a> {
    bytes: &'a [u8],
    node_type: u8,
    var_key: bool,
    key_size: usize,
    pk_len: Option<usize>,
    record_length: usize,
}

impl<'a> FieldLeaf<'a> {
    /// `record_length` is the schema's fixed body width; it is only used by type-7
    /// leaves, whose records are stored inline. Zero-column index backing tables use 0.
    pub(crate) fn new(bytes: &'a [u8], shape: KeyShape, record_length: usize) -> Result<Self, i32> {
        let node_type = *bytes.first().ok_or_else(|| internal("empty node buffer"))?;
        match node_family(node_type)? {
            NodeFamily::Interior => return Err(internal("expected a leaf node")),
            NodeFamily::LeafVarRec | NodeFamily::LeafFixedRec => {}
        }
        let (key_size, pk_len) = match shape {
            KeyShape::Fixed(size) => (size, None),
            KeyShape::Var { pk_len } => (0, pk_len),
        };
        let leaf = FieldLeaf {
            bytes,
            node_type,
            var_key: is_var_key_family(node_type),
            key_size,
            pk_len,
            record_length,
        };
        leaf.validate_entry_area()?;
        Ok(leaf)
    }

    /// Node type byte, kept for diagnostics.\r
    #[allow(dead_code)]
    pub(crate) fn node_type(&self) -> u8 {
        self.node_type
    }

    /// True for the var-key family; exercised by the layout tests.\r
    #[allow(dead_code)]
    pub(crate) fn is_var_key(&self) -> bool {
        self.var_key
    }

    pub(crate) fn key_count(&self) -> usize {
        read_u32(self.bytes, key_count_offset(self.var_key)).unwrap_or(0)
    }

    /// Entry stride: keys plus the per-entry trailer of each family.
    fn entry_size(&self) -> usize {
        if self.var_key {
            // [KeyOff:4][Ind:1]
            5
        } else if self.node_type == 7 {
            self.key_size + self.record_length
        } else {
            // [Key][RecOff:4][Ind:1]
            self.key_size + 5
        }
    }

    fn entry_offset(&self, index: usize) -> Result<usize, i32> {
        if index >= self.key_count() {
            return Err(internal("leaf entry index out of range"));
        }
        leaf_header_size(self.var_key)
            .checked_add(index * self.entry_size())
            .ok_or_else(|| internal("node offset overflow"))
    }

    fn validate_entry_area(&self) -> Result<(), i32> {
        let header = leaf_header_size(self.var_key);
        let count = self.key_count();
        let end = header
            .checked_add(count.saturating_mul(self.entry_size()))
            .ok_or_else(|| internal("node offset overflow"))?;
        if end > self.bytes.len() {
            return Err(internal("leaf key count exceeds node buffer"));
        }
        Ok(())
    }

    fn key_offset(&self, index: usize) -> Result<usize, i32> {
        let entry = self.entry_offset(index)?;
        if self.var_key {
            Ok(read_u32(self.bytes, entry)?)
        } else {
            Ok(entry)
        }
    }

    fn key_length(&self, index: usize) -> Result<usize, i32> {
        if self.var_key {
            let offset = self.key_offset(index)?;
            var_key_len(self.pk_len, self.bytes, offset)
        } else {
            Ok(self.key_size)
        }
    }

    /// Key bytes exactly as stored in the node, length prefix included for
    /// var keys (the `Field.write` format; DA130). Bounds and row keys must
    /// share one encoding for range seeks to agree with Java's order --
    /// stripping here made null and empty strings indistinguishable and
    /// broke both comparisons against caller-supplied bounds. Fixed keys
    /// are unchanged (their stored form has no prefix).
    pub(crate) fn key(&self, index: usize) -> Result<&'a [u8], i32> {
        let offset = self.key_offset(index)?;
        let encoded = self.key_length(index)?;
        let end = offset
            .checked_add(encoded)
            .ok_or_else(|| internal("key length overflow"))?;
        if self.var_key && encoded < 4 {
            return Err(internal("key exceeds node buffer"));
        }
        if end > self.bytes.len() {
            return Err(internal("key exceeds node buffer"));
        }
        self.bytes
            .get(offset..end)
            .ok_or_else(|| internal("key exceeds node buffer"))
    }

    /// Where the body for `index` lives.
    pub(crate) fn record(&self, index: usize) -> Result<RecordSlot, i32> {
        if self.node_type == 7 {
            let entry = self.entry_offset(index)?;
            return Ok(RecordSlot::Inline {
                offset: entry + self.key_size,
                length: self.record_length,
            });
        }
        if !self.var_key {
            let entry = self.entry_offset(index)?;
            let offset = read_u32(self.bytes, entry + self.key_size)?;
            let indirect = self.bytes[entry + self.key_size + 4] != 0;
            if indirect {
                // Fixed-key var-record leaves keep the key in the entry table,
                // so the record itself *is* the body (or its chain id).
                return read_i32(self.bytes, offset).map(|chain| RecordSlot::Indirect { chain });
            }
            return Ok(RecordSlot::Inline {
                offset,
                length: self.inline_length(index)?,
            });
        }
        let entry = self.entry_offset(index)?;
        let offset = read_u32(self.bytes, entry)?;
        let indirect = self.bytes[entry + 4] != 0;
        let key_length = self.key_length(index)?;
        if indirect {
            // Java `VarKeyRecordNode` writes the chain id at `offset + keyLen`
            // (`:771`); the record start holds the key itself.
            let at = offset
                .checked_add(key_length)
                .ok_or_else(|| internal("record offset overflow"))?;
            return read_i32(self.bytes, at).map(|chain| RecordSlot::Indirect { chain });
        }
        let start = offset
            .checked_add(key_length)
            .ok_or_else(|| internal("record offset overflow"))?;
        Ok(RecordSlot::Inline {
            offset: start,
            length: self.inline_length(index)?,
        })
    }

    /// Bytes of an inline body; `None` when the record lives in a ChainedBuffer.
    pub(crate) fn inline_body(&self, index: usize) -> Result<Option<&'a [u8]>, i32> {
        match self.record(index)? {
            RecordSlot::Indirect { .. } => Ok(None),
            RecordSlot::Inline { offset, length } => {
                let end = offset
                    .checked_add(length)
                    .ok_or_else(|| internal("record offset overflow"))?;
                self.bytes
                    .get(offset..end)
                    .map(Some)
                    .ok_or_else(|| internal("record exceeds node buffer"))
            }
        }
    }

    /// Body length for an inline record: it ends where the previous record starts, or at
    /// the end of the buffer for index 0.
    fn inline_length(&self, index: usize) -> Result<usize, i32> {
        if self.var_key {
            // VarKeyRecordNode stores [key][record] per entry, records descending
            // with the keys: entry i's record ends where entry i-1's key starts
            // (getFullRecordLength minus this key's length), and entry 0's runs to the
            // end of the buffer. So a zero-column index table comes out with empty
            // bodies without a distance heuristic.
            let key_offset = self.key_offset(index)?;
            let key_length = self.key_length(index)?;
            let end = if index == 0 {
                self.bytes.len()
            } else {
                self.key_offset(index - 1)?
            };
            return end
                .checked_sub(key_offset)
                .and_then(|full| full.checked_sub(key_length))
                .ok_or_else(|| internal("record offsets are not descending"));
        }
        let offset = self.record_start(index)?;
        if index == 0 {
            return Ok(self.bytes.len().saturating_sub(offset));
        }
        let previous = self.record_start(index - 1)?;
        previous
            .checked_sub(offset)
            .ok_or_else(|| internal("record offsets are not descending"))
    }

    fn record_start(&self, index: usize) -> Result<usize, i32> {
        let entry = self.entry_offset(index)?;
        if !self.var_key {
            return read_u32(self.bytes, entry + self.key_size);
        }
        let key_offset = read_u32(self.bytes, entry)?;
        let key_length = self.key_length(index)?;
        key_offset
            .checked_add(key_length)
            .ok_or_else(|| internal("record offset overflow"))
    }

    pub(crate) fn previous_leaf(&self) -> i32 {
        let offset = if self.var_key {
            VARKEY_HEADER_SIZE
        } else {
            FIXED_HEADER_SIZE
        };
        read_i32(self.bytes, offset).unwrap_or(-1)
    }

    pub(crate) fn next_leaf(&self) -> i32 {
        let offset = if self.var_key {
            VARKEY_HEADER_SIZE
        } else {
            FIXED_HEADER_SIZE
        } + LEAF_LINKS_SIZE / 2;
        read_i32(self.bytes, offset).unwrap_or(-1)
    }
}
