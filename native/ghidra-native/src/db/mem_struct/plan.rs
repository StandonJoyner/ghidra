use super::*;

impl Plan {
    pub(crate) fn new(bm: u64, request: &GnMemStructPlanRequest) -> Result<Plan, i32> {
        if request.block_key_count < 0 || request.sub_key_count < 0 {
            return Err(mem_illegal("negative fresh-key count"));
        }
        let block_keys = if request.block_key_count == 0 {
            Vec::new()
        } else {
            if request.block_keys.is_null() {
                return Err(mem_illegal("null block-key pool"));
            }
            unsafe {
                std::slice::from_raw_parts(request.block_keys, request.block_key_count as usize)
            }
            .to_vec()
        };
        let sub_keys = if request.sub_key_count == 0 {
            Vec::new()
        } else {
            if request.sub_keys.is_null() {
                return Err(mem_illegal("null sub-key pool"));
            }
            unsafe { std::slice::from_raw_parts(request.sub_keys, request.sub_key_count as usize) }
                .to_vec()
        };
        Ok(Plan {
            bm,
            blocks_table: request.blocks_table,
            subs_table: request.subs_table,
            block_keys,
            sub_keys,
            gbyte: if request.gbyte > 0 {
                request.gbyte
            } else {
                GBYTE
            },
            blocks: Vec::new(),
            subs: Vec::new(),
            block_writes: Vec::new(),
            sub_writes: Vec::new(),
            block_deletes: Vec::new(),
            sub_deletes: Vec::new(),
            chain_ops: Vec::new(),
            chain_results: Vec::new(),
            free_chains: Vec::new(),
            snapshots: Vec::new(),
            mutations: Vec::new(),
            events: Vec::new(),
            mem_events: Vec::new(),
            image_targets: Vec::new(),
            mirror_action: GN_MEM_STRUCT_MIRROR_NONE,
            rebuild: 0,
            block_fresh_used: 0,
            sub_fresh_used: 0,
            new_block_fresh: None,
            committed: false,
        })
    }

    pub(crate) fn needed_keys(&self) -> u32 {
        self.block_fresh_used + self.sub_fresh_used
    }

    /// Read one block row and its sub rows, snapshotting every body the plan
    /// is built from so the commit can prove they are still current.
    pub(crate) fn load(&mut self, block_id: i64) -> Result<LoadedBlock, i32> {
        let body = match read_body(self.blocks_table, block_id)? {
            Some(body) => body,
            None => {
                return Err(mem_illegal(&format!(
                    "block {} has no row in the blocks table",
                    block_id
                )))
            }
        };
        self.snapshots
            .push((self.blocks_table, block_id, body.clone()));
        let row = decode_block(&body)?;
        let name = copy_string(row.name, row.name_len);
        let comments = copy_string(row.comments, row.comments_len);
        let source = copy_string(row.source, row.source_len);
        let mut subs: Vec<(i64, GnMemSubRowV3)> = Vec::new();
        for (key, body) in scan_table(self.subs_table)? {
            let sub = decode_sub(&body)?;
            if sub.parent_id == block_id {
                self.snapshots.push((self.subs_table, key, body.clone()));
                subs.push((key, sub));
            }
        }
        subs.sort_by_key(|(_, sub)| sub.start_offset);
        check_coverage(block_id, row.length, &subs)?;
        let fb_chain = ffi_mem::struct_image_subs(self.bm, i32::try_from(block_id).unwrap_or(-1))
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry.kind == KIND_FILE_BYTES as u32)
                    .map(|entry| entry.chain_id)
            });
        Ok(LoadedBlock {
            key: block_id,
            name,
            comments,
            source,
            flags: row.flags,
            start: row.start_addr,
            length: row.length,
            segment: row.segment,
            subs,
            fb_chain,
        })
    }

    pub(crate) fn push_block_put(&mut self, key: KeyRef, block_id: i32, length: i64) {
        self.mutations.push(GnMemStructMutation {
            op: GN_MEM_STRUCT_MUT_PUT_BLOCK,
            key_kind: match key {
                KeyRef::Existing(_) => GN_MEM_STRUCT_KEY_EXISTING,
                KeyRef::Fresh(_) => GN_MEM_STRUCT_KEY_FRESH_BLOCK,
            },
            table: GN_MEM_STRUCT_TABLE_BLOCKS,
            block_id,
            chain_id: -1,
            reserved: 0,
            key: match key {
                KeyRef::Existing(value) => value,
                KeyRef::Fresh(index) => index as i64,
            },
            byte_len: length,
            fill: 0,
            reserved2: [0; 7],
        });
    }

    pub(crate) fn push_sub_put(&mut self, key: KeyRef, parent: ParentRef, length: i64, fill: u8) {
        self.mutations.push(GnMemStructMutation {
            op: GN_MEM_STRUCT_MUT_PUT_SUB,
            key_kind: match key {
                KeyRef::Existing(_) => GN_MEM_STRUCT_KEY_EXISTING,
                KeyRef::Fresh(_) => GN_MEM_STRUCT_KEY_FRESH_SUB,
            },
            table: GN_MEM_STRUCT_TABLE_SUBS,
            block_id: match parent {
                ParentRef::Existing(id) => id as i32,
                ParentRef::Fresh(_) => GN_MEM_STRUCT_NEW_BLOCK,
            },
            chain_id: -1,
            reserved: 0,
            key: match key {
                KeyRef::Existing(value) => value,
                KeyRef::Fresh(index) => index as i64,
            },
            byte_len: length,
            fill,
            reserved2: [0; 7],
        });
    }

    pub(crate) fn push_sub_delete(&mut self, key: i64, length: i64) {
        self.mutations.push(GnMemStructMutation {
            op: GN_MEM_STRUCT_MUT_DELETE_SUB,
            key_kind: GN_MEM_STRUCT_KEY_EXISTING,
            table: GN_MEM_STRUCT_TABLE_SUBS,
            block_id: -1,
            chain_id: -1,
            reserved: 0,
            key,
            byte_len: length,
            fill: 0,
            reserved2: [0; 7],
        });
    }

    pub(crate) fn push_block_delete(&mut self, key: i64, length: i64) {
        self.mutations.push(GnMemStructMutation {
            op: GN_MEM_STRUCT_MUT_DELETE_BLOCK,
            key_kind: GN_MEM_STRUCT_KEY_EXISTING,
            table: GN_MEM_STRUCT_TABLE_BLOCKS,
            block_id: -1,
            chain_id: -1,
            reserved: 0,
            key,
            byte_len: length,
            fill: 0,
            reserved2: [0; 7],
        });
    }

    pub(crate) fn event(&mut self, kind: u32, block_id: i32, other: i32, start: i64, length: i64) {
        self.events.push(GnMemStructEvent {
            kind,
            block_id,
            other_block_id: other,
            reserved: 0,
            start,
            length,
        });
    }

    /// U7: queue one memory-domain event for the commit to publish.
    pub(crate) fn mem_event(&mut self, event: PlanMemEvent) {
        self.mem_events.push(event);
    }
}
