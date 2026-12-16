use super::*;

impl Plan {
    /// `MemoryMapDB.split`: one block becomes two at `split_offset`.
    pub(crate) fn split(&mut self, op: &GnMemStructOp) -> i32 {
        let main = match self.load(op.block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        let offset = op.split_offset;
        // Oracle order (`MemoryMapDB.java:957-998`): contains, then start,
        // then OTHER overlay, then mapped.
        if offset < 0 || offset >= main.length {
            return mem_illegal("Block must contain split address");
        }
        if offset == 0 {
            return mem_illegal("Split cannot be done on block start address");
        }
        if op.space_flags & 0x1 != 0 {
            return mem_illegal("Split cannot be done on an OTHER overlay block");
        }
        let first = &main.subs[0].1;
        if first.kind == KIND_BIT_MAPPED {
            return mem_illegal("Split cannot be done on a bit-mapped block");
        }
        if first.kind == KIND_BYTE_MAPPED {
            if !is_one_to_one_byte_scheme(first.data1) {
                return mem_illegal(&format!(
                    "Split cannot be done on a byte-mapped block with {}",
                    first.data1
                ));
            }
            // C4 (DA186/DA187): a 1:1 byte-mapped block splits like the Java
            // oracle. The tail row's encoded address is advanced by the
            // shared overlay encoder below; the canonical on-disk scheme is
            // 0, so the pre-C4 `data1 != 1` test rejected every 1:1 block.
        }
        let new_start = match main.start.checked_add(offset) {
            Some(value) => value,
            None => return mem_illegal("split address overflows the i64 address space"),
        };
        let mut new_name = main.name.clone();
        if let Some(name) = new_name.as_mut() {
            // Java `MemoryBlockDB.split`: `getName() + ".split"`.
            name.extend_from_slice(b".split");
        }

        // The two block rows.
        self.blocks.push(PlannedBlock {
            key: KeyRef::Existing(main.key),
            name: main.name.clone(),
            comments: main.comments.clone(),
            source: main.source.clone(),
            flags: main.flags,
            start: main.start,
            length: offset,
            segment: main.segment,
        });
        self.block_writes.push(0);
        self.push_block_put(KeyRef::Existing(main.key), op.block_id, offset);
        self.blocks.push(PlannedBlock {
            key: KeyRef::Fresh(0),
            name: new_name,
            comments: None,
            source: None,
            flags: main.flags,
            start: new_start,
            length: main.length - offset,
            segment: main.segment,
        });
        self.block_writes.push(1);
        self.push_block_put(
            KeyRef::Fresh(0),
            GN_MEM_STRUCT_NEW_BLOCK,
            main.length - offset,
        );
        self.block_fresh_used = 1;
        self.new_block_fresh = Some(0);

        // U7 (design §4.4): `fireBlockSplit(oldBlock, newBlock)`. The event
        // carries the original block's start and length and the new half's
        // start; both ids come from the two block rows the commit writes, so
        // the fresh half is resolved to its committed key then.
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BLOCK_SPLIT,
            table: EventBlock::Block(op.block_id),
            key: EventBlock::Block(op.block_id),
            len: event_len(main.length),
            addr1: EventBlock::Block(op.block_id),
            addr2: EventBlock::Block(op.block_id),
            addr2_off: offset,
            block_id_old: EventBlock::Block(op.block_id),
            block_id_new: EventBlock::Fresh,
            ..EMPTY_MEM_EVENT
        });

        // The sub rows: the seam row is cut (or moved whole on a boundary) and
        // everything after it is re-parented onto the new block.
        let mut tail_used = false;
        for (key, row) in main.subs.clone() {
            let start = row.start_offset;
            let end = start.saturating_add(row.length);
            if start >= offset {
                let mut moved = row;
                moved.parent_id = GN_MEM_STRUCT_NEW_BLOCK as i64;
                moved.start_offset = start - offset;
                let index = self.subs.len();
                self.subs.push(PlannedSub {
                    key: KeyRef::Existing(key),
                    parent: ParentRef::Fresh(0),
                    row: moved,
                    chain_slot: None,
                    fb_chain: main.fb_chain,
                });
                self.sub_writes.push(index);
                self.push_sub_put(KeyRef::Existing(key), ParentRef::Fresh(0), moved.length, 0);
            } else if end <= offset {
                self.subs.push(PlannedSub {
                    key: KeyRef::Existing(key),
                    parent: ParentRef::Existing(main.key),
                    row,
                    chain_slot: None,
                    fb_chain: main.fb_chain,
                });
            } else {
                let local = offset - start;
                if local > i32::MAX as i64 {
                    return mem_illegal("split offset is beyond the 32-bit ChainedBuffer offsets");
                }
                // Head: the original row truncated.
                let mut head = row;
                head.length = local;
                let head_index = self.subs.len();
                self.subs.push(PlannedSub {
                    key: KeyRef::Existing(key),
                    parent: ParentRef::Existing(main.key),
                    row: head,
                    chain_slot: None,
                    fb_chain: main.fb_chain,
                });
                self.sub_writes.push(head_index);
                self.push_sub_put(
                    KeyRef::Existing(key),
                    ParentRef::Existing(main.key),
                    local,
                    0,
                );
                // Tail: a new row that owns what the seam kept.
                let mut tail = GnMemSubRowV3 {
                    parent_id: GN_MEM_STRUCT_NEW_BLOCK as i64,
                    kind: row.kind,
                    length: row.length - local,
                    start_offset: 0,
                    data1: row.data1,
                    data2: row.data2,
                };
                let chain_slot = match row.kind {
                    KIND_BUFFER => {
                        let slot = self.chain_ops.len();
                        self.chain_ops.push(ChainOp::Split {
                            chain: row.data1,
                            offset: local as i32,
                        });
                        tail.data1 = -1;
                        Some(slot)
                    }
                    KIND_FILE_BYTES => {
                        // `FileBytesSubMemoryBlock.split` keeps the fileBytes
                        // id and advances the offset inside the layer chain.
                        tail.data2 = row.data2.saturating_add(local);
                        None
                    }
                    KIND_BYTE_MAPPED => {
                        // C4: the 1:1 gate above accepted this block. The tail
                        // keeps the canonical scheme and advances its encoded
                        // source address by the seam offset; it must not lose
                        // either field (pre-C4 the `_` arm zeroed both).
                        let encoding = match encode_overlay_split_tail(
                            row.kind, row.data1, row.data2, local,
                        ) {
                            Some(encoding) => encoding,
                            None => {
                                return mem_illegal(&format!(
                                    "Split cannot be done on a byte-mapped block \
                                     with {}",
                                    row.data1
                                ))
                            }
                        };
                        tail.data1 = encoding.scheme;
                        tail.data2 = encoding.encoded_address;
                        None
                    }
                    _ => {
                        tail.data1 = 0;
                        tail.data2 = 0;
                        None
                    }
                };
                let tail_index = self.subs.len();
                self.subs.push(PlannedSub {
                    key: KeyRef::Fresh(0),
                    parent: ParentRef::Fresh(0),
                    row: tail,
                    chain_slot,
                    fb_chain: main.fb_chain,
                });
                self.sub_writes.push(tail_index);
                self.push_sub_put(KeyRef::Fresh(0), ParentRef::Fresh(0), tail.length, 0);
                tail_used = true;
            }
        }
        if tail_used {
            self.sub_fresh_used = 1;
        }

        self.event(
            GN_MEM_STRUCT_EVENT_SPLIT,
            GN_MEM_STRUCT_NEW_BLOCK,
            -1,
            new_start,
            main.length - offset,
        );
        self.image_targets = vec![
            (ParentRef::Existing(main.key), GN_MEM_STRUCT_MIRROR_RELOAD),
            (ParentRef::Fresh(0), GN_MEM_STRUCT_MIRROR_RELOAD),
        ];
        self.mirror_action = GN_MEM_STRUCT_MIRROR_RELOAD_BOTH;
        self.rebuild = 1;
        GN_OK
    }

    /// `MemoryMapDB.join`: two contiguous blocks become one.
    pub(crate) fn join(&mut self, op: &GnMemStructOp) -> i32 {
        let first = match self.load(op.block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        let second = match self.load(op.other_block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        // Java swaps so the lower-start block is the keeper.
        let (main, other) = if first.start <= second.start {
            (first, second)
        } else {
            (second, first)
        };
        for block in [&main, &other] {
            let kind = block.subs[0].1.kind;
            if kind == KIND_BIT_MAPPED || kind == KIND_BYTE_MAPPED {
                return mem_illegal("Cannot join mapped blocks");
            }
        }
        let init_main = main.subs[0].1.kind != KIND_UNINITIALIZED;
        let init_other = other.subs[0].1.kind != KIND_UNINITIALIZED;
        if init_main != init_other {
            return mem_illegal("Both blocks must be either initialized or uninitialized");
        }
        if main.start.checked_add(main.length) != Some(other.start) {
            return mem_illegal("Blocks are not contiguous");
        }
        let total = match main.length.checked_add(other.length) {
            Some(value) => value,
            None => return mem_illegal("joined block length overflows i64"),
        };

        // `possiblyMergeSubBlocks(n-1, n)`: exactly the seam pair is tried.
        let (last_key, last_row) = main.subs[main.subs.len() - 1];
        let (_first_key, first_row) = other.subs[0];
        let merge = match (last_row.kind, first_row.kind) {
            (KIND_BUFFER, KIND_BUFFER) => match first_row.length.checked_add(last_row.length) {
                Some(sum) => sum <= self.gbyte,
                None => false,
            },
            (KIND_FILE_BYTES, KIND_FILE_BYTES) => {
                first_row.data1 == last_row.data1
                    && last_row.data2.checked_add(last_row.length) == Some(first_row.data2)
            }
            (KIND_UNINITIALIZED, KIND_UNINITIALIZED) => true,
            _ => false,
        };
        if merge && last_row.kind == KIND_BUFFER {
            self.chain_ops.push(ChainOp::Append {
                dst: last_row.data1,
                src: first_row.data1,
            });
        }

        // The keeper's rows, with the seam merged when the oracle merges. Only
        // the seam row changes (and is written); the rest are already tiled.
        for (key, row) in main.subs.clone() {
            let mut planned = row;
            if key == last_key {
                if merge {
                    planned.length = row.length + first_row.length;
                }
                self.push_sub_put(
                    KeyRef::Existing(key),
                    ParentRef::Existing(main.key),
                    planned.length,
                    0,
                );
            }
            let index = self.subs.len();
            self.subs.push(PlannedSub {
                key: KeyRef::Existing(key),
                parent: ParentRef::Existing(main.key),
                row: planned,
                chain_slot: None,
                fb_chain: main.fb_chain,
            });
            if key == last_key {
                self.sub_writes.push(index);
            }
        }
        // The absorbed block's rows: the seam row when it was not merged, the
        // rest re-parented onto the keeper at the shifted offsets.
        for (index, (key, row)) in other.subs.clone().into_iter().enumerate() {
            if index == 0 && merge {
                self.sub_deletes.push((key, row.length));
                self.push_sub_delete(key, row.length);
                continue;
            }
            let mut moved = row;
            moved.parent_id = main.key;
            moved.start_offset = main.length + row.start_offset;
            let planned_index = self.subs.len();
            self.subs.push(PlannedSub {
                key: KeyRef::Existing(key),
                parent: ParentRef::Existing(main.key),
                row: moved,
                chain_slot: None,
                fb_chain: other.fb_chain,
            });
            self.sub_writes.push(planned_index);
            self.push_sub_put(
                KeyRef::Existing(key),
                ParentRef::Existing(main.key),
                moved.length,
                0,
            );
        }

        self.blocks.push(PlannedBlock {
            key: KeyRef::Existing(main.key),
            name: main.name.clone(),
            comments: main.comments.clone(),
            source: main.source.clone(),
            flags: main.flags,
            start: main.start,
            length: total,
            segment: main.segment,
        });
        self.block_writes.push(0);
        self.push_block_put(KeyRef::Existing(main.key), main.key as i32, total);
        self.block_deletes.push((other.key, other.length));
        self.push_block_delete(other.key, other.length);

        self.event(
            GN_MEM_STRUCT_EVENT_JOINED,
            main.key as i32,
            other.key as i32,
            other.start,
            other.length,
        );
        // U7 (design §4.4): `fireBlocksJoined` — the merged block's start and
        // total length, with the absorbed block as the `old` argument. A moved
        // block is reported as JOINED too, never as the reserved type 14.
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BLOCKS_JOINED,
            table: EventBlock::Block(main.key as i32),
            key: EventBlock::Block(main.key as i32),
            len: event_len(total),
            addr1: EventBlock::Block(other.key as i32),
            addr2: EventBlock::Block(main.key as i32),
            block_id_old: EventBlock::Block(other.key as i32),
            block_id_new: EventBlock::Block(main.key as i32),
            ..EMPTY_MEM_EVENT
        });
        self.image_targets = vec![
            (ParentRef::Existing(main.key), GN_MEM_STRUCT_MIRROR_RELOAD),
            (ParentRef::Existing(other.key), GN_MEM_STRUCT_MIRROR_DETACH),
        ];
        self.mirror_action = GN_MEM_STRUCT_MIRROR_RELOAD_AND_DETACH_SECOND;
        self.rebuild = 0;
        GN_OK
    }

    /// `MemoryMapDB.convertToInitialized`: cut the length into `GBYTE` segments.
    pub(crate) fn to_initialized(&mut self, op: &GnMemStructOp) -> i32 {
        let main = match self.load(op.block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        let first = &main.subs[0].1;
        if first.kind != KIND_UNINITIALIZED {
            if first.kind == KIND_BUFFER {
                return mem_illegal(
                    "Only an Uninitialized Block may be converted to an Initialized Block",
                );
            }
            return mem_illegal("Block is of a type that cannot be initialized");
        }
        if main.length > MAX_BLOCK_SIZE {
            return mem_illegal("Block too large to initialize");
        }
        if main.length <= 0 {
            return mem_illegal("Block has no length to initialize");
        }
        let gbyte = self.gbyte;
        let mut sizes = Vec::new();
        let mut start = 0i64;
        while start < main.length {
            let size = std::cmp::min(gbyte, main.length - start);
            sizes.push(size);
            start = match start.checked_add(size) {
                Some(value) => value,
                None => return mem_illegal("block length overflows i64"),
            };
        }
        if sizes.len() > MAX_SUBS {
            return mem_illegal("Block would initialize more sub-blocks than the ABI allows");
        }
        // `initializeBlock` deletes every old sub row first.
        for (key, row) in main.subs.clone() {
            self.sub_deletes.push((key, row.length));
            self.push_sub_delete(key, row.length);
        }
        let fill = op.initial_value;
        let mut start = 0i64;
        for (index, size) in sizes.iter().enumerate() {
            let slot = self.chain_ops.len();
            self.chain_ops.push(ChainOp::Create { size: *size, fill });
            let row = GnMemSubRowV3 {
                parent_id: main.key,
                kind: KIND_BUFFER,
                length: *size,
                start_offset: start,
                data1: -1,
                data2: 0,
            };
            let planned = self.subs.len();
            self.subs.push(PlannedSub {
                key: KeyRef::Fresh(index as u32),
                parent: ParentRef::Existing(main.key),
                row,
                chain_slot: Some(slot),
                fb_chain: None,
            });
            self.sub_writes.push(planned);
            self.push_sub_put(
                KeyRef::Fresh(index as u32),
                ParentRef::Existing(main.key),
                *size,
                fill,
            );
            start += *size;
        }
        self.sub_fresh_used = sizes.len() as u32;

        self.event(
            GN_MEM_STRUCT_EVENT_CHANGED,
            main.key as i32,
            -1,
            main.start,
            main.length,
        );
        self.event(
            GN_MEM_STRUCT_EVENT_BYTES_CHANGED,
            main.key as i32,
            -1,
            main.start,
            main.length,
        );
        // U7 (design §4.4): `fireBlockChanged` then `fireBytesChanged`, in
        // that order and with no transaction event between them.
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BLOCK_CHANGED,
            table: EventBlock::Block(main.key as i32),
            key: EventBlock::Block(main.key as i32),
            addr1: EventBlock::Block(main.key as i32),
            ..EMPTY_MEM_EVENT
        });
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BYTES_CHANGED,
            key: EventBlock::Block(main.key as i32),
            len: event_len(main.length),
            addr1: EventBlock::Block(main.key as i32),
            addr2: EventBlock::Block(main.key as i32),
            addr2_off: main.length - 1,
            ..EMPTY_MEM_EVENT
        });
        self.image_targets = vec![(ParentRef::Existing(main.key), GN_MEM_STRUCT_MIRROR_RELOAD)];
        self.mirror_action = GN_MEM_STRUCT_MIRROR_RELOAD;
        self.rebuild = 1;
        GN_OK
    }

    /// `MemoryMapDB.convertToUninitialized`: one Uninitialized row again.
    pub(crate) fn to_uninitialized(&mut self, op: &GnMemStructOp) -> i32 {
        let main = match self.load(op.block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        let first = &main.subs[0].1;
        if first.kind == KIND_UNINITIALIZED {
            return mem_illegal(
                "Only an Initialized Block may be converted to an Uninitialized Block",
            );
        }
        // A mapped block is not initialized, so the oracle's first check
        // (`!isInitialized()`) fails before the type check (RULINGS OQ-2).
        if first.kind == KIND_BIT_MAPPED || first.kind == KIND_BYTE_MAPPED {
            return mem_illegal(
                "Only an Initialized Block may be converted to an Uninitialized Block",
            );
        }
        if first.kind != KIND_BUFFER {
            return mem_illegal("Block is of a type that cannot be uninitialized");
        }
        for (key, row) in main.subs.clone() {
            if row.kind == KIND_BUFFER {
                self.free_chains.push(row.data1);
            }
            self.sub_deletes.push((key, row.length));
            self.push_sub_delete(key, row.length);
        }
        let row = GnMemSubRowV3 {
            parent_id: main.key,
            kind: KIND_UNINITIALIZED,
            length: main.length,
            start_offset: 0,
            data1: 0,
            data2: 0,
        };
        self.subs.push(PlannedSub {
            key: KeyRef::Fresh(0),
            parent: ParentRef::Existing(main.key),
            row,
            chain_slot: None,
            fb_chain: None,
        });
        let planned = self.subs.len() - 1;
        self.sub_writes.push(planned);
        self.push_sub_put(
            KeyRef::Fresh(0),
            ParentRef::Existing(main.key),
            main.length,
            0,
        );
        self.sub_fresh_used = 1;

        self.event(
            GN_MEM_STRUCT_EVENT_CHANGED,
            main.key as i32,
            -1,
            main.start,
            main.length,
        );
        self.event(
            GN_MEM_STRUCT_EVENT_BYTES_CHANGED,
            main.key as i32,
            -1,
            main.start,
            main.length,
        );
        // U7 (design §4.4): `fireBlockChanged` then `fireBytesChanged`, in
        // that order and with no transaction event between them.
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BLOCK_CHANGED,
            table: EventBlock::Block(main.key as i32),
            key: EventBlock::Block(main.key as i32),
            addr1: EventBlock::Block(main.key as i32),
            ..EMPTY_MEM_EVENT
        });
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BYTES_CHANGED,
            key: EventBlock::Block(main.key as i32),
            len: event_len(main.length),
            addr1: EventBlock::Block(main.key as i32),
            addr2: EventBlock::Block(main.key as i32),
            addr2_off: main.length - 1,
            ..EMPTY_MEM_EVENT
        });
        self.image_targets = vec![(ParentRef::Existing(main.key), GN_MEM_STRUCT_MIRROR_RELOAD)];
        self.mirror_action = GN_MEM_STRUCT_MIRROR_RELOAD;
        self.rebuild = 1;
        GN_OK
    }

    /// `MemoryMapDB.removeBlock`: delete the rows, the chains and the image.
    pub(crate) fn remove(&mut self, op: &GnMemStructOp) -> i32 {
        let main = match self.load(op.block_id as i64) {
            Ok(block) => block,
            Err(code) => return code,
        };
        for (key, row) in main.subs.clone() {
            if row.kind == KIND_BUFFER {
                self.free_chains.push(row.data1);
            }
            self.sub_deletes.push((key, row.length));
            self.push_sub_delete(key, row.length);
        }
        self.block_deletes.push((main.key, main.length));
        self.push_block_delete(main.key, main.length);

        self.event(
            GN_MEM_STRUCT_EVENT_REMOVED,
            main.key as i32,
            -1,
            main.start,
            main.length,
        );
        // U7 (design §4.4): `fireBlockRemoved`.
        self.mem_event(PlanMemEvent {
            kind: GN_EV_MEM_BLOCK_REMOVED,
            table: EventBlock::Block(main.key as i32),
            key: EventBlock::Block(main.key as i32),
            len: event_len(main.length),
            addr1: EventBlock::Block(main.key as i32),
            addr2: EventBlock::Block(main.key as i32),
            addr2_off: main.length - 1,
            ..EMPTY_MEM_EVENT
        });
        self.image_targets = vec![(ParentRef::Existing(main.key), GN_MEM_STRUCT_MIRROR_DETACH)];
        self.mirror_action = GN_MEM_STRUCT_MIRROR_DETACH;
        self.rebuild = 1;
        GN_OK
    }
}
