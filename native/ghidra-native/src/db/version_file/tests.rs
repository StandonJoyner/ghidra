use super::*;
use crate::db::bfile::BufferFile;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Buffer sizes the plan review requires for the block-boundary fixtures.
///
/// 4096 matters on its own: at that size an exactly full free block ends on
/// the very last payload byte of the block, so the block-crossing test has
/// to read the entry at `buffer_size - 4`.
const BUFFER_SIZES: [i32; 2] = [1024, 4096];

pub(crate) fn temp_path(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "ghidra-native-vf-{}-{}-{}.ver.1.gbf",
        tag,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

pub(crate) fn cleanup(path: &Path) {
    let _ = std::fs::remove_file(path);
}

pub(crate) fn put_i32(data: &mut [u8], offset: usize, value: i32) {
    data[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

/// Map entries that fill one chain block exactly (`(buffer_size - 8) / 8`).
fn map_entries_per_block(buffer_size: i32) -> usize {
    ((buffer_size - MAP_ENTRY_SIZE) / MAP_ENTRY_SIZE) as usize
}

/// Free entries that fill one chain block exactly (`(buffer_size - 4) / 4`).
fn free_entries_per_block(buffer_size: i32) -> usize {
    ((buffer_size - FREE_LIST_ENTRY_SIZE) / FREE_LIST_ENTRY_SIZE) as usize
}

/// Blocks [`write_chain`] needs for `count` entries.
///
/// Entries never straddle blocks, and a completely full last data block
/// puts the `-1` terminator into one additional block.
fn chain_blocks(count: usize, per_block: usize) -> usize {
    let used = count.div_ceil(per_block);
    if used * per_block == count {
        // The last data block is exactly full, so the terminator needs one.
        used + 1
    } else {
        used
    }
}

/// Description of a version file written by [`write_vf`].
#[derive(Clone)]
pub(crate) struct VfSpec {
    pub(crate) buffer_size: i32,
    pub(crate) original_count: i32,
    pub(crate) original_id: i64,
    pub(crate) target_id: i64,
    /// `(origIndex, stored buffer id)`; each entry gets its own payload block.
    pub(crate) map: Vec<(i32, i32)>,
    pub(crate) free: Vec<i32>,
    /// Business parameters appended after the nine reserved `~VF.*` keys.
    pub(crate) params: Vec<(&'static str, i32)>,
}

impl VfSpec {
    pub(crate) fn new(original_id: i64, target_id: i64) -> Self {
        Self {
            buffer_size: 1024,
            original_count: 10,
            original_id,
            target_id,
            map: Vec::new(),
            free: Vec::new(),
            params: Vec::new(),
        }
    }

    pub(crate) fn with_buffer_size(mut self, buffer_size: i32) -> Self {
        self.buffer_size = buffer_size;
        self
    }

    pub(crate) fn with_original_count(mut self, count: i32) -> Self {
        self.original_count = count;
        self
    }

    pub(crate) fn with_map(mut self, pairs: &[(i32, i32)]) -> Self {
        self.map = pairs.to_vec();
        self
    }

    pub(crate) fn with_free(mut self, indexes: &[i32]) -> Self {
        self.free = indexes.to_vec();
        self
    }

    pub(crate) fn with_params(mut self, params: &[(&'static str, i32)]) -> Self {
        self.params = params.to_vec();
        self
    }
}

/// Block layout produced by [`write_vf`].
pub(crate) struct VfLayout {
    pub(crate) map_index: i32,
    pub(crate) free_index: i32,
    pub(crate) map_blocks: Vec<i32>,
    pub(crate) free_blocks: Vec<i32>,
    /// Payload block index for each map entry, in map order.
    pub(crate) old_blocks: Vec<i32>,
}

/// Write a chain of blocks: offset 0 holds the next index, `chunk`-sized
/// entries start at offset 4 and the list is terminated by `-1`.
///
/// Mirrors `VersionFile.updateBufferMap`/`saveFreeIndexList`: a new block is
/// started *before* an entry that would not fit, so entries never straddle
/// blocks.
fn write_chain(
    file: &mut BufferFile,
    next_index: &mut i32,
    chunk: usize,
    values: &[i32],
) -> (i32, Vec<i32>) {
    assert_eq!(values.len() % chunk, 0, "entries are written whole");
    let size = file.buffer_size();
    let max_offset = size as i32 - (chunk * 4) as i32;
    let head = *next_index;
    let mut blocks = Vec::new();
    let mut index = head;
    *next_index += 1;
    let mut data = vec![0u8; size];
    put_i32(&mut data, 0, -1);
    let mut offset = 4usize;
    for group in values.chunks(chunk) {
        if offset as i32 > max_offset {
            let next = *next_index;
            *next_index += 1;
            put_i32(&mut data, 0, next);
            file.put_buffer(index, index, false, Some(&data)).unwrap();
            blocks.push(index);
            index = next;
            data = vec![0u8; size];
            put_i32(&mut data, 0, -1);
            offset = 4;
        }
        for value in group {
            put_i32(&mut data, offset, *value);
            offset += 4;
        }
    }
    if offset as i32 > max_offset {
        let next = *next_index;
        *next_index += 1;
        put_i32(&mut data, 0, next);
        file.put_buffer(index, index, false, Some(&data)).unwrap();
        blocks.push(index);
        index = next;
        data = vec![0u8; size];
        put_i32(&mut data, 0, -1);
        offset = 4;
    }
    put_i32(&mut data, offset, -1);
    file.put_buffer(index, index, false, Some(&data)).unwrap();
    blocks.push(index);
    (head, blocks)
}

/// Write a valid `.ver.N.gbf` fixture.
///
/// The nine reserved parameters are stored in the exact order Java writes
/// them, followed by the business parameters. Map payload blocks hold the
/// stored buffer id the read side must report back.
pub(crate) fn write_vf(path: &Path, spec: &VfSpec) -> VfLayout {
    let mut file = BufferFile::create(path, spec.buffer_size).unwrap();
    let mut next: i32 = 0;

    let mut pairs = Vec::with_capacity(spec.map.len() * 2);
    let mut old_blocks = Vec::with_capacity(spec.map.len());
    for (orig, id) in spec.map.iter() {
        let index = next;
        next += 1;
        let payload = vec![*id as u8; spec.buffer_size as usize];
        file.put_buffer(index, *id, false, Some(&payload)).unwrap();
        pairs.push(*orig);
        pairs.push(index);
        old_blocks.push(index);
    }

    let (map_index, map_blocks) = write_chain(&mut file, &mut next, 2, &pairs);
    let (free_index, free_blocks) = write_chain(&mut file, &mut next, 1, &spec.free);

    file.set_param("~VF.VersionFile", VF_MAGIC).unwrap();
    file.set_param("~VF.OriginalIdHi", (spec.original_id >> 32) as i32)
        .unwrap();
    file.set_param("~VF.OriginalIdLow", spec.original_id as i32)
        .unwrap();
    file.set_param("~VF.OrigBufCnt", spec.original_count)
        .unwrap();
    file.set_param("~VF.MapIndex", map_index).unwrap();
    file.set_param("~VF.FreeListIndex", free_index).unwrap();
    file.set_param("~VF.FreeListSize", spec.free.len() as i32)
        .unwrap();
    file.set_param("~VF.TargetIdHi", (spec.target_id >> 32) as i32)
        .unwrap();
    file.set_param("~VF.TargetIdLow", spec.target_id as i32)
        .unwrap();
    for (name, value) in spec.params.iter() {
        file.set_param(name, *value).unwrap();
    }
    file.close().unwrap();

    VfLayout {
        map_index,
        free_index,
        map_blocks,
        free_blocks,
        old_blocks,
    }
}

/// Reopen a fixture for writing, apply `edit` and persist the header again.
pub(crate) fn edit(path: &Path, edit: impl FnOnce(&mut BufferFile)) {
    let mut file = BufferFile::open(path, false).unwrap();
    edit(&mut file);
    file.close().unwrap();
}

/// Point `block`'s chain link at `next` and clear the `-1` terminator
/// [`write_chain`] wrote at `terminator_offset`, so the walk reads entries
/// past the last stored one and has to cross the block boundary.
fn patch_chain_block(file: &mut BufferFile, block: i32, next: i32, terminator_offset: usize) {
    let mut data = vec![0u8; file.buffer_size()];
    file.get_buffer(block, &mut data).unwrap();
    put_i32(&mut data, NEXT_INDEX_OFFSET, next);
    put_i32(&mut data, terminator_offset, 0);
    file.put_buffer(block, block, false, Some(&data)).unwrap();
}

#[test]
fn metadata_and_params_roundtrip() {
    let path = temp_path("metadata");
    cleanup(&path);
    let orig_id = 0x1122_3344_5566_7788;
    let target_id = 0x7766_5544_3322_1100;
    let spec = VfSpec::new(orig_id, target_id)
        .with_map(&[(3, 2), (7, 4)])
        .with_free(&[1, 9])
        .with_params(&[("Alpha", 11), ("Beta", 22)]);
    write_vf(&path, &spec);

    let mut h = VersionHandler::open(&[path.clone()], target_id, 2, 1).unwrap();
    assert_eq!(h.original_buffer_count(), 10);
    assert_eq!(h.original_file_id(), orig_id);
    assert_eq!(h.free_indexes(), vec![1, 9]);
    let names = h.old_parameter_names(); // storage order, `~VF.*` included
    assert_eq!(names.last().map(String::as_str), Some("Beta"));
    assert!(names.contains(&"~VF.VersionFile".to_string()));
    assert_eq!(h.old_parameter("Alpha"), Some(11));
    assert_eq!(h.old_parameter("Missing"), None);
    h.close().unwrap();
    cleanup(&path);
}

#[test]
fn earliest_version_wins_and_chain_ids() {
    let first = temp_path("earliest-1");
    let second = temp_path("earliest-2");
    cleanup(&first);
    cleanup(&second);
    let original_id = 0x0101_0202_0303_0404;
    let middle_id = 0x1111_2222_3333_4444;
    let target_id = 0x5555_6666_7777_8888;
    write_vf(
        &first,
        &VfSpec::new(original_id, middle_id).with_map(&[(5, 2)]),
    );
    write_vf(
        &second,
        &VfSpec::new(middle_id, target_id).with_map(&[(5, 9)]),
    );

    let mut h =
        VersionHandler::open(&[first.clone(), second.clone()], target_id, 3, 1).unwrap();
    assert_eq!(h.original_file_id(), original_id);
    assert_eq!(
        h.get_old_buffer(5, None).unwrap(),
        OldBuffer::Found { id: 2, size: 1024 }
    );
    h.close().unwrap();
    cleanup(&first);
    cleanup(&second);
}

#[test]
fn single_block_map_and_free() {
    let path = temp_path("single-block");
    cleanup(&path);
    let spec = VfSpec::new(1, 2)
        .with_map(&[(3, 30), (7, 70)])
        .with_free(&[1, 9]);
    let layout = write_vf(&path, &spec);
    assert_eq!(layout.map_blocks.len(), 1);
    assert_eq!(layout.free_blocks.len(), 1);

    let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
    assert_eq!(
        h.get_old_buffer(3, None).unwrap(),
        OldBuffer::Found { id: 30, size: 1024 }
    );
    let mut data = vec![0u8; 1024];
    assert_eq!(
        h.get_old_buffer(7, Some(&mut data)).unwrap(),
        OldBuffer::Found { id: 70, size: 1024 }
    );
    assert!(
        data.iter().all(|&byte| byte == 70),
        "payload of the owner block"
    );
    assert_eq!(h.get_old_buffer(1, None).unwrap(), OldBuffer::Empty);
    assert_eq!(
        h.get_old_buffer(1, Some(&mut data)).unwrap(),
        OldBuffer::Empty
    );
    assert_eq!(h.get_old_buffer(4, None).unwrap(), OldBuffer::Missing);
    let mut short = vec![0u8; 8];
    assert_eq!(
        h.get_old_buffer(3, Some(&mut short)),
        Err(VersionError::BadBufferSize("Bad buffer size".to_string()))
    );
    h.close().unwrap();
    cleanup(&path);
}

/// A mapped block that carries no payload is an empty buffer, exactly like
/// `LocalBufferFile.get` reporting `id=-1, empty=true` and copying nothing.
#[test]
fn mapped_block_without_payload_is_empty() {
    let path = temp_path("mapped-empty");
    cleanup(&path);
    let layout = write_vf(&path, &VfSpec::new(1, 2).with_map(&[(3, 30)]));
    edit(&path, |file| {
        file.put_buffer(layout.old_blocks[0], -1, true, None)
            .unwrap();
    });

    let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
    let mut data = vec![0xa5u8; 1024];
    assert_eq!(h.get_old_buffer(3, None).unwrap(), OldBuffer::Empty);
    assert_eq!(
        h.get_old_buffer(3, Some(&mut data)).unwrap(),
        OldBuffer::Empty
    );
    assert!(data.iter().all(|&byte| byte == 0xa5), "payload is not read");
    h.close().unwrap();
    cleanup(&path);
}

#[test]
fn map_chain_multiple_blocks() {
    for buffer_size in BUFFER_SIZES {
        let path = temp_path("map-chain");
        cleanup(&path);
        let pairs: Vec<(i32, i32)> = (0..600).map(|index| (index, index)).collect();
        let spec = VfSpec::new(1, 2)
            .with_buffer_size(buffer_size)
            .with_original_count(600)
            .with_map(&pairs);
        let layout = write_vf(&path, &spec);
        let expected = chain_blocks(pairs.len(), map_entries_per_block(buffer_size));
        assert!(expected >= 2, "600 pairs must cross a block boundary");
        assert_eq!(
            layout.map_blocks.len(),
            expected,
            "600 pairs at buffer size {} span {} blocks: {:?}",
            buffer_size,
            expected,
            layout.map_blocks
        );

        let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
        assert_eq!(h.original_buffer_count(), 600);
        assert_eq!(
            h.get_old_buffer(0, None).unwrap(),
            OldBuffer::Found {
                id: 0,
                size: buffer_size
            }
        );
        let mut last = vec![0u8; buffer_size as usize];
        assert_eq!(
            h.get_old_buffer(599, Some(&mut last)).unwrap(),
            OldBuffer::Found {
                id: 599,
                size: buffer_size
            }
        );
        assert!(
            last.iter().all(|&byte| byte == (599 % 256) as u8),
            "payload of the last pair"
        );
        // 600 owners fill the whole (count+7)/8 bit map for both sizes.
        let map = h.forward_mod_map();
        assert_eq!(map.len(), 75);
        assert!(map.iter().all(|&byte| byte == 0xff));
        h.close().unwrap();
        cleanup(&path);
    }
}

#[test]
fn free_chain_multiple_blocks() {
    for buffer_size in BUFFER_SIZES {
        let path = temp_path("free-chain");
        cleanup(&path);
        let free: Vec<i32> = (0..1200).rev().collect();
        let spec = VfSpec::new(1, 2)
            .with_buffer_size(buffer_size)
            .with_original_count(1200)
            .with_free(&free);
        let layout = write_vf(&path, &spec);
        let expected = chain_blocks(free.len(), free_entries_per_block(buffer_size));
        assert!(
            expected >= 2,
            "1200 free entries must cross a block boundary"
        );
        assert_eq!(
            layout.free_blocks.len(),
            expected,
            "1200 free entries at buffer size {} span {} blocks: {:?}",
            buffer_size,
            expected,
            layout.free_blocks
        );

        let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
        let indexes = h.free_indexes();
        assert_eq!(indexes.len(), 1200);
        assert!(
            indexes.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted ascending"
        );
        assert_eq!(indexes.first(), Some(&0));
        assert_eq!(indexes.last(), Some(&1199));
        assert_eq!(h.get_old_buffer(0, None).unwrap(), OldBuffer::Empty);
        assert_eq!(h.get_old_buffer(500, None).unwrap(), OldBuffer::Empty);
        assert_eq!(h.get_old_buffer(1199, None).unwrap(), OldBuffer::Empty);
        assert_eq!(h.get_old_buffer(1200, None).unwrap(), OldBuffer::Missing);
        h.close().unwrap();
        cleanup(&path);
    }
}

/// A chain block filled to its very last byte must still be read correctly.
///
/// An exactly full data block ends on the block's last payload byte (offset
/// `buffer_size - 8` for a map pair, `buffer_size - 4` for a free entry) and
/// the `-1` terminator moves into a fresh second block. 4096 is the size the
/// plan review calls out: the last free entry then occupies the final
/// payload byte of the block.
#[test]
fn exactly_full_chain_blocks() {
    for buffer_size in BUFFER_SIZES {
        // Map: entries_per_block pairs fill block 0 to its last byte.
        let pairs_count = map_entries_per_block(buffer_size);
        let map_path = temp_path("full-map");
        cleanup(&map_path);
        let pairs: Vec<(i32, i32)> = (0..pairs_count as i32)
            .map(|index| (index, index))
            .collect();
        let layout = write_vf(
            &map_path,
            &VfSpec::new(1, 2)
                .with_buffer_size(buffer_size)
                .with_original_count(pairs_count as i32)
                .with_map(&pairs),
        );
        assert_eq!(
            layout.map_blocks.len(),
            2,
            "an exactly full map block at {} needs one extra block for the \
             terminator: {:?}",
            buffer_size,
            layout.map_blocks
        );

        let mut h = VersionHandler::open(&[map_path.clone()], 2, 2, 1).unwrap();
        let last = pairs_count as i32 - 1;
        assert_eq!(
            h.get_old_buffer(last, None).unwrap(),
            OldBuffer::Found {
                id: last,
                size: buffer_size
            }
        );
        let map = h.forward_mod_map();
        assert_eq!(map.len(), pairs_count.div_ceil(8));
        assert!(map.iter().all(|&byte| byte == 0xff));
        h.close().unwrap();
        cleanup(&map_path);

        // Free: entries_per_block entries fill block 0 to its last byte.
        let free_count = free_entries_per_block(buffer_size);
        let free_path = temp_path("full-free");
        cleanup(&free_path);
        let free: Vec<i32> = (0..free_count as i32).collect();
        let layout = write_vf(
            &free_path,
            &VfSpec::new(3, 4)
                .with_buffer_size(buffer_size)
                .with_original_count(free_count as i32)
                .with_free(&free),
        );
        assert_eq!(
            layout.free_blocks.len(),
            2,
            "an exactly full free block at {} needs one extra block for the \
             terminator: {:?}",
            buffer_size,
            layout.free_blocks
        );

        let mut h = VersionHandler::open(&[free_path.clone()], 4, 2, 1).unwrap();
        let indexes = h.free_indexes();
        assert_eq!(indexes.len(), free_count);
        assert_eq!(indexes.first(), Some(&0));
        assert_eq!(indexes.last(), Some(&(free_count as i32 - 1)));
        // The entry on the last payload byte is served, the next index is not.
        assert_eq!(
            h.get_old_buffer(free_count as i32 - 1, None).unwrap(),
            OldBuffer::Empty
        );
        assert_eq!(
            h.get_old_buffer(free_count as i32, None).unwrap(),
            OldBuffer::Missing
        );
        h.close().unwrap();
        cleanup(&free_path);
    }
}

#[test]
fn forward_mod_map_bits() {
    let path = temp_path("modmap");
    cleanup(&path);
    // original_count=10 keeps the map at two bytes; index 12 is out of range.
    let spec = VfSpec::new(1, 2).with_map(&[(0, 1), (5, 2), (12, 3)]);
    write_vf(&path, &spec);
    let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
    assert_eq!(h.forward_mod_map(), vec![0x21, 0xfc]);
    h.close().unwrap();
    cleanup(&path);

    // A count that is a multiple of eight has no excess high bits.
    let aligned = temp_path("modmap-aligned");
    cleanup(&aligned);
    write_vf(&aligned, &VfSpec::new(3, 4).with_original_count(16));
    let mut h = VersionHandler::open(&[aligned.clone()], 4, 2, 1).unwrap();
    assert_eq!(h.forward_mod_map(), vec![0x00, 0x00]);
    h.close().unwrap();
    cleanup(&aligned);
}

#[test]
fn corrupt_cases() {
    let original_id = 0x0a0a_0b0b_0c0c_0d0d;
    let target_id = 0x0e0e_0f0f_1010_1111;

    // Missing magic: every parameter is gone.
    let missing = temp_path("corrupt-magic");
    cleanup(&missing);
    write_vf(&missing, &VfSpec::new(original_id, target_id));
    edit(&missing, |file| file.clear_params());
    let h = VersionHandler::open(&[missing.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::CorruptFile);
    assert_eq!(h.to_string(), "Corrupt version file");
    cleanup(&missing);

    // Wrong magic value.
    let wrong = temp_path("corrupt-magic-value");
    cleanup(&wrong);
    write_vf(&wrong, &VfSpec::new(original_id, target_id));
    edit(&wrong, |file| {
        file.set_param("~VF.VersionFile", 0x1234_5678).unwrap();
    });
    let h = VersionHandler::open(&[wrong.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::CorruptFile);
    cleanup(&wrong);

    // Empty map block at the head of the chain.
    let empty_map = temp_path("corrupt-map-head");
    cleanup(&empty_map);
    let layout = write_vf(
        &empty_map,
        &VfSpec::new(original_id, target_id).with_map(&[(3, 30)]),
    );
    edit(&empty_map, |file| {
        file.put_buffer(layout.map_index, -1, true, None).unwrap();
    });
    let h = VersionHandler::open(&[empty_map.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadBufferMap);
    assert_eq!(h.to_string(), "Version file is corrupt - bad buffer map");
    cleanup(&empty_map);

    // Empty map block in the middle of a multi-block chain.
    let deep_map = temp_path("corrupt-map-chain");
    cleanup(&deep_map);
    let pairs: Vec<(i32, i32)> = (0..600).map(|index| (index, index)).collect();
    let layout = write_vf(
        &deep_map,
        &VfSpec::new(original_id, target_id)
            .with_original_count(600)
            .with_map(&pairs),
    );
    let second_map_block = layout.map_blocks[1];
    edit(&deep_map, |file| {
        file.put_buffer(second_map_block, -1, true, None).unwrap();
    });
    let h = VersionHandler::open(&[deep_map.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadBufferMap);
    cleanup(&deep_map);

    // Empty free block at the head of the chain.
    let empty_free = temp_path("corrupt-free-head");
    cleanup(&empty_free);
    let layout = write_vf(
        &empty_free,
        &VfSpec::new(original_id, target_id).with_free(&[1, 9]),
    );
    edit(&empty_free, |file| {
        file.put_buffer(layout.free_index, -1, true, None).unwrap();
    });
    let h = VersionHandler::open(&[empty_free.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadFreeList);
    assert_eq!(h.to_string(), "Version file is corrupt - bad free list");
    cleanup(&empty_free);

    // Empty free block in the middle of a multi-block chain.
    let deep_free = temp_path("corrupt-free-chain");
    cleanup(&deep_free);
    let free: Vec<i32> = (0..1200).rev().collect();
    let layout = write_vf(
        &deep_free,
        &VfSpec::new(original_id, target_id)
            .with_original_count(1200)
            .with_free(&free),
    );
    let second_free_block = layout.free_blocks[1];
    edit(&deep_free, |file| {
        file.put_buffer(second_free_block, -1, true, None).unwrap();
    });
    let h = VersionHandler::open(&[deep_free.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadFreeList);
    cleanup(&deep_free);

    // Declared free-list size is larger than the stored list.
    let free_too_large = temp_path("corrupt-free-large");
    cleanup(&free_too_large);
    write_vf(
        &free_too_large,
        &VfSpec::new(original_id, target_id).with_free(&[1, 9]),
    );
    edit(&free_too_large, |file| {
        file.set_param("~VF.FreeListSize", 3).unwrap();
    });
    let h = VersionHandler::open(&[free_too_large.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadFreeList);
    cleanup(&free_too_large);

    // Declared free-list size is smaller than the stored list.
    let free_too_small = temp_path("corrupt-free-small");
    cleanup(&free_too_small);
    write_vf(
        &free_too_small,
        &VfSpec::new(original_id, target_id).with_free(&[1, 9]),
    );
    edit(&free_too_small, |file| {
        file.set_param("~VF.FreeListSize", 1).unwrap();
    });
    let h = VersionHandler::open(&[free_too_small.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::BadFreeList);
    cleanup(&free_too_small);

    // Chain link broken: the second file names a different original id.
    let link_first = temp_path("corrupt-link-1");
    let link_second = temp_path("corrupt-link-2");
    cleanup(&link_first);
    cleanup(&link_second);
    write_vf(
        &link_first,
        &VfSpec::new(original_id, 0x2222_3333_4444_5555),
    );
    write_vf(&link_second, &VfSpec::new(0x6666_7777_8888_9999, target_id));
    let h = VersionHandler::open(&[link_first.clone(), link_second.clone()], target_id, 3, 1)
        .unwrap_err();
    assert_eq!(h, VersionError::WrongFileId);
    assert_eq!(h.to_string(), "Incorrect version file - wrong file ID");
    cleanup(&link_first);
    cleanup(&link_second);

    // The final target id does not match the buffer file the handler serves.
    let wrong_target = temp_path("corrupt-target");
    cleanup(&wrong_target);
    write_vf(
        &wrong_target,
        &VfSpec::new(original_id, 0x0aaa_bbbb_cccc_dddd),
    );
    let h = VersionHandler::open(&[wrong_target.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(h, VersionError::WrongFileId);
    cleanup(&wrong_target);
}

/// A chain that points back at itself must be rejected, not walked forever.
///
/// `VersionFile`'s writer never emits such chains and Java's
/// `readBufferMap`/`readFreeIndexList` have no bound, so this is a
/// defensive read-side limit for corrupt inputs only.
#[test]
fn cyclic_map_and_free_are_rejected() {
    let original_id = 0x0b0b_0c0c_0d0d_0e0e;
    let target_id = 0x0f0f_1010_1111_1212;

    // Map: the single map block links to itself and its one pair is
    // followed by zero entries instead of the `-1` terminator.
    let map_path = temp_path("cyclic-map");
    cleanup(&map_path);
    let layout = write_vf(
        &map_path,
        &VfSpec::new(original_id, target_id).with_map(&[(3, 30)]),
    );
    let map_head = layout.map_index;
    let map_terminator = FIRST_ENTRY_OFFSET + MAP_ENTRY_SIZE as usize;
    edit(&map_path, |file| {
        patch_chain_block(file, map_head, map_head, map_terminator);
    });
    let err = VersionHandler::open(&[map_path.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(err, VersionError::BadBufferMap);
    cleanup(&map_path);

    // Free: same self-loop. The declared size is far above the two stored
    // entries, so the size check alone would keep the walk busy for a long
    // time; the cycle has to be detected.
    let free_path = temp_path("cyclic-free");
    cleanup(&free_path);
    let layout = write_vf(
        &free_path,
        &VfSpec::new(original_id, target_id).with_free(&[1, 9]),
    );
    let free_head = layout.free_index;
    let free_terminator = FIRST_ENTRY_OFFSET + 2 * FREE_LIST_ENTRY_SIZE as usize;
    edit(&free_path, |file| {
        patch_chain_block(file, free_head, free_head, free_terminator);
        file.set_param("~VF.FreeListSize", 1_000_000).unwrap();
    });
    let err = VersionHandler::open(&[free_path.clone()], target_id, 2, 1).unwrap_err();
    assert_eq!(err, VersionError::BadFreeList);
    cleanup(&free_path);
}

/// `target_ver <= orig_ver` is a caller error, reported as `IllegalArg`
/// (Task 2 maps it to `GN_E_ILLEGAL_ARG`), never as a file problem.
#[test]
fn open_rejects_bad_version_range() {
    let path = temp_path("bad-range");
    cleanup(&path);
    write_vf(&path, &VfSpec::new(1, 2));

    // Zero-length range: `target_ver == orig_ver`.
    let err = VersionHandler::open(&[path.clone()], 2, 2, 2).unwrap_err();
    assert!(matches!(err, VersionError::IllegalArg(_)), "{err:?}");
    assert_eq!(
        err.to_string(),
        "Illegal version range: 1 version file(s) for versions 2..2"
    );

    // Reversed range: `target_ver < orig_ver`.
    let err = VersionHandler::open(&[path.clone()], 2, 1, 2).unwrap_err();
    assert!(matches!(err, VersionError::IllegalArg(_)), "{err:?}");
    assert_eq!(
        err.to_string(),
        "Illegal version range: 1 version file(s) for versions 2..1"
    );
    cleanup(&path);
}

/// The path count must be exactly `target_ver - orig_ver`.
#[test]
fn open_rejects_path_count_mismatch() {
    let path = temp_path("count-mismatch");
    cleanup(&path);
    write_vf(&path, &VfSpec::new(1, 2));

    // Too few paths for a two-version range.
    let err = VersionHandler::open(&[path.clone()], 2, 3, 1).unwrap_err();
    assert!(matches!(err, VersionError::IllegalArg(_)), "{err:?}");
    assert_eq!(
        err.to_string(),
        "Illegal version range: 1 version file(s) for versions 1..3"
    );

    // Too many paths. One of them does not exist, so `IllegalArg` also
    // proves the count check runs before any version file is opened.
    let absent = temp_path("count-mismatch-absent");
    cleanup(&absent);
    let err = VersionHandler::open(&[absent.clone(), path.clone()], 2, 2, 1).unwrap_err();
    assert!(matches!(err, VersionError::IllegalArg(_)), "{err:?}");
    assert_eq!(
        err.to_string(),
        "Illegal version range: 2 version file(s) for versions 1..2"
    );
    assert!(
        !absent.exists(),
        "no version file is opened before the check"
    );

    // No paths at all.
    let err = VersionHandler::open(&[], 2, 2, 1).unwrap_err();
    assert!(matches!(err, VersionError::IllegalArg(_)), "{err:?}");
    assert_eq!(
        err.to_string(),
        "Illegal version range: 0 version file(s) for versions 1..2"
    );
    cleanup(&path);
}

/// The Java texts are verbatim: Task 2 copies `Display` into its last-error
/// text, so these strings are a contract.
#[test]
fn error_display_strings_are_verbatim() {
    assert_eq!(
        VersionError::CorruptFile.to_string(),
        "Corrupt version file"
    );
    assert_eq!(
        VersionError::BadBufferMap.to_string(),
        "Version file is corrupt - bad buffer map"
    );
    assert_eq!(
        VersionError::BadFreeList.to_string(),
        "Version file is corrupt - bad free list"
    );
    assert_eq!(
        VersionError::WrongFileId.to_string(),
        "Incorrect version file - wrong file ID"
    );
    assert_eq!(VersionError::Closed.to_string(), "Version file is closed");
    let missing = PathBuf::from("no-such-dir").join("x.ver.1.gbf");
    assert_eq!(
        VersionError::FileNotFound(missing.clone()).to_string(),
        missing.display().to_string()
    );
}

#[test]
fn lifecycle() {
    let path = temp_path("lifecycle");
    cleanup(&path);
    write_vf(&path, &VfSpec::new(1, 2).with_map(&[(3, 30)]));

    let mut h = VersionHandler::open(&[path.clone()], 2, 2, 1).unwrap();
    assert_eq!(
        h.get_old_buffer(3, None).unwrap(),
        OldBuffer::Found { id: 30, size: 1024 }
    );
    h.close().unwrap();
    let err = h.get_old_buffer(3, None).unwrap_err();
    assert_eq!(err, VersionError::Closed);
    assert_eq!(err.to_string(), "Version file is closed");
    assert_eq!(h.get_old_buffer(1, None), Err(VersionError::Closed));
    h.close().unwrap(); // idempotent
    cleanup(&path);
}

#[test]
fn missing_path() {
    let path = temp_path("missing");
    cleanup(&path);
    let err = VersionHandler::open(&[path.clone()], 7, 2, 1).unwrap_err();
    assert_eq!(err, VersionError::FileNotFound(path.clone()));
    assert_eq!(err.to_string(), path.display().to_string());
    assert!(!path.exists());
}
