//! File-handle layer over the Ghidra `.gbf` block-file codec.
//!
//! [`BufferFile`] owns an open [`std::fs::File`] and mirrors the behavior of
//! `Ghidra/Framework/DB/.../db/buffers/LocalBufferFile.java`: block `i` lives at
//! file offset `(i + 1) * block_size` (block 0 is the header), payloads are
//! `buffer_size = block_size - 5` bytes and follow a 5-byte prefix.
//!
//! The in-memory free index list is always kept in ascending order; the on-disk
//! free chain (each free block prefix storing the next, smaller index) and the
//! header are written only by [`BufferFile::close`] / [`BufferFile::set_read_only`].
//!
//! This module performs real file I/O and uses only `std`.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::gbf::{self, BlockPrefix, GbfError, Header, BUFFER_PREFIX_SIZE, EMPTY_BUFFER};

/// Monotonic counter mixed into generated file identifiers.
static FILE_ID_COUNTER: AtomicI64 = AtomicI64::new(0);

#[cfg(test)]
thread_local! {
    static FAIL_NEXT_SYNC: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn fail_next_sync() {
    FAIL_NEXT_SYNC.with(|fail| fail.set(true));
}

/// Derive a "random-ish" file identifier from the clock, the process id and a
/// process-local counter.
fn next_file_id() -> i64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    let pid = std::process::id() as i64;
    let counter = FILE_ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    nanos
        .wrapping_mul(6_364_136_223_846_793_005)
        .wrapping_add(pid.wrapping_mul(1_442_695_040_888_963_407))
        .wrapping_add(counter)
}

/// Map a [`std::io::Error`] onto [`GbfError::Io`].
/// Whether the incremental mirror may skip byte-identical rewrites: opt-in
/// only, since it saved no import time on the reference corpus.
fn mirror_dedupe_enabled() -> bool {
    std::env::var_os("GHIDRA_MIRROR_DEDUPE").is_some()
}

/// FNV-1a signature of a payload: equal signatures mean "same bytes as the
/// last write at this offset", which is what the incremental mirror skips on.
fn payload_sig(bytes: &[u8]) -> (usize, u64) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (bytes.len(), h)
}

/// Payload rewrites the incremental mirror skipped (T5 evidence counter).
static MIRROR_SKIPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MIRROR_WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static MIRROR_BYTES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Read the skip counter, for the cycle harness.
#[no_mangle]
pub extern "C" fn gn_bfile_mirror_skips() -> u64 {
    MIRROR_SKIPS.load(std::sync::atomic::Ordering::Relaxed)
}

fn io_err(e: std::io::Error) -> GbfError {
    GbfError::Io(e.to_string())
}

/// Information about the buffer returned by [`BufferFile::get_buffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufInfo {
    /// The id stored in the block prefix, or `-1` for an empty block.
    pub id: i32,
    /// True when the block is a free-list entry (payload not read).
    pub empty: bool,
}

/// An open Ghidra block file.
#[derive(Debug)]
pub struct BufferFile {
    /// Open handle; `None` once closed.
    file: Option<File>,
    /// Path of the underlying file.
    path: PathBuf,
    /// Decoded header, kept in memory and rewritten on close.
    header: Header,
    /// Number of allocated buffers (blocks minus the header block).
    buffer_count: i32,
    /// True when the file was opened (or switched) read-only.
    read_only: bool,
    /// True once the handle has been closed.
    closed: bool,
    /// True when this instance created the file (as opposed to opening it).
    #[allow(dead_code)]
    temporary: bool,
    /// Order in which parameters must be written, supplied by the Java facade.
    param_order: Option<Vec<String>>,
    /// Free buffer indexes, always kept in ascending order.
    free_indexes: Vec<i32>,
    /// Signature of the last payload written at each byte offset.  The
    /// incremental mirror (LS-1 T5) uses it to skip a rewrite of bytes that
    /// are already on disk; every write is preceded by a seek, so an offset
    /// uniquely names one block payload.
    mirrored: std::collections::HashMap<u64, (usize, u64)>,
    /// File length as this instance knows it, kept in step with writes and
    /// truncations.  A payload is only skippable while it lies inside it.
    file_len: u64,
    /// True when the incremental mirror may skip rewrites (LS-1 T5).  Off by
    /// default: the mechanism was measured at a 40.3% hit rate but bought no
    /// import time, so it stays an opt-in tool for I/O-bound hosts
    /// (`GHIDRA_MIRROR_DEDUPE=1`).
    mirror_dedupe: bool,
    #[cfg(test)]
    sync_fail_at: Option<usize>,
    #[cfg(test)]
    sync_calls: usize,
}

impl BufferFile {
    /// Create a new block file at `path`.
    ///
    /// `block_size` becomes `buffer_size + 5`, a fresh random-ish `file_id` is
    /// generated and the file contains only the header (no buffers).
    pub fn create(path: &Path, buffer_size: i32) -> Result<Self, GbfError> {
        if buffer_size <= 0 {
            return Err(GbfError::IllegalArg("Bad buffer size".to_string()));
        }
        let block_size = buffer_size
            .checked_add(BUFFER_PREFIX_SIZE as i32)
            .ok_or_else(|| GbfError::IllegalArg("Buffer size too large".to_string()))?;
        if block_size < gbf::MINIMUM_BLOCK_SIZE {
            return Err(GbfError::IllegalArg("Buffer size too small".to_string()));
        }
        if block_size > gbf::MAXIMUM_BLOCK_SIZE {
            return Err(GbfError::IllegalArg("Buffer size too large".to_string()));
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(io_err)?;
        let header = Header {
            magic: gbf::MAGIC,
            file_id: next_file_id(),
            header_format_version: gbf::HEADER_FORMAT_VERSION,
            block_size,
            first_free_index: -1,
            params: Vec::new(),
        };
        let mut bf = BufferFile {
            file: Some(file),
            path: path.to_path_buf(),
            header,
            buffer_count: 0,
            mirrored: std::collections::HashMap::new(),
            file_len: 0,
            mirror_dedupe: mirror_dedupe_enabled(),
            read_only: false,
            closed: false,
            temporary: true,
            param_order: None,
            free_indexes: Vec::new(),
            #[cfg(test)]
            sync_fail_at: None,
            #[cfg(test)]
            sync_calls: 0,
        };
        bf.write_header()?;
        Ok(bf)
    }

    /// Open an existing block file.
    ///
    /// The header is decoded from the first (at most) 65536 bytes of the file;
    /// the buffer count and the free index chain are loaded from disk.
    pub fn open(path: &Path, read_only: bool) -> Result<Self, GbfError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(!read_only)
            .open(path)
            .map_err(io_err)?;
        let file_len = file.metadata().map_err(io_err)?.len();
        let head_len = file_len.min(gbf::MAXIMUM_BLOCK_SIZE as u64) as usize;
        if head_len < gbf::FIXED_HEADER_LENGTH {
            return Err(GbfError::Corrupt("Corrupt file".to_string()));
        }
        let mut head = vec![0u8; head_len];
        file.seek(SeekFrom::Start(0)).map_err(io_err)?;
        file.read_exact(&mut head).map_err(io_err)?;
        let header = gbf::decode_header(&head, file_len)?;
        let buffer_count = header.buffer_count(file_len)?;
        let mut bf = BufferFile {
            file: Some(file),
            path: path.to_path_buf(),
            header,
            buffer_count,
            read_only,
            mirrored: std::collections::HashMap::new(),
            file_len,
            mirror_dedupe: mirror_dedupe_enabled(),
            closed: false,
            temporary: false,
            param_order: None,
            free_indexes: Vec::new(),
            #[cfg(test)]
            sync_fail_at: None,
            #[cfg(test)]
            sync_calls: 0,
        };
        bf.free_indexes = bf.load_free_indexes()?;
        Ok(bf)
    }

    /// Path of the underlying file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Point this handle at the new location of its file after a rename.
    ///
    /// The Java facade renames the file while the handle stays open
    /// (`LocalBufferFile.renameFile` -> `File.renameTo`); only the path is
    /// stale, the open handle itself remains valid.  Later operations that
    /// reopen or remove the file by path (`set_read_only`, `delete`) must use
    /// the new location, otherwise they hit ENOENT or delete the wrong name.
    ///
    /// The new path must already name the renamed file: accepting an
    /// arbitrary path would silently retarget the handle at a different file,
    /// which is how a stale-path rename could corrupt a project.
    pub fn set_path(&mut self, path: &Path) -> Result<(), GbfError> {
        if self.closed {
            return Err(GbfError::Io("File is closed".to_string()));
        }
        if !path.is_file() {
            return Err(GbfError::Io(format!("File not found: {}", path.display())));
        }
        self.path = path.to_path_buf();
        Ok(())
    }

    /// Size of one block, including its 5-byte prefix.
    pub fn block_size(&self) -> i32 {
        self.header.block_size
    }

    /// Number of usable payload bytes in one block (`block_size - 5`).
    pub fn buffer_size(&self) -> usize {
        self.header.buffer_size()
    }

    /// Number of allocated buffers (blocks minus the header block).
    pub fn index_count(&self) -> i32 {
        self.buffer_count
    }

    /// Identifier of the owning file, as stored in the header.
    pub fn file_id(&self) -> i64 {
        self.header.file_id
    }

    /// Set the in-memory header file id (persisted by the next header write).
    ///
    /// Mirrors the package-private `LocalBufferFile.setFileId(long)`.
    pub fn set_file_id(&mut self, file_id: i64) {
        self.header.file_id = file_id;
    }

    /// Set the in-memory buffer count.
    ///
    /// Mirrors the package-private `LocalBufferFile.setBufferCount(int)`.
    pub fn set_buffer_count(&mut self, count: i32) -> Result<(), GbfError> {
        if count < 0 {
            return Err(GbfError::IllegalArg("Bad buffer count".to_string()));
        }
        self.buffer_count = count;
        Ok(())
    }

    /// True when the file is read-only.
    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    /// Write the header and the free chain, then close the handle. Idempotent.
    pub fn close(&mut self) -> Result<(), GbfError> {
        if self.closed {
            return Ok(());
        }
        if !self.read_only {
            self.write_header()?;
            self.sync_data()?;
        }
        self.file = None;
        self.closed = true;
        Ok(())
    }

    /// Flush buffered writes and force file data and metadata to stable storage.
    ///
    /// This uses `sync_all` (`FlushFileBuffers` on Windows), so header/metadata
    /// updates are durable too; unlike `flush()`, failure must be propagated.
    pub fn sync_data(&mut self) -> Result<(), GbfError> {
        // A sync attempt is a durability boundary: afterwards the bytes on disk
        // are not provably the ones the mirror cache believes, so the cache is
        // emptied and every payload is written again.
        self.mirrored.clear();
        #[cfg(test)]
        {
            if FAIL_NEXT_SYNC.with(|fail| fail.replace(false)) {
                return Err(GbfError::io("injected sync failure"));
            }
            self.sync_calls += 1;
            if self.sync_fail_at == Some(self.sync_calls) {
                return Err(GbfError::io("injected sync failure"));
            }
        }
        self.flush()?;
        let file = self
            .file
            .as_mut()
            .ok_or_else(|| GbfError::io("File is closed"))?;
        file.sync_all().map_err(io_err)
    }

    /// Fail one selected `sync_data` call in unit tests. Production builds have
    /// no fault-injection state and always execute the real `sync_all` below.
    #[cfg(test)]
    pub(crate) fn fail_sync_at(&mut self, call: usize) {
        self.sync_fail_at = Some(call);
    }

    #[cfg(test)]
    pub(crate) fn is_closed_for_test(&self) -> bool {
        self.closed
    }

    /// Bring the file into the requested read-only state; `true` when it changed.
    ///
    /// Turning read-only writes the header before reopening the handle read-only;
    /// turning writable reopens the same file read/write. A request that already
    /// matches the current state is a no-op returning `false`.
    pub fn set_read_only(&mut self, read_only: bool) -> Result<bool, GbfError> {
        if self.read_only == read_only {
            return Ok(false);
        }
        if self.closed {
            return Err(GbfError::Io("File is closed".to_string()));
        }
        if read_only {
            self.write_header()?;
            self.flush()?;
        }
        // The old handle is released first (a reopen may want exclusive access on
        // platforms that do not share handles), but the read-only flag is only
        // mutated once the reopen has actually succeeded.
        self.file = None;
        let reopened = if read_only {
            OpenOptions::new().read(true).open(&self.path)
        } else {
            OpenOptions::new().read(true).write(true).open(&self.path)
        };
        match reopened {
            Ok(file) => {
                self.file = Some(file);
                self.mirrored.clear();
                self.file_len = self
                    .file
                    .as_ref()
                    .and_then(|f| f.metadata().ok())
                    .map(|m| m.len())
                    .unwrap_or(0);
                self.read_only = read_only;
                self.closed = false;
                Ok(true)
            }
            Err(e) => {
                // Keep `read_only` describing the last successful open.  Flipping
                // it here would make the subsequent cleanup report "File is
                // read-only" for a file that is in fact still writable (a stale
                // path used to turn a failed reopen into a failed delete).
                self.closed = true;
                Err(io_err(e))
            }
        }
    }

    /// Delete the underlying file.
    ///
    /// Returns `true` when a file was removed, `false` when it did not exist.
    /// Fails on a read-only file with `Io("File is read-only")`.
    pub fn delete(&mut self) -> Result<bool, GbfError> {
        if self.read_only {
            return Err(GbfError::Io("File is read-only".to_string()));
        }
        self.file = None;
        self.closed = true;
        if self.path.exists() {
            std::fs::remove_file(&self.path).map_err(io_err)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Read buffer `index` into `buf`.
    ///
    /// `buf.len()` must equal [`BufferFile::buffer_size`]. Empty (free) blocks
    /// report `{ id: -1, empty: true }` and leave `buf` untouched.
    pub fn get_buffer(&mut self, index: i32, buf: &mut [u8]) -> Result<BufInfo, GbfError> {
        if index < 0 {
            return Err(GbfError::IllegalArg(
                "Buffer index out of range".to_string(),
            ));
        }
        if index > self.buffer_count {
            return Err(GbfError::Eof(format!(
                "Buffer index too large ({} > {})",
                index, self.buffer_count
            )));
        }
        let buffer_size = self.buffer_size();
        if buf.len() != buffer_size {
            return Err(GbfError::IllegalArg("Bad buffer size".to_string()));
        }
        let offset = self.block_offset(index)?;
        self.seek_to(offset)?;
        let mut raw = [0u8; BUFFER_PREFIX_SIZE];
        self.read_exact(&mut raw)?;
        let prefix = gbf::decode_block_prefix(&raw)?;
        if prefix.is_empty() {
            return Ok(BufInfo {
                id: -1,
                empty: true,
            });
        }
        self.read_exact(buf)?;
        Ok(BufInfo {
            id: prefix.id,
            empty: false,
        })
    }

    /// Write buffer `index`.
    ///
    /// An empty buffer writes only the prefix (`EMPTY_BUFFER` flag plus `id`);
    /// a non-empty buffer also writes exactly `buffer_size` payload bytes. The
    /// file grows as needed and the buffer count becomes `index + 1` when the
    /// index is at or past the current count.
    pub fn put_buffer(
        &mut self,
        index: i32,
        id: i32,
        empty: bool,
        data: Option<&[u8]>,
    ) -> Result<(), GbfError> {
        if self.read_only {
            return Err(GbfError::Io("File is read-only".to_string()));
        }
        if index < 0 {
            return Err(GbfError::IllegalArg(
                "Buffer index out of range".to_string(),
            ));
        }
        if index > gbf::MAX_BUFFER_INDEX {
            return Err(GbfError::Eof(
                "Buffer index too large, exceeds max-int".to_string(),
            ));
        }
        let buffer_size = self.buffer_size();
        if !empty {
            match data {
                Some(d) if d.len() == buffer_size => {}
                _ => return Err(GbfError::IllegalArg("Bad buffer size".to_string())),
            }
        }
        let offset = self.block_offset(index)?;
        self.seek_to(offset)?;
        let prefix = BlockPrefix {
            flags: if empty { EMPTY_BUFFER } else { 0 },
            id,
        };
        self.write_all(&gbf::encode_block_prefix(&prefix))?;
        if !empty {
            if let Some(d) = data {
                self.write_all(d)?;
            }
        }
        self.flush()?;
        if index >= self.buffer_count {
            self.buffer_count = index + 1;
        }
        let need = offset + self.header.block_size as u64;
        if let Some(f) = self.file.as_mut() {
            let len = f.metadata().map_err(io_err)?.len();
            if len < need {
                f.set_len(need).map_err(io_err)?;
                self.mirrored.retain(|off, _| *off < need);
                self.file_len = need;
            }
        }
        Ok(())
    }

    /// Mark buffer `index` as free by writing its prefix, linking it to
    /// `next_index`.
    ///
    /// Mirrors `LocalBufferFile.putFreeBlock`: only the 5-byte block prefix is
    /// rewritten (`EMPTY_BUFFER` flag, `next_index` as its id), and an index
    /// equal to the buffer count extends the count by one. The free index list
    /// is deliberately not touched here — it is owned by the caller and set
    /// through [`BufferFile::set_free_indexes`], exactly as `BufferMgr` does.
    pub fn put_free_block(&mut self, index: i32, next_index: i32) -> Result<(), GbfError> {
        if self.read_only {
            return Err(GbfError::Io("File is read-only".to_string()));
        }
        if index < 0 {
            return Err(GbfError::IllegalArg(
                "Buffer index out of range".to_string(),
            ));
        }
        if index > gbf::MAX_BUFFER_INDEX {
            return Err(GbfError::Eof(
                "Buffer index too large, exceeds max-int".to_string(),
            ));
        }
        if index > self.buffer_count {
            return Err(GbfError::Eof(format!(
                "Free buffer index too large ({} > {})",
                index, self.buffer_count
            )));
        }
        if index == self.buffer_count {
            self.buffer_count += 1;
        }
        let offset = self.block_offset(index)?;
        self.seek_to(offset)?;
        let prefix = BlockPrefix {
            flags: EMPTY_BUFFER,
            id: next_index,
        };
        self.write_all(&gbf::encode_block_prefix(&prefix))?;
        self.flush()?;
        Ok(())
    }

    /// Truncate the file to `index_count` buffers.
    ///
    /// Mirrors `LocalBufferFile.truncate`: the file length becomes
    /// `(index_count + 1) * block_size` (block 0 is the header), the buffer
    /// count becomes `index_count` and free indexes beyond it are dropped —
    /// after truncation only indexes `0..index_count` exist.
    pub fn truncate(&mut self, index_count: i32) -> Result<(), GbfError> {
        if self.read_only {
            return Err(GbfError::Io("File is read-only".to_string()));
        }
        if index_count < 0 {
            return Err(GbfError::IllegalArg("Bad index count".to_string()));
        }
        let size = (index_count as i64 + 1)
            .checked_mul(self.header.block_size as i64)
            .ok_or_else(|| GbfError::IllegalArg("Bad index count".to_string()))?;
        let f = self
            .file
            .as_mut()
            .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
        f.set_len(size as u64).map_err(io_err)?;
        self.mirrored.retain(|off, _| *off < size as u64);
        self.file_len = size as u64;
        self.buffer_count = index_count;
        self.free_indexes.retain(|&i| i < index_count);
        Ok(())
    }

    /// The free buffer indexes, ascending.
    pub fn get_free_indexes(&self) -> &[i32] {
        &self.free_indexes
    }

    /// Replace the free buffer index list; the list is stored in ascending order.
    pub fn set_free_indexes(&mut self, idx: &[i32]) -> Result<(), GbfError> {
        let mut next: Vec<i32> = idx.to_vec();
        for &i in next.iter() {
            if i < 0 {
                return Err(GbfError::IllegalArg("Bad buffer index".to_string()));
            }
        }
        next.sort_unstable();
        next.dedup();
        self.free_indexes = next;
        Ok(())
    }

    /// Value of parameter `name`, if present.
    pub fn get_param(&self, name: &str) -> Option<i32> {
        self.header.param(name)
    }

    /// Set parameter `name` to `value`.
    ///
    /// Mirrors the `Hashtable` behind `LocalBufferFile.setParameter`: an existing
    /// name is overwritten in place (its position is unchanged) and a new name
    /// is appended.
    pub fn set_param(&mut self, name: &str, value: i32) -> Result<(), GbfError> {
        if name.len() > gbf::MAX_PARAM_NAME_LENGTH {
            return Err(GbfError::IllegalArg("Parm name too long".to_string()));
        }
        match self.header.params.iter_mut().find(|(n, _)| n == name) {
            Some((_, v)) => *v = value,
            None => self.header.params.push((name.to_string(), value)),
        }
        Ok(())
    }

    /// Remove every parameter.
    pub fn clear_params(&mut self) {
        self.header.params.clear();
        self.param_order = None;
    }

    /// Parameter names in storage order.
    ///
    /// When [`BufferFile::set_param_order`] was supplied, that order wins (names
    /// it does not mention keep insertion order at the end).
    pub fn param_names(&self) -> Vec<String> {
        self.ordered_params().into_iter().map(|(n, _)| n).collect()
    }

    /// Set the order in which parameters are written (`Hashtable.keys()` order).
    pub fn set_param_order(&mut self, names: Vec<String>) {
        self.param_order = Some(names);
    }

    /// Copy this file to `dest`, keeping the header (and its `file_id`) intact.
    pub fn clone_to(&mut self, dest: &Path) -> Result<(), GbfError> {
        if self.file.is_none() {
            return Err(GbfError::Io("File is closed".to_string()));
        }
        if !self.read_only {
            self.write_header()?;
            self.flush()?;
        }
        self.seek_to(0)?;
        let mut data = Vec::new();
        {
            let f = self
                .file
                .as_mut()
                .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
            f.read_to_end(&mut data).map_err(io_err)?;
        }
        let mut out = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(dest)
            .map_err(io_err)?;
        out.write_all(&data).map_err(io_err)?;
        out.flush().map_err(io_err)?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Internals
    // -----------------------------------------------------------------------

    /// File offset of block `index` (block 0 is the header).
    fn block_offset(&self, index: i32) -> Result<u64, GbfError> {
        let block_size = self.header.block_size as i64;
        if block_size <= 0 {
            return Err(GbfError::Corrupt("Corrupt file".to_string()));
        }
        let offset = (index as i64 + 1)
            .checked_mul(block_size)
            .ok_or_else(|| GbfError::IllegalArg("Buffer index too large".to_string()))?;
        if offset < 0 {
            return Err(GbfError::IllegalArg(
                "Buffer index out of range".to_string(),
            ));
        }
        Ok(offset as u64)
    }

    fn seek_to(&mut self, offset: u64) -> Result<(), GbfError> {
        let f = self
            .file
            .as_mut()
            .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
        f.seek(SeekFrom::Start(offset)).map(|_| ()).map_err(io_err)
    }

    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), GbfError> {
        let f = self
            .file
            .as_mut()
            .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
        f.read_exact(buf).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                GbfError::Eof("Unexpected end of file".to_string())
            } else {
                io_err(e)
            }
        })
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), GbfError> {
        let offset = {
            let f = self
                .file
                .as_mut()
                .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
            f.stream_position().map_err(io_err)?
        };
        let sig = if self.mirror_dedupe {
            Some(payload_sig(bytes))
        } else {
            None
        };
        let inside = self.mirror_dedupe && offset + bytes.len() as u64 <= self.file_len;
        if inside && sig.is_some() && self.mirrored.get(&offset) == sig.as_ref() {
            let skipped = MIRROR_SKIPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if skipped % 20000 == 0 {
                eprintln!("[MIRROR] skipped={}", skipped);
            }
            let f = self
                .file
                .as_mut()
                .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
            f.seek(SeekFrom::Current(bytes.len() as i64))
                .map_err(io_err)?;
            return Ok(());
        }
        {
            let f = self
                .file
                .as_mut()
                .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
            f.write_all(bytes).map_err(io_err)?;
        }
        if self.mirror_dedupe {
            self.mirrored.insert(offset, sig.unwrap());
            self.file_len = self.file_len.max(offset + bytes.len() as u64);
        }
        // Tally every 20,000 real writes: writes, skips and the hit rate.
        let writes = MIRROR_WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        MIRROR_BYTES.fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed);
        if writes % 20000 == 0 {
            let skips = MIRROR_SKIPS.load(std::sync::atomic::Ordering::Relaxed);
            let total = MIRROR_BYTES.load(std::sync::atomic::Ordering::Relaxed);
            let rate = skips as f64 / (skips + writes) as f64 * 100.0;
            eprintln!(
                "[MIRROR] writes={} skips={} hit={:.1}pct bytes={}",
                writes, skips, rate, total
            );
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), GbfError> {
        let f = self
            .file
            .as_mut()
            .ok_or_else(|| GbfError::Io("File is closed".to_string()))?;
        f.flush().map_err(io_err)
    }

    /// Parameters in write order, honoring [`BufferFile::param_order`].
    fn ordered_params(&self) -> Vec<(String, i32)> {
        let mut out: Vec<(String, i32)> = Vec::with_capacity(self.header.params.len());
        if let Some(order) = &self.param_order {
            for name in order {
                if let Some((n, v)) = self.header.params.iter().find(|(n, _)| n == name) {
                    if !out.iter().any(|(on, _)| on == n) {
                        out.push((n.clone(), *v));
                    }
                }
            }
        }
        for (n, v) in self.header.params.iter() {
            if !out.iter().any(|(on, _)| on == n) {
                out.push((n.clone(), *v));
            }
        }
        out
    }

    /// Walk the on-disk free chain starting at `first_free_index` and return the
    /// ascending free index list.
    fn load_free_indexes(&mut self) -> Result<Vec<i32>, GbfError> {
        let first = self.header.first_free_index;
        if first == -1 {
            return Ok(Vec::new());
        }
        if first < 0 {
            return Err(GbfError::Corrupt("Corrupt file".to_string()));
        }
        let estimate = if self.buffer_count > 0 {
            self.buffer_count as usize + 1
        } else {
            1
        };
        let mut links: Vec<(i32, i32)> = Vec::new();
        let mut current = first;
        while current != -1 {
            if current < 0 || current > self.buffer_count {
                return Err(GbfError::Corrupt("Corrupt file".to_string()));
            }
            if links.len() > estimate {
                return Err(GbfError::Corrupt("Corrupt file".to_string()));
            }
            let offset = self.block_offset(current)?;
            self.seek_to(offset)?;
            let mut raw = [0u8; BUFFER_PREFIX_SIZE];
            self.read_exact(&mut raw)?;
            let prefix = gbf::decode_block_prefix(&raw)?;
            if !prefix.is_empty() {
                return Err(GbfError::Corrupt("Corrupt file".to_string()));
            }
            links.push((current, prefix.id));
            current = prefix.id;
        }
        gbf::rebuild_free_indexes(first, &links)
    }

    /// Write the header, extend the file to a whole number of blocks and write
    /// every free block prefix (each linking to the next, smaller index).
    pub(crate) fn write_header(&mut self) -> Result<(), GbfError> {
        let order = self.ordered_params();
        let buffer_size = self.buffer_size();
        let mut total = gbf::FIXED_HEADER_LENGTH;
        for (name, _) in order.iter() {
            if name.len() > gbf::MAX_PARAM_NAME_LENGTH {
                return Err(GbfError::IllegalArg("Parm name too long".to_string()));
            }
            total = total
                .checked_add(4 + name.len() + 4)
                .ok_or_else(|| GbfError::Io("Buffer size too small".to_string()))?;
        }
        if total > buffer_size {
            return Err(GbfError::Io("Buffer size too small".to_string()));
        }
        for i in 0..order.len() {
            for j in (i + 1)..order.len() {
                if order[i].0 == order[j].0 {
                    return Err(GbfError::IllegalArg("Duplicate parm name".to_string()));
                }
            }
        }
        let links = gbf::build_free_chain(&self.free_indexes);
        let first_free = links.last().map(|(index, _)| *index).unwrap_or(-1);
        self.header.first_free_index = first_free;
        self.header.params = order;
        let bytes = gbf::encode_header(&self.header)?;
        if bytes.len() != self.header.block_size as usize {
            return Err(GbfError::Corrupt("Bad header size".to_string()));
        }
        self.seek_to(0)?;
        self.write_all(&bytes)?;
        self.flush()?;
        let block_size = self.header.block_size as i64;
        let mut required_blocks = self.buffer_count as i64;
        if let Some(&max_free) = self.free_indexes.last() {
            required_blocks = required_blocks.max(max_free as i64 + 1);
        }
        let need = ((required_blocks + 1).max(1) * block_size).max(block_size) as u64;
        if let Some(f) = self.file.as_mut() {
            let len = f.metadata().map_err(io_err)?.len();
            if len < need {
                f.set_len(need).map_err(io_err)?;
                self.mirrored.retain(|off, _| *off < need);
                self.file_len = need;
            }
        }
        for (index, next) in links.iter() {
            let offset = self.block_offset(*index)?;
            self.seek_to(offset)?;
            let prefix = BlockPrefix {
                flags: EMPTY_BUFFER,
                id: *next,
            };
            self.write_all(&gbf::encode_block_prefix(&prefix))?;
        }
        self.flush()
    }
}

#[cfg(test)]
mod tests;
