//! Read side of Ghidra version files (`.ver.N.gbf`).
//!
//! A version file is a standard block file whose parameters describe a buffer
//! map chain (`(origIndex, vfIndex)` 8-byte pairs), a free-index chain (4-byte
//! entries) and the original/target file ids. [`VersionHandler`] opens a
//! contiguous range of version files, validates the file-id linkage, lets the
//! earliest file win for a buffer index and serves old buffers. It mirrors
//! `Ghidra/Framework/DB/src/main/java/db/buffers/VersionFileHandler.java`.
//!
//! This module is read-only: version files are still written by Java.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use super::bfile::BufferFile;
use super::gbf::GbfError;

/// Magic value stored in `~VF.VersionFile`.
pub const VF_MAGIC: i32 = 0x382D_3435;

const MAGIC_KEY: &str = "~VF.VersionFile";
const ORIGINAL_ID_HI_KEY: &str = "~VF.OriginalIdHi";
const ORIGINAL_ID_LOW_KEY: &str = "~VF.OriginalIdLow";
const ORIGINAL_COUNT_KEY: &str = "~VF.OrigBufCnt";
const MAP_KEY: &str = "~VF.MapIndex";
const FREE_LIST_KEY: &str = "~VF.FreeListIndex";
const FREE_LIST_SIZE_KEY: &str = "~VF.FreeListSize";
const TARGET_ID_HI_KEY: &str = "~VF.TargetIdHi";
const TARGET_ID_LOW_KEY: &str = "~VF.TargetIdLow";

/// Offset of the next-block index inside a map/free-list block.
const NEXT_INDEX_OFFSET: usize = 0;
/// Offset of the first map/free-list entry inside a block.
const FIRST_ENTRY_OFFSET: usize = 4;
/// Size of one `(origIndex, vfIndex)` buffer-map entry.
const MAP_ENTRY_SIZE: i32 = 8;
/// Size of one free-index-list entry.
const FREE_LIST_ENTRY_SIZE: i32 = 4;

const CORRUPT_FILE: &str = "Corrupt version file";
const BAD_BUFFER_MAP: &str = "Version file is corrupt - bad buffer map";
const BAD_FREE_LIST: &str = "Version file is corrupt - bad free list";
const WRONG_FILE_ID: &str = "Incorrect version file - wrong file ID";
const CLOSED: &str = "Version file is closed";

/// Failure modes of the version-file read side.
///
/// The messages are the Java texts of `VersionFile`/`VersionFileHandler`; the
/// four corruption texts are preserved verbatim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VersionError {
    /// Underlying block-file I/O or range failure.
    Io(String),
    /// A caller argument is illegal; the FFI layer maps it to
    /// `GN_E_ILLEGAL_ARG`. Carries the message.
    IllegalArg(String),
    /// The requested version file does not exist.
    FileNotFound(PathBuf),
    /// The caller supplied a buffer of the wrong size.
    BadBufferSize(String),
    /// Missing magic or reserved parameter.
    CorruptFile,
    /// Broken buffer-map chain.
    BadBufferMap,
    /// Broken free-index chain.
    BadFreeList,
    /// Broken file-id linkage between version files.
    WrongFileId,
    /// A parameter is absent; carries its name.
    NoSuchElement(String),
    /// The handler has been closed.
    Closed,
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VersionError::Io(message) => f.write_str(message),
            VersionError::IllegalArg(message) => f.write_str(message),
            VersionError::FileNotFound(path) => write!(f, "{}", path.display()),
            VersionError::BadBufferSize(message) => f.write_str(message),
            VersionError::CorruptFile => f.write_str(CORRUPT_FILE),
            VersionError::BadBufferMap => f.write_str(BAD_BUFFER_MAP),
            VersionError::BadFreeList => f.write_str(BAD_FREE_LIST),
            VersionError::WrongFileId => f.write_str(WRONG_FILE_ID),
            VersionError::NoSuchElement(name) => f.write_str(name),
            VersionError::Closed => f.write_str(CLOSED),
        }
    }
}

impl std::error::Error for VersionError {}

/// Result of [`VersionHandler::get_old_buffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldBuffer {
    /// The buffer was not modified and must come from the current file.
    Missing,
    /// The buffer is empty in the original file (`id = -1`): either a free
    /// index, or a mapped block without payload. Nothing is copied.
    Empty,
    /// The version files serve the buffer; `id` is the stored block id and
    /// `size` the owning version file's buffer size.
    Found { id: i32, size: i32 },
}

/// Map a kernel failure onto the version-file error surface.
///
/// Range/EOF failures of the `.gbf` layer (e.g. a chain `nextIndex` past the
/// end of the file) keep their own text; the corruption texts are produced only
/// by this module.
fn gbf_error(error: GbfError) -> VersionError {
    VersionError::Io(error.message().to_string())
}

/// Big-endian int32 at `offset` inside a block payload.
fn int_at(data: &[u8], offset: usize) -> Result<i32, VersionError> {
    let bytes = data
        .get(offset..offset + 4)
        .ok_or_else(|| VersionError::Io("Unexpected end of file".to_string()))?;
    Ok(i32::from_be_bytes(bytes.try_into().expect("four bytes")))
}

/// Combine the hi/lo halves of a file id the way Java does.
fn file_id(hi: i32, low: i32) -> i64 {
    ((hi as i64) << 32) | (low as u32 as i64)
}

/// Reserved parameter value; a missing key makes the file corrupt.
fn reserved_param(file: &BufferFile, name: &str) -> Result<i32, VersionError> {
    file.get_param(name).ok_or(VersionError::CorruptFile)
}

/// Reject a chain that revisits a block or walks more blocks than the file has.
///
/// Java's `readBufferMap`/`readFreeIndexList` have no bound, so a corrupt
/// `nextIndex` cycle would spin forever. `VersionFile`'s writer never emits such
/// chains; this is a defensive read-side limit (on-disk format unchanged).
fn enter_chain_block(
    file: &BufferFile,
    visited: &mut HashSet<i32>,
    index: i32,
    error: VersionError,
) -> Result<(), VersionError> {
    // Buffer 0..=index_count() can hold chain blocks; more visits than that is
    // a repeat by definition.
    if !visited.insert(index) || visited.len() as i32 > file.index_count() + 1 {
        return Err(error);
    }
    Ok(())
}

/// Walk the buffer-map chain: `nextIndex` at offset 0, `(origIndex, vfIndex)`
/// pairs from offset 4, terminated by a negative `origIndex`.
fn read_buffer_map(file: &mut BufferFile, head: i32) -> Result<Vec<(i32, i32)>, VersionError> {
    let max_offset = file.buffer_size() as i32 - MAP_ENTRY_SIZE;
    let mut data = vec![0u8; file.buffer_size()];
    let mut visited: HashSet<i32> = HashSet::new();
    let mut index = head;
    let mut info = file.get_buffer(index, &mut data).map_err(gbf_error)?;
    if info.empty {
        return Err(VersionError::BadBufferMap);
    }
    enter_chain_block(file, &mut visited, index, VersionError::BadBufferMap)?;
    let mut entries: Vec<(i32, i32)> = Vec::new();
    let mut positions: HashMap<i32, usize> = HashMap::new();
    let mut offset = FIRST_ENTRY_OFFSET;
    loop {
        if offset as i32 > max_offset {
            // The next block is fetched before the entry is read.
            index = int_at(&data, NEXT_INDEX_OFFSET)?;
            enter_chain_block(file, &mut visited, index, VersionError::BadBufferMap)?;
            info = file.get_buffer(index, &mut data).map_err(gbf_error)?;
            if info.empty {
                return Err(VersionError::BadBufferMap);
            }
            offset = FIRST_ENTRY_OFFSET;
        }
        let orig_index = int_at(&data, offset)?;
        if orig_index < 0 {
            return Ok(entries);
        }
        let vf_index = int_at(&data, offset + 4)?;
        // `Hashtable.put`: a duplicate original index keeps its position and
        // takes the version-file index of the later entry.
        match positions.get(&orig_index) {
            Some(&position) => entries[position].1 = vf_index,
            None => {
                positions.insert(orig_index, entries.len());
                entries.push((orig_index, vf_index));
            }
        }
        offset += MAP_ENTRY_SIZE as usize;
    }
}

/// Walk the free-index chain: `nextIndex` at offset 0, 4-byte entries from
/// offset 4, terminated by `-1`.
///
/// Exactly `size` entries must be stored; an empty block, a missing entry and a
/// surplus entry are all the Java "bad free list" condition.
fn read_free_index_list(
    file: &mut BufferFile,
    head: i32,
    size: i32,
) -> Result<Vec<i32>, VersionError> {
    if size < 0 {
        return Err(VersionError::BadFreeList);
    }
    let max_offset = file.buffer_size() as i32 - FREE_LIST_ENTRY_SIZE;
    let mut data = vec![0u8; file.buffer_size()];
    let mut visited: HashSet<i32> = HashSet::new();
    let mut index = head;
    let mut info = file.get_buffer(index, &mut data).map_err(gbf_error)?;
    if info.empty {
        return Err(VersionError::BadFreeList);
    }
    enter_chain_block(file, &mut visited, index, VersionError::BadFreeList)?;
    let mut free = Vec::new();
    let mut offset = FIRST_ENTRY_OFFSET;
    loop {
        if offset as i32 > max_offset {
            index = int_at(&data, NEXT_INDEX_OFFSET)?;
            enter_chain_block(file, &mut visited, index, VersionError::BadFreeList)?;
            info = file.get_buffer(index, &mut data).map_err(gbf_error)?;
            if info.empty {
                return Err(VersionError::BadFreeList);
            }
            offset = FIRST_ENTRY_OFFSET;
        }
        let entry = int_at(&data, offset)?;
        if entry < 0 {
            break;
        }
        if free.len() == size as usize {
            return Err(VersionError::BadFreeList);
        }
        free.push(entry);
        offset += FREE_LIST_ENTRY_SIZE as usize;
    }
    if free.len() != size as usize {
        return Err(VersionError::BadFreeList);
    }
    free.sort_unstable();
    Ok(free)
}

/// Parsed content of one `.ver.N.gbf`.
#[derive(Debug, Clone)]
pub struct VersionMeta {
    /// Payload size of the version file's blocks.
    buffer_size: i32,
    /// Buffer count of the original buffer file.
    original_count: i32,
    /// File id of the original buffer file.
    original_file_id: i64,
    /// File id of the buffer file this version file applies to.
    target_file_id: i64,
    /// `(origIndex, vfIndex)` pairs in file order.
    map: Vec<(i32, i32)>,
    /// Free indexes of the original buffer file, ascending.
    free_indexes: Vec<i32>,
    /// Every parameter in storage order, `~VF.*` keys included.
    params: Vec<(String, i32)>,
}

impl VersionMeta {
    /// Parse `path` read-only; the handle is released again even on failure.
    fn read(path: &Path) -> Result<Self, VersionError> {
        if !path.is_file() {
            return Err(VersionError::FileNotFound(path.to_path_buf()));
        }
        let mut file = BufferFile::open(path, true).map_err(gbf_error)?;
        let parsed = Self::parse(&mut file);
        file.close().map_err(gbf_error)?;
        parsed
    }

    fn parse(file: &mut BufferFile) -> Result<Self, VersionError> {
        if file.get_param(MAGIC_KEY) != Some(VF_MAGIC) {
            return Err(VersionError::CorruptFile);
        }
        let original_count = reserved_param(file, ORIGINAL_COUNT_KEY)?;
        let original_file_id = file_id(
            reserved_param(file, ORIGINAL_ID_HI_KEY)?,
            reserved_param(file, ORIGINAL_ID_LOW_KEY)?,
        );
        let target_file_id = file_id(
            reserved_param(file, TARGET_ID_HI_KEY)?,
            reserved_param(file, TARGET_ID_LOW_KEY)?,
        );
        let map_head = reserved_param(file, MAP_KEY)?;
        let free_head = reserved_param(file, FREE_LIST_KEY)?;
        let free_size = reserved_param(file, FREE_LIST_SIZE_KEY)?;

        let map = read_buffer_map(file, map_head)?;
        let free_indexes = read_free_index_list(file, free_head, free_size)?;
        let params = file
            .param_names()
            .into_iter()
            .filter_map(|name| file.get_param(&name).map(|value| (name, value)))
            .collect();
        Ok(Self {
            buffer_size: file.buffer_size() as i32,
            original_count,
            original_file_id,
            target_file_id,
            map,
            free_indexes,
            params,
        })
    }
}

/// A contiguous chain of version files used to rebuild an older buffer file.
///
/// At most one version file is open at a time; construction leaves the last one
/// open, exactly like `VersionFileHandler`.
#[derive(Debug)]
pub struct VersionHandler {
    /// One path per version file, in ascending version order.
    paths: Vec<PathBuf>,
    /// Parsed content of every version file.
    metas: Vec<VersionMeta>,
    /// Owner of a buffer index: `(version file position, vfIndex)`. The first
    /// file mapping an index wins.
    owners: HashMap<i32, (usize, i32)>,
    /// Position of the version file currently open, if any.
    open_index: Option<usize>,
    /// The single open version file.
    file: Option<BufferFile>,
    /// True once `close` ran.
    closed: bool,
}

impl VersionHandler {
    /// Open the version files `orig_ver .. target_ver` serving `target_file_id`.
    ///
    /// The chain must be contiguous (`paths.len() == target_ver - orig_ver`),
    /// every file must target the next file's original id and the last file
    /// must target `target_file_id`.
    pub fn open(
        paths: &[PathBuf],
        target_file_id: i64,
        target_ver: i32,
        orig_ver: i32,
    ) -> Result<Self, VersionError> {
        let expected = target_ver.saturating_sub(orig_ver);
        if target_ver <= orig_ver || expected as usize != paths.len() {
            // Caller error, not a file problem: the FFI layer maps this to
            // `GN_E_ILLEGAL_ARG`.
            return Err(VersionError::IllegalArg(format!(
                "Illegal version range: {} version file(s) for versions {}..{}",
                paths.len(),
                orig_ver,
                target_ver
            )));
        }

        let mut metas: Vec<VersionMeta> = Vec::with_capacity(paths.len());
        for path in paths.iter() {
            let meta = VersionMeta::read(path)?;
            if let Some(previous) = metas.last() {
                if previous.target_file_id != meta.original_file_id {
                    return Err(VersionError::WrongFileId);
                }
            }
            metas.push(meta);
        }
        // Only the last file's target id has to match the served buffer file.
        if metas.last().map(|meta| meta.target_file_id) != Some(target_file_id) {
            return Err(VersionError::WrongFileId);
        }

        let mut owners: HashMap<i32, (usize, i32)> = HashMap::new();
        for (position, meta) in metas.iter().enumerate() {
            for (orig_index, vf_index) in meta.map.iter() {
                owners.entry(*orig_index).or_insert((position, *vf_index));
            }
        }

        // Parsing closed every handle; keep the last file open like Java does.
        let last = metas.len() - 1;
        let file = BufferFile::open(&paths[last], true).map_err(gbf_error)?;
        Ok(Self {
            paths: paths.to_vec(),
            metas,
            owners,
            open_index: Some(last),
            file: Some(file),
            closed: false,
        })
    }

    /// File id of the original buffer file (first version file only).
    pub fn original_file_id(&self) -> i64 {
        self.metas[0].original_file_id
    }

    /// Buffer count of the original buffer file (first version file only).
    pub fn original_buffer_count(&self) -> i32 {
        self.metas[0].original_count
    }

    /// Free indexes of the original buffer file, ascending (first file only).
    pub fn free_indexes(&self) -> &[i32] {
        &self.metas[0].free_indexes
    }

    /// Parameter names of the first version file in on-disk storage order,
    /// reserved `~VF.*` keys included.
    ///
    /// Java filters the reserved prefix and rebuilds its two `Hashtable` layers
    /// itself, so no enumeration order is inferred here.
    pub fn old_parameter_names(&self) -> Vec<String> {
        self.metas[0]
            .params
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Value of a first-version-file parameter.
    pub fn old_parameter(&self, name: &str) -> Option<i32> {
        self.metas[0]
            .params
            .iter()
            .find(|(stored, _)| stored == name)
            .map(|(_, value)| *value)
    }

    /// Look up the original buffer stored for `index`.
    ///
    /// Without `data` only metadata is reported and no payload reaches the
    /// caller. With `data` the slice must match the owning version file's buffer
    /// size; the payload is read into it. A free index is reported without
    /// touching the file, and an index the version files never modified is
    /// [`OldBuffer::Missing`].
    pub fn get_old_buffer(
        &mut self,
        index: i32,
        data: Option<&mut [u8]>,
    ) -> Result<OldBuffer, VersionError> {
        if self.closed {
            return Err(VersionError::Closed);
        }
        if let Some(&(owner, vf_index)) = self.owners.get(&index) {
            let size = self.metas[owner].buffer_size;
            let mut scratch = Vec::new();
            let buffer: &mut [u8] = match data {
                Some(slice) => {
                    if slice.len() != size as usize {
                        return Err(VersionError::BadBufferSize("Bad buffer size".to_string()));
                    }
                    slice
                }
                None => {
                    scratch.resize(size.max(0) as usize, 0);
                    &mut scratch
                }
            };
            self.open_owner(owner)?;
            let info = self
                .file
                .as_mut()
                .expect("open_owner leaves a handle")
                .get_buffer(vf_index, buffer)
                .map_err(gbf_error)?;
            // A mapped block without payload is an empty buffer in Java too:
            // `LocalBufferFile.get` reports `id=-1, empty=true` and copies nothing.
            if info.empty {
                return Ok(OldBuffer::Empty);
            }
            return Ok(OldBuffer::Found { id: info.id, size });
        }
        if self.metas[0].free_indexes.binary_search(&index).is_ok() {
            return Ok(OldBuffer::Empty);
        }
        Ok(OldBuffer::Missing)
    }

    /// Bit map of the original buffers the version files store.
    ///
    /// Length is `(original_count + 7) / 8`, bits past `original_count` in the
    /// last byte are set and owner indexes at or past the count are ignored.
    pub fn forward_mod_map(&self) -> Vec<u8> {
        let count = self.metas[0].original_count;
        if count <= 0 {
            return Vec::new();
        }
        let len = (count as usize + 7) / 8;
        let mut data = vec![0u8; len];
        let excess = (count % 8) as u32;
        if excess != 0 {
            data[len - 1] |= 0xffu8 << excess;
        }
        for &index in self.owners.keys() {
            if index >= 0 && index < count {
                data[(index / 8) as usize] |= 1u8 << (index % 8);
            }
        }
        data
    }

    /// Close the open version file. Idempotent.
    pub fn close(&mut self) -> Result<(), VersionError> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        self.open_index = None;
        match self.file.take() {
            Some(mut file) => file.close().map_err(gbf_error),
            None => Ok(()),
        }
    }

    /// Make the owner's version file the single open file.
    fn open_owner(&mut self, owner: usize) -> Result<(), VersionError> {
        if self.open_index == Some(owner) && self.file.is_some() {
            return Ok(());
        }
        // Java closes the previous version file before opening the next one.
        if let Some(mut current) = self.file.take() {
            current.close().map_err(gbf_error)?;
        }
        self.open_index = None;
        let file = BufferFile::open(&self.paths[owner], true).map_err(gbf_error)?;
        self.file = Some(file);
        self.open_index = Some(owner);
        Ok(())
    }
}

// The `ffi_version` tests reuse `write_vf` and its fixture helpers so the
// `.ver.N.gbf` writer exists exactly once.
#[cfg(test)]
pub(crate) mod tests;
