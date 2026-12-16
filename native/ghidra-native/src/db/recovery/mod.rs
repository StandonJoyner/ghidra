//! Ghidra recovery-file (`.grf`) format over [`BufferFile`].
//!
//! RF nodes intentionally differ from `ChainedBuffer`: payload offset 0 is the
//! next physical index, followed by 8-byte map pairs or 4-byte free entries.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::bfile::BufferFile;
use super::bmgr::{Bm, BmError, BmErrorKind, IndexProvider};
use super::gbf::GbfError;
use super::intint::IntIntHashtable;

const MAGIC: i32 = 0x38DE7654;
const VALID: i32 = 1;
const PREFIX: &str = "~RF.";
const MAGIC_KEY: &str = "~RF.VersionFile";
const VALID_KEY: &str = "~RF.OrigBufCnt";
const SRC_HI: &str = "~RF.SrcIdHi";
const SRC_LOW: &str = "~RF.SrcIdLow";
const TIME_HI: &str = "~RF.TimestampHi";
const TIME_LOW: &str = "~RF.TimestampLow";
const COUNT_KEY: &str = "~RF.BufferCount";
const MAP_KEY: &str = "~RF.MapIndex";
const FREE_KEY: &str = "~RF.FreeListIndex";
const FREE_SIZE_KEY: &str = "~RF.FreeListSize";
const BAD_MAP: &str = "Recovery file is corrupt - bad buffer map";
const BAD_FREE: &str = "Recovery file is corrupt - bad free list";
const CLOSED: &str = "Version file is closed";
const READ_ONLY: &str = "Version file is read-only";

fn corrupt(message: &str) -> GbfError {
    GbfError::Io(message.to_string())
}

fn param(file: &BufferFile, name: &str) -> Result<i32, GbfError> {
    file.get_param(name)
        .ok_or_else(|| corrupt("Corrupt recovery file"))
}

fn read_i32(data: &[u8], offset: usize) -> Result<i32, GbfError> {
    let bytes = data
        .get(offset..offset + 4)
        .ok_or_else(|| GbfError::corrupt("Corrupt file"))?;
    Ok(i32::from_be_bytes(bytes.try_into().expect("four bytes")))
}

fn write_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

/// Rust-owned recovery snapshot.
///
/// Crash recovery for the A/B pair (`snapshotA.grf` / `snapshotB.grf`) is
/// orchestrated here as well: [`restore_from_pair`] probes both candidates,
/// selects one with [`select_snapshot`] and applies it through
/// [`RecoveryFile::apply_to_bm`]. `changeA.grf` / `changeB.grf` *content* is
/// still applied by Java; this module only enforces the change-set gate.
#[derive(Debug)]
pub struct RecoveryFile {
    file: BufferFile,
    source_file_id: i64,
    index_count: i32,
    timestamp: i64,
    valid: bool,
    /// A valid header may be visible even though durable publication failed.
    valid_publication_attempted: bool,
    modified: bool,
    read_only: bool,
    closed: bool,
    map: IntIntHashtable,
    map_index: i32,
    free_indexes: Vec<i32>,
    free_index: i32,
    indexes: IndexProvider,
    /// Parameter insertion history, independent of explicit disk order. Java
    /// Hashtable collision chains depend on this history when keys are added.
    parameter_insertion_order: Vec<String>,
    /// Create persists BufferCount immediately, but Java inserts its Hashtable
    /// key only at close. Reopened files retain their disk-loaded history.
    created_snapshot: bool,
}

impl RecoveryFile {
    /// Create an invalid snapshot associated with `source_file_id`.
    pub fn create(
        path: &Path,
        source_file_id: i64,
        index_count: i32,
        buffer_size: i32,
        param_order: Vec<String>,
    ) -> Result<Self, GbfError> {
        if index_count < 0 {
            return Err(GbfError::illegal_arg("Bad index count"));
        }
        let mut file = BufferFile::create(path, buffer_size)?;
        file.set_param_order(param_order);
        file.set_param(MAGIC_KEY, MAGIC)?;
        file.set_param(VALID_KEY, 0)?;
        file.set_param(SRC_HI, (source_file_id >> 32) as i32)?;
        file.set_param(SRC_LOW, source_file_id as i32)?;
        file.set_param(COUNT_KEY, index_count)?;
        file.write_header()?;
        Ok(Self {
            file,
            source_file_id,
            index_count,
            timestamp: 0,
            valid: false,
            valid_publication_attempted: false,
            modified: true,
            read_only: false,
            closed: false,
            map: IntIntHashtable::new(),
            map_index: -1,
            free_indexes: Vec::new(),
            free_index: -1,
            indexes: IndexProvider::new(),
            parameter_insertion_order: vec![
                MAGIC_KEY.to_string(),
                VALID_KEY.to_string(),
                SRC_HI.to_string(),
                SRC_LOW.to_string(),
            ],
            created_snapshot: true,
        })
    }

    /// Replace any existing snapshot with a newly created, durably invalid file.
    pub fn invalidate_snapshot(
        path: &Path,
        source_file_id: i64,
        index_count: i32,
        buffer_size: i32,
        param_order: Vec<String>,
    ) -> Result<(), GbfError> {
        let mut recovery =
            Self::create(path, source_file_id, index_count, buffer_size, param_order)?;
        // Durably replace any old valid header before publishing replacement chains.
        recovery.file.sync_data()?;
        recovery.remember_parameter(MAP_KEY);
        recovery.save_chain(recovery.map_keys(), recovery.map_index, true)?;
        recovery.remember_parameter(FREE_KEY);
        recovery.save_chain(recovery.free_indexes.clone(), recovery.free_index, false)?;
        recovery.remember_parameter(FREE_SIZE_KEY);
        recovery.remember_parameter(COUNT_KEY);
        recovery.file.set_param(COUNT_KEY, recovery.index_count)?;
        recovery.file.set_param(FREE_SIZE_KEY, 0)?;
        recovery.file.set_param(FREE_KEY, recovery.free_index)?;
        recovery.file.set_param(MAP_KEY, recovery.map_index)?;
        recovery.file.set_free_indexes(&[])?;
        recovery.file.set_param(VALID_KEY, 0)?;
        recovery.file.write_header()?;
        recovery.file.sync_data()?;
        recovery.modified = false;
        recovery.file.close()
    }

    /// Open a valid snapshot for update, checking its source identity.
    pub fn open_write(
        path: &Path,
        source_file_id: i64,
        param_order: Vec<String>,
    ) -> Result<Self, GbfError> {
        let mut file = BufferFile::open(path, false)?;
        file.set_param_order(param_order);
        if param(&file, VALID_KEY)? != VALID {
            return Err(corrupt("Can not update invalid recovery file"));
        }
        let mut recovery = Self::parse(file)?;
        if recovery.source_file_id != source_file_id {
            return Err(corrupt("Recovery file not associated with source file"));
        }
        let physical_count = recovery.file.index_count();
        let physical_free = recovery.file.get_free_indexes().to_vec();
        recovery.indexes = IndexProvider::with_indexes(physical_count, &physical_free);
        Ok(recovery)
    }

    /// Open a snapshot read-only, whether valid or invalid.
    pub fn open_read(path: &Path) -> Result<Self, GbfError> {
        Self::parse(BufferFile::open(path, true)?)
    }

    fn parse(mut file: BufferFile) -> Result<Self, GbfError> {
        if param(&file, MAGIC_KEY)? != MAGIC {
            return Err(corrupt("Invalid recovery file"));
        }
        let timestamp = match (file.get_param(TIME_HI), file.get_param(TIME_LOW)) {
            (Some(hi), Some(lo)) => ((hi as i64) << 32) | (lo as u32) as i64,
            _ => file
                .path()
                .metadata()
                .and_then(|meta| meta.modified())
                .map_err(|e| GbfError::io(e.to_string()))?
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_millis() as i64)
                .unwrap_or(0),
        };
        let source_file_id =
            ((param(&file, SRC_HI)? as i64) << 32) | (param(&file, SRC_LOW)? as u32) as i64;
        let index_count = param(&file, COUNT_KEY)?;
        let map_index = param(&file, MAP_KEY)?;
        let free_index = param(&file, FREE_KEY)?;
        let free_size = param(&file, FREE_SIZE_KEY)?;
        if index_count < 0 || free_size < 0 {
            return Err(corrupt("Corrupt recovery file"));
        }
        let mut map = IntIntHashtable::new();
        Self::read_map(&mut file, map_index, &mut map)?;
        let free_indexes = Self::read_free(&mut file, free_index, free_size)?;
        let valid = param(&file, VALID_KEY)? == VALID;
        let read_only = file.is_read_only();
        let parameter_insertion_order = file.param_names();
        Ok(Self {
            file,
            source_file_id,
            index_count,
            timestamp,
            valid,
            valid_publication_attempted: false,
            modified: false,
            read_only,
            closed: false,
            map,
            map_index,
            free_indexes,
            free_index,
            indexes: IndexProvider::new(),
            parameter_insertion_order,
            created_snapshot: false,
        })
    }

    /// Whether the on-disk valid flag and source id match.
    pub fn is_valid_for(&self, source_file_id: i64) -> bool {
        self.valid && self.source_file_id == source_file_id
    }

    /// Snapshot timestamp in wall-clock milliseconds.
    pub const fn timestamp(&self) -> i64 {
        self.timestamp
    }

    /// Source buffer-file id encoded in the snapshot.
    pub const fn source_file_id(&self) -> i64 {
        self.source_file_id
    }

    /// Source logical index count.
    pub const fn index_count(&self) -> i32 {
        self.index_count
    }

    /// Snapshot payload size used by the ABI's two-phase buffer output.
    pub(crate) fn buffer_size(&self) -> usize {
        self.file.buffer_size()
    }

    /// Change source index count; newly appended indexes are absent from map.
    pub fn set_index_count(&mut self, count: i32) -> Result<(), GbfError> {
        self.check_writable()?;
        if count < 0 {
            return Err(GbfError::illegal_arg("Bad index count"));
        }
        self.mark_modified()?;
        for index in self.index_count..count {
            self.remove_buffer(index)?;
        }
        self.index_count = count;
        Ok(())
    }

    /// Replace source logical free indexes, preserving Java removal order.
    pub fn set_free_index_list(&mut self, indexes: &[i32]) -> Result<(), GbfError> {
        self.check_writable()?;
        for &index in indexes {
            if index < 0 || index >= self.index_count {
                return Err(GbfError::illegal_arg("Bad buffer index"));
            }
        }
        self.mark_modified()?;
        self.free_indexes = indexes.to_vec();
        self.free_indexes.sort_unstable();
        for &index in indexes {
            self.remove_buffer(index)?;
        }
        Ok(())
    }

    /// Store a modified source buffer, allocating or reusing physical storage.
    pub fn put_buffer(&mut self, id: i32, data: &[u8]) -> Result<(), GbfError> {
        self.check_writable()?;
        if id < 0 {
            return Err(GbfError::illegal_arg("Bad buffer index"));
        }
        if data.len() != self.file.buffer_size() {
            return Err(GbfError::illegal_arg("Bad buffer size"));
        }
        self.mark_modified()?;
        let physical = match self.map.get(id) {
            Some(index) => index,
            None => {
                let index = self.indexes.allocate_index();
                self.map.put(id, index);
                index
            }
        };
        self.file.put_buffer(physical, id, false, Some(data))
    }

    /// Read a modified source buffer; `None` means it is not in the snapshot.
    pub fn get_buffer(&mut self, id: i32, data: &mut [u8]) -> Result<Option<i32>, GbfError> {
        self.check_open()?;
        let physical = match self.map.get(id) {
            Some(index) => index,
            None => return Ok(None),
        };
        let info = self.file.get_buffer(physical, data)?;
        if info.empty {
            return Err(corrupt(BAD_MAP));
        }
        Ok(Some(info.id))
    }

    /// Remove a source buffer from the map and return its physical index to LIFO.
    pub fn remove_buffer(&mut self, id: i32) -> Result<(), GbfError> {
        self.check_writable()?;
        if id < 0 {
            return Err(GbfError::illegal_arg("Bad buffer index"));
        }
        self.mark_modified()?;
        if let Some(index) = self.map.remove(id) {
            self.indexes.free_index(index);
        }
        Ok(())
    }

    /// Stage and apply this snapshot to a native buffer manager (design §5).
    ///
    /// The free list and every mapped source id are validated independently of
    /// the Java-compatible parser, which intentionally accepts historical free
    /// entry values. Modified buffers are read in ascending source-id order before
    /// `Bm` publishes any state. Every failure poisons the target manager.
    pub fn apply_to_bm(&mut self, bm: &mut Bm, cancel: &dyn Fn() -> bool) -> Result<(), BmError> {
        let result = (|| -> Result<(), BmError> {
            self.check_open().map_err(recovery_bm_error)?;
            if !self.valid {
                return Err(BmError::io("Invalid recovery file"));
            }
            if cancel() {
                return Err(BmError::cancelled());
            }
            if self.file.buffer_size() != bm.buffer_size().max(0) as usize {
                return Err(BmError::illegal_arg("Bad buffer size"));
            }

            let mut free = std::collections::HashSet::with_capacity(self.free_indexes.len());
            for &index in &self.free_indexes {
                if index < 0 || index >= self.index_count || !free.insert(index) {
                    return Err(BmError::io(BAD_FREE));
                }
            }
            let mut ids = self.map.keys();
            ids.sort_unstable();
            let mut buffers = Vec::with_capacity(ids.len());
            for id in ids {
                if cancel() {
                    return Err(BmError::cancelled());
                }
                if id < 0 || id >= self.index_count || free.contains(&id) {
                    return Err(BmError::io(BAD_MAP));
                }
                let mut data = vec![0u8; self.file.buffer_size()];
                match self.get_buffer(id, &mut data) {
                    Ok(Some(stored_id)) if stored_id == id => {}
                    Ok(_) => return Err(BmError::io(BAD_MAP)),
                    Err(_) => return Err(BmError::io(BAD_MAP)),
                }
                buffers.push((id, data));
            }
            if cancel() {
                return Err(BmError::cancelled());
            }
            bm.apply_recovery(self.index_count, &self.free_indexes, buffers, cancel)
        })();
        if result.is_err() {
            bm.set_corrupted_state();
        }
        result
    }

    #[cfg(test)]
    pub(crate) fn fail_close_sync_at(&mut self, call: usize) {
        self.file.fail_sync_at(call);
    }

    /// Source buffer ids in Java-compatible IntIntHashtable bucket order.
    pub fn buffer_indexes(&self) -> Result<Vec<i32>, GbfError> {
        self.check_open()?;
        Ok(self.map.keys())
    }

    /// Source logical free indexes in their stored (sorted) order.
    pub fn free_index_list(&self) -> Result<Vec<i32>, GbfError> {
        self.check_open()?;
        Ok(self.free_indexes.clone())
    }

    /// Every stored parameter name, including reserved `~RF.` keys.
    pub fn parameter_names(&self) -> Result<Vec<String>, GbfError> {
        self.check_open()?;
        Ok(self.parameter_insertion_order.clone())
    }

    /// User parameter names in explicit storage order, excluding `~RF.` keys.
    pub fn user_parameter_names(&self) -> Result<Vec<String>, GbfError> {
        self.check_open()?;
        Ok(self
            .file
            .param_names()
            .into_iter()
            .filter(|name| !name.starts_with(PREFIX))
            .collect())
    }

    /// Read any parameter, including recovery-internal names.
    pub fn get_user_parameter(&self, name: &str) -> Result<Option<i32>, GbfError> {
        self.check_open()?;
        Ok(self.file.get_param(name))
    }

    /// Set a user parameter, including reserved names for Java compatibility.
    pub fn set_user_parameter(&mut self, name: &str, value: i32) -> Result<(), GbfError> {
        self.check_writable()?;
        self.mark_modified()?;
        self.file.set_param(name, value)?;
        if !self
            .parameter_insertion_order
            .iter()
            .any(|stored| stored == name)
        {
            self.parameter_insertion_order.push(name.to_string());
        }
        Ok(())
    }

    /// Clear user parameters while preserving every internal recovery key.
    pub fn clear_user_parameters(&mut self) -> Result<(), GbfError> {
        self.check_writable()?;
        self.mark_modified()?;
        let order = self.file.param_names();
        let mut internal = Vec::new();
        for name in order.iter().filter(|name| name.starts_with(PREFIX)) {
            if let Some(value) = self.file.get_param(name) {
                internal.push((name.clone(), value));
            }
        }
        self.file.clear_params();
        self.file.set_param_order(
            order
                .into_iter()
                .filter(|name| name.starts_with(PREFIX))
                .collect(),
        );
        for (name, value) in internal {
            self.file.set_param(&name, value)?;
        }
        self.parameter_insertion_order = self
            .parameter_insertion_order
            .iter()
            .filter(|name| name.starts_with(PREFIX))
            .cloned()
            .collect();
        Ok(())
    }

    /// Supply Java's explicit `Hashtable.keys()` disk order.
    pub fn set_parameter_order(&mut self, names: Vec<String>) {
        let mut insertion = names.clone();
        for name in &self.parameter_insertion_order {
            if !insertion.contains(name) {
                insertion.push(name.clone());
            }
        }
        self.parameter_insertion_order = insertion;
        self.file.set_param_order(names);
    }

    /// Persist map/free chains and source metadata, sync data, then publish valid
    /// and sync the final header. Any error is returned to the caller.
    pub fn close(&mut self) -> Result<(), GbfError> {
        self.close_with_cancel(&|| false)
    }

    /// Close while polling cancellation during map/free-chain serialization.
    pub fn close_with_cancel(&mut self, cancel: &dyn Fn() -> bool) -> Result<(), GbfError> {
        if self.closed {
            return Ok(());
        }
        if !self.read_only && self.modified {
            // Be defensive if a future mutator reaches close without invalidating.
            self.invalidate()?;
            self.remember_parameter(MAP_KEY);
            self.save_chain_with_cancel(self.map_keys(), self.map_index, true, cancel)?;
            self.remember_parameter(FREE_KEY);
            self.save_chain_with_cancel(self.free_indexes.clone(), self.free_index, false, cancel)?;
            self.remember_parameter(FREE_SIZE_KEY);
            self.remember_parameter(COUNT_KEY);
            self.file.set_param(COUNT_KEY, self.index_count)?;
            self.file
                .set_param(FREE_SIZE_KEY, self.free_indexes.len() as i32)?;
            self.file.set_param(FREE_KEY, self.free_index)?;
            self.file.set_param(MAP_KEY, self.map_index)?;
            self.file.set_free_indexes(&self.indexes.free_indexes())?;
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(|e| GbfError::io(e.to_string()))?
                .as_millis() as i64;
            self.remember_parameter(TIME_HI);
            self.remember_parameter(TIME_LOW);
            self.file.set_param(TIME_HI, (now >> 32) as i32)?;
            self.file.set_param(TIME_LOW, now as i32)?;

            // Persist every non-valid header field and the physical free chain
            // before publishing. BufferFile::close writes valid=1 and performs
            // the final sync before releasing the handle.
            self.file.set_param(VALID_KEY, 0)?;
            self.file.write_header()?;
            self.file.sync_data()?;
            self.valid_publication_attempted = true;
            self.file.set_param(VALID_KEY, VALID)?;
            self.file.close()?;
            self.timestamp = now;
            self.valid = true;
            self.valid_publication_attempted = false;
            self.modified = false;
        } else {
            self.file.close()?;
        }
        self.read_only = true;
        self.closed = true;
        Ok(())
    }

    fn remember_parameter(&mut self, name: &str) {
        let already_persisted = self.file.get_param(name).is_some();
        if !already_persisted || (self.created_snapshot && name == COUNT_KEY) {
            if !self
                .parameter_insertion_order
                .iter()
                .any(|stored| stored == name)
            {
                self.parameter_insertion_order.push(name.to_string());
            }
        }
    }

    fn check_open(&self) -> Result<(), GbfError> {
        if self.closed {
            return Err(corrupt(CLOSED));
        }
        Ok(())
    }

    fn check_writable(&self) -> Result<(), GbfError> {
        self.check_open()?;
        if self.read_only {
            return Err(corrupt(READ_ONLY));
        }
        Ok(())
    }

    fn mark_modified(&mut self) -> Result<(), GbfError> {
        self.invalidate()?;
        self.modified = true;
        Ok(())
    }

    fn invalidate(&mut self) -> Result<(), GbfError> {
        if self.valid || self.valid_publication_attempted {
            self.file.set_param(VALID_KEY, 0)?;
            self.file.write_header()?;
            self.file.sync_data()?;
            self.valid = false;
            self.valid_publication_attempted = false;
        }
        Ok(())
    }

    fn map_keys(&self) -> Vec<i32> {
        self.map.keys()
    }

    fn read_map(
        file: &mut BufferFile,
        head: i32,
        map: &mut IntIntHashtable,
    ) -> Result<(), GbfError> {
        let max = (file.buffer_size() - 8) & !7;
        let mut current = head;
        let mut seen = HashSet::new();
        let mut physical_indexes = HashSet::new();
        let mut data = vec![0; file.buffer_size()];
        loop {
            if current < 0 || current >= file.index_count() || !seen.insert(current) {
                return Err(corrupt(BAD_MAP));
            }
            let info = file
                .get_buffer(current, &mut data)
                .map_err(|_| corrupt(BAD_MAP))?;
            if info.empty {
                return Err(corrupt(BAD_MAP));
            }
            let mut offset = 4;
            loop {
                if offset > max {
                    current = read_i32(&data, 0)?;
                    break;
                }
                let id = read_i32(&data, offset).map_err(|_| corrupt(BAD_MAP))?;
                if id == -1 {
                    return Ok(());
                }
                if id < 0 {
                    return Err(corrupt(BAD_MAP));
                }
                let physical = read_i32(&data, offset + 4).map_err(|_| corrupt(BAD_MAP))?;
                if physical < 0
                    || physical >= file.index_count()
                    || map.contains(id)
                    || !physical_indexes.insert(physical)
                {
                    return Err(corrupt(BAD_MAP));
                }
                map.put(id, physical);
                offset += 8;
            }
        }
    }

    fn read_free(file: &mut BufferFile, head: i32, size: i32) -> Result<Vec<i32>, GbfError> {
        let max = (file.buffer_size() - 4) & !3;
        let mut current = head;
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        let mut data = vec![0; file.buffer_size()];
        loop {
            if current < 0 || current >= file.index_count() || !seen.insert(current) {
                return Err(corrupt(BAD_FREE));
            }
            let info = file
                .get_buffer(current, &mut data)
                .map_err(|_| corrupt(BAD_FREE))?;
            if info.empty {
                return Err(corrupt(BAD_FREE));
            }
            let mut offset = 4;
            loop {
                if offset > max {
                    current = read_i32(&data, 0)?;
                    break;
                }
                let index = read_i32(&data, offset).map_err(|_| corrupt(BAD_FREE))?;
                if index < 0 {
                    result.sort_unstable();
                    return if result.len() == size as usize {
                        Ok(result)
                    } else {
                        Err(corrupt(BAD_FREE))
                    };
                }
                if result.len() >= size as usize {
                    return Err(corrupt(BAD_FREE));
                }
                result.push(index);
                offset += 4;
            }
        }
    }

    fn save_chain(&mut self, entries: Vec<i32>, head: i32, is_map: bool) -> Result<(), GbfError> {
        self.save_chain_with_cancel(entries, head, is_map, &|| false)
    }

    fn save_chain_with_cancel(
        &mut self,
        entries: Vec<i32>,
        head: i32,
        is_map: bool,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(), GbfError> {
        if cancel() {
            return Err(GbfError::cancelled());
        }
        let max = if is_map {
            (self.file.buffer_size() - 8) & !7
        } else {
            (self.file.buffer_size() - 4) & !3
        };
        let mut current = head;
        let mut data = vec![0; self.file.buffer_size()];
        if current < 0 {
            current = self.indexes.allocate_index();
            data.fill(0);
            write_i32(&mut data, 0, -1);
            if is_map {
                self.map_index = current;
            } else {
                self.free_index = current;
            }
            // Publish the newly allocated node before the next cancellation poll
            // so a cancelled close remains retryable.
            self.file.put_buffer(current, current, false, Some(&data))?;
        } else {
            let info = self.file.get_buffer(current, &mut data)?;
            if info.empty {
                return Err(corrupt(if is_map { BAD_MAP } else { BAD_FREE }));
            }
        }
        let mut offset = 4;
        let mut position = 0;
        loop {
            if cancel() {
                return Err(GbfError::cancelled());
            }
            if offset > max {
                let mut next = read_i32(&data, 0)?;
                let new_node = next < 0;
                if new_node {
                    next = self.indexes.allocate_index();
                }
                write_i32(&mut data, 0, next);
                self.file.put_buffer(current, current, false, Some(&data))?;
                current = next;
                if new_node {
                    data.fill(0);
                    write_i32(&mut data, 0, -1);
                    self.file.put_buffer(current, current, false, Some(&data))?;
                } else {
                    let info = self.file.get_buffer(current, &mut data)?;
                    if info.empty {
                        return Err(corrupt(if is_map { BAD_MAP } else { BAD_FREE }));
                    }
                }
                offset = 4;
            }
            let value = entries.get(position).copied().unwrap_or(-1);
            if is_map {
                write_i32(&mut data, offset, value);
                if position < entries.len() {
                    write_i32(&mut data, offset + 4, self.map.get(value).expect("map key"));
                }
                offset += 8;
            } else {
                write_i32(&mut data, offset, value);
                offset += 4;
            }
            position += 1;
            if position > entries.len() {
                self.file.put_buffer(current, current, false, Some(&data))?;
                return Ok(());
            }
        }
    }
}

/// A/B snapshot names beside the source buffer file (`LocalBufferFile`).
pub(crate) const SNAPSHOT_A: &str = "snapshotA.grf";
pub(crate) const SNAPSHOT_B: &str = "snapshotB.grf";
pub(crate) const CHANGE_A: &str = "changeA.grf";
pub(crate) const CHANGE_B: &str = "changeB.grf";

/// Outcome of comparing the two snapshot candidates, mirroring
/// `RecoveryMgr.java:270-304` (two valid candidates with equal embedded
/// timestamps are both abandoned with a warning).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Selection {
    None,
    AmbiguousEqualTimestamp,
    A,
    B,
}

/// One probed snapshot candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotCandidate {
    pub(crate) path: PathBuf,
    /// False when the file parses but belongs to another source buffer file.
    pub(crate) valid_for_source: bool,
    /// Embedded `~RF.Timestamp` (wall-clock milliseconds), never the file mtime.
    pub(crate) timestamp: i64,
}

/// Pick the snapshot to recover from. Invalid candidates do not compete:
/// B wins only when it is strictly newer than A, otherwise A wins; equal
/// timestamps on two valid candidates are ambiguous.
pub(crate) fn select_snapshot(
    a: Option<&SnapshotCandidate>,
    b: Option<&SnapshotCandidate>,
) -> Selection {
    let a = a.filter(|candidate| candidate.valid_for_source);
    let b = b.filter(|candidate| candidate.valid_for_source);
    match (a, b) {
        (Some(a), Some(b)) => {
            if a.timestamp == b.timestamp {
                Selection::AmbiguousEqualTimestamp
            } else if b.timestamp > a.timestamp {
                Selection::B
            } else {
                Selection::A
            }
        }
        (Some(_), None) => Selection::A,
        (None, Some(_)) => Selection::B,
        (None, None) => Selection::None,
    }
}

/// Probe one snapshot path. Any I/O or parse failure yields `None`, which is
/// the Rust counterpart of Java swallowing the `IOException` per candidate.
pub(crate) fn probe_candidate(path: &Path, source_file_id: i64) -> Option<SnapshotCandidate> {
    let recovery = RecoveryFile::open_read(path).ok()?;
    Some(SnapshotCandidate {
        path: path.to_path_buf(),
        valid_for_source: recovery.is_valid_for(source_file_id),
        timestamp: recovery.timestamp(),
    })
}

/// What [`restore_from_pair`] published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ApplyReport {
    /// Pages staged from the selected snapshot (the snapshot's buffer map).
    pub(crate) pages_applied: usize,
    /// 0 = A, 1 = B, 2 = no snapshot applied (equal timestamps: both pairs
    /// were removed best effort and the manager is untouched).
    pub(crate) selected: usize,
    /// The selected snapshot's embedded timestamp.
    pub(crate) timestamp: i64,
    /// Best-effort loser cleanup failure after a successful apply. The apply
    /// itself already succeeded; the loser file is simply still on disk.
    pub(crate) cleanup_error: Option<String>,
}

fn snapshot_name(slot: usize) -> &'static str {
    if slot == 0 {
        SNAPSHOT_A
    } else {
        SNAPSHOT_B
    }
}

fn change_name(slot: usize) -> &'static str {
    if slot == 0 {
        CHANGE_A
    } else {
        CHANGE_B
    }
}

fn remove_best_effort(dir: &Path, name: &str, cleanup_error: &mut Option<String>) {
    match std::fs::remove_file(dir.join(name)) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            if cleanup_error.is_none() {
                *cleanup_error = Some(format!("Could not remove {name}: {error}"));
            }
        }
    }
}

/// Crash-recovery orchestration for the A/B pair: probe both snapshots, select
/// one, enforce the change-set gate, apply it, then best-effort remove the
/// loser pair (`RecoveryMgr.java:79-106`).
///
/// The selected snapshot (and its change set) is always kept. Selection
/// failures leave `bm` untouched; all validation and page publication still
/// happen inside [`RecoveryFile::apply_to_bm`], which poisons `bm` on failure.
pub(crate) fn restore_from_pair(
    bm: &mut Bm,
    dir: &Path,
    source_file_id: i64,
    require_change_set: bool,
    monitor: &dyn Fn() -> bool,
) -> Result<ApplyReport, BmError> {
    if monitor() {
        return Err(BmError::cancelled());
    }
    // Design G4 §5: recovery is only legal at a transaction boundary.
    if bm.txn_depth() != 0 || !bm.at_checkpoint() {
        return Err(BmError::illegal_state(
            "Attempted recovery while a transaction is open",
        ));
    }

    let a = probe_candidate(&dir.join(SNAPSHOT_A), source_file_id);
    let b = probe_candidate(&dir.join(SNAPSHOT_B), source_file_id);
    let selected = select_snapshot(a.as_ref(), b.as_ref());
    let candidate = match selected {
        Selection::A => a.as_ref(),
        Selection::B => b.as_ref(),
        Selection::AmbiguousEqualTimestamp => {
            // `RecoveryMgr.getRecoveryFile` returns null when both snapshots
            // carry the same embedded timestamp (`RecoveryMgr.java:274-284`,
            // warning "Recover files have same timestamp"): Java applies no
            // snapshot, leaves `snapshotIndex` at -1 and then best-effort
            // deletes both pairs (`:99-106`). The library still opens with the
            // content of the existing file. Old databases written before the
            // snapshot dedup can carry such a pair, so this must not be an
            // error that leaves the unusable pair on disk for every reopen.
            let timestamp = a
                .as_ref()
                .or(b.as_ref())
                .map(|candidate| candidate.timestamp)
                .unwrap_or(0);
            let mut cleanup_error = None;
            remove_best_effort(dir, SNAPSHOT_A, &mut cleanup_error);
            remove_best_effort(dir, CHANGE_A, &mut cleanup_error);
            remove_best_effort(dir, SNAPSHOT_B, &mut cleanup_error);
            remove_best_effort(dir, CHANGE_B, &mut cleanup_error);
            return Ok(ApplyReport {
                pages_applied: 0,
                selected: 2,
                timestamp,
                cleanup_error,
            });
        }
        Selection::None => return Err(BmError::io("No valid recovery snapshot")),
    };
    let candidate = candidate.expect("a selection of A/B always names a probed candidate");
    let slot = usize::from(selected == Selection::B);

    if require_change_set && !dir.join(change_name(slot)).exists() {
        // `RecoveryMgr.java:85`: a required change set that is absent means
        // "do not recover". Presence is all Java checks; content stays Java's.
        return Err(BmError::io(format!(
            "Missing required change set: {}",
            change_name(slot)
        )));
    }
    if monitor() {
        return Err(BmError::cancelled());
    }

    let mut recovery = RecoveryFile::open_read(&candidate.path).map_err(recovery_bm_error)?;
    let pages_applied = recovery.buffer_indexes().map_err(recovery_bm_error)?.len();
    recovery.apply_to_bm(bm, monitor)?;

    let mut cleanup_error = None;
    let loser = 1 - slot;
    remove_best_effort(dir, snapshot_name(loser), &mut cleanup_error);
    remove_best_effort(dir, change_name(loser), &mut cleanup_error);

    Ok(ApplyReport {
        pages_applied,
        selected: slot,
        timestamp: candidate.timestamp,
        cleanup_error,
    })
}

fn recovery_bm_error(error: GbfError) -> BmError {
    match error {
        GbfError::IllegalArg(message) => BmError::new(BmErrorKind::IllegalArg, message),
        message => BmError::io(message.message()),
    }
}

#[cfg(test)]
mod tests;
