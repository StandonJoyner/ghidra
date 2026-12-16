use super::*;
use crate::db::gbf;
use std::fs::OpenOptions;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

fn path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "ghidra-native-recovery-{}-{}-{}.grf",
        tag,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

fn create(tag: &str, size: i32) -> (std::path::PathBuf, RecoveryFile) {
    let path = path(tag);
    let file = RecoveryFile::create(&path, 0x1122_3344_5566_7788, 100, size, Vec::new())
        .expect("create recovery");
    (path, file)
}

fn snapshot(tag: &str, size: i32) -> std::path::PathBuf {
    let (path, mut file) = create(tag, size);
    file.close().expect("close recovery");
    path
}

fn header(path: &Path) -> gbf::Header {
    let bytes = std::fs::read(path).unwrap();
    let size = i32::from_be_bytes(bytes[20..24].try_into().unwrap()) as usize;
    gbf::decode_header(&bytes[..size], bytes.len() as u64).unwrap()
}

fn block(path: &Path, index: i32) -> Vec<u8> {
    stored_block(path, index)[5..].to_vec()
}

fn stored_block(path: &Path, index: i32) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let size = header(path).block_size as usize;
    let start = (index as usize + 1) * size;
    bytes[start..start + size].to_vec()
}

fn stored_data(path: &Path) -> Vec<u8> {
    let bytes = std::fs::read(path).unwrap();
    let header_size = i32::from_be_bytes(bytes[20..24].try_into().unwrap()) as usize;
    bytes[header_size..].to_vec()
}

fn patch_bytes(path: &Path, offset: usize, bytes: &[u8]) {
    let mut contents = std::fs::read(path).unwrap();
    contents[offset..offset + bytes.len()].copy_from_slice(bytes);
    let mut writer = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)
        .unwrap();
    writer.write_all(&contents).unwrap();
    writer.sync_all().unwrap();
}

fn patch_block(path: &Path, index: i32, offset: usize, bytes: &[u8]) {
    let start = (index as u64 + 1) * header(path).block_size as u64 + 5 + offset as u64;
    patch_bytes(path, start as usize, bytes);
}

fn patch_stored_block(path: &Path, index: i32, bytes: &[u8]) {
    let start = (index as usize + 1) * header(path).block_size as usize;
    patch_bytes(path, start, bytes);
}

fn patch_prefix(path: &Path, index: i32, prefix: gbf::BlockPrefix) {
    let start = (index as u64 + 1) * header(path).block_size as u64;
    patch_bytes(path, start as usize, &gbf::encode_block_prefix(&prefix));
}

fn restore_header(path: &Path, head: &gbf::Header) {
    let encoded = gbf::encode_header(head).unwrap();
    patch_bytes(path, 0, &encoded);
}

fn patch_header(path: &Path, edit: impl FnOnce(&mut gbf::Header)) {
    let mut head = header(path);
    edit(&mut head);
    restore_header(path, &head);
}

fn put(file: &mut RecoveryFile, id: i32, byte: u8) {
    file.put_buffer(id, &vec![byte; file.file.buffer_size()])
        .expect("put recovery buffer");
}

fn after_failed_final_publication(tag: &str) -> (std::path::PathBuf, RecoveryFile, Vec<u8>) {
    let (path, mut file) = create(tag, 1019);
    put(&mut file, 7, 1);
    file.close().unwrap();
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    put(&mut write, 7, 2); // successful invalidation is sync call 1
    write.file.fail_sync_at(3); // pre-valid metadata sync is call 2
    let error = write
        .close()
        .expect_err("final sync failure must propagate");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(header(&path).param(VALID_KEY), Some(VALID));
    assert!(!write.valid);
    assert!(write.modified);
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());
    let data = stored_data(&path);
    (path, write, data)
}

#[test]
fn create_writes_exact_internal_parameters_and_invalid_flag() {
    let (path, file) = create("params", 1019);
    drop(file);
    let head = header(&path);
    assert_eq!(head.header_format_version, 1);
    assert_eq!(head.param(MAGIC_KEY), Some(0x38DE7654));
    assert_eq!(head.param(VALID_KEY), Some(0));
    assert_eq!(head.param(SRC_HI), Some(0x11223344));
    assert_eq!(head.param(SRC_LOW), Some(1432778632));
    assert_eq!(head.param(COUNT_KEY), Some(100));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn created_parameter_history_matches_java_insertion_sequence_and_reopen() {
    let (path, mut file) = create("java-insertion-history", 1019);
    assert_eq!(
        file.parameter_names().unwrap(),
        [MAGIC_KEY, VALID_KEY, SRC_HI, SRC_LOW]
    );
    file.set_user_parameter(" 6", 6).unwrap();
    file.close().unwrap();
    let expected = [
        MAGIC_KEY,
        VALID_KEY,
        SRC_HI,
        SRC_LOW,
        " 6",
        MAP_KEY,
        FREE_KEY,
        FREE_SIZE_KEY,
        COUNT_KEY,
        TIME_HI,
        TIME_LOW,
    ];
    let head = header(&path);
    let disk_order = head
        .params
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    for name in expected {
        assert!(disk_order.contains(&name), "missing persisted key {name}");
    }
    assert_eq!(file.parameter_insertion_order, expected);
    drop(file);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(read.parameter_names().unwrap(), disk_order);
    assert_eq!(read.get_user_parameter(COUNT_KEY).unwrap(), Some(100));
    read.close().unwrap();
    drop(read);
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    assert_eq!(write.parameter_names().unwrap(), disk_order);
    write.close().unwrap();
    assert_eq!(
        header(&path)
            .params
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        disk_order
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn new_map_node_leaves_terminator_physical_word_zero() {
    let (path, mut file) = create("map-terminator-zero", 1019);
    put(&mut file, 7, 1);
    file.close().unwrap();
    let map = header(&path).param(MAP_KEY).unwrap();
    let node = block(&path, map);
    assert_eq!(read_i32(&node, 4).unwrap(), 7);
    assert_eq!(read_i32(&node, 8).unwrap(), 0);
    assert_eq!(read_i32(&node, 12).unwrap(), -1);
    assert_eq!(
        read_i32(&node, 16).unwrap(),
        0,
        "Java writes only the terminator source word"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn reused_map_node_preserves_terminator_physical_word() {
    let (path, mut file) = create("map-terminator-stale", 1019);
    put(&mut file, 0, 1);
    put(&mut file, 1, 2);
    file.close().unwrap();
    let map = header(&path).param(MAP_KEY).unwrap();
    assert_eq!(read_i32(&block(&path, map), 16).unwrap(), 1);

    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    write.remove_buffer(1).unwrap();
    write.close().unwrap();
    let node = block(&path, map);
    assert_eq!(read_i32(&node, 12).unwrap(), -1);
    assert_eq!(
        read_i32(&node, 16).unwrap(),
        1,
        "the old physical word is stale tail, not a terminator field"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn put_update_remove_reopen_and_lifo_reuse_preserve_source_ids() {
    let (path, mut file) = create("roundtrip", 1019);
    put(&mut file, 9, 1);
    put(&mut file, 4, 2);
    put(&mut file, 9, 3);
    file.remove_buffer(4).unwrap();
    put(&mut file, 7, 4);
    file.set_index_count(101).unwrap();
    file.close().unwrap();
    drop(file);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert!(read.is_valid_for(0x1122_3344_5566_7788));
    assert_eq!(read.index_count(), 101);
    assert_eq!(read.get_buffer(4, &mut [0; 1019]).unwrap(), None);
    for (id, byte) in [(9, 3), (7, 4)] {
        let mut data = [0; 1019];
        assert_eq!(read.get_buffer(id, &mut data).unwrap(), Some(id));
        assert_eq!(data, [byte; 1019]);
    }
    read.close().unwrap();
    drop(read);
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    assert!(write.file.get_free_indexes().is_empty());
    write.remove_buffer(9).unwrap();
    put(&mut write, 12, 5);
    assert_eq!(write.map.get(12), Some(0));
    write.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalidation_sync_failure_stops_first_in_place_mutation() {
    let (path, mut file) = create("invalidate-sync-failure", 1019);
    put(&mut file, 7, 1);
    file.close().unwrap();
    let original = block(&path, 0);
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    write.file.fail_sync_at(1);
    let error = write
        .put_buffer(7, &vec![2; write.file.buffer_size()])
        .expect_err("invalidation failure must stop the mutation");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(header(&path).param(VALID_KEY), Some(0));
    assert_eq!(block(&path, 0), original, "buffer data must be unchanged");
    assert!(
        !write.modified,
        "failed mutation must not mark the object modified"
    );
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn invalidate_snapshot_truncates_and_durably_clears_valid() {
    let path = snapshot("invalidate-snapshot", 512);
    assert!(RecoveryFile::open_read(&path)
        .unwrap()
        .is_valid_for(0x1122_3344_5566_7788));
    RecoveryFile::invalidate_snapshot(&path, 0x1122_3344_5566_7788, 7, 512, Vec::new())
        .expect("invalidate snapshot");
    let invalid = RecoveryFile::open_read(&path).expect("open invalid snapshot");
    assert!(!invalid.is_valid_for(0x1122_3344_5566_7788));
    assert_eq!(invalid.index_count(), 7);
}

#[test]
fn invalidate_snapshot_baseline_sync_failure_prevents_chain_publication() {
    let path = snapshot("invalidate-baseline-sync-failure", 512);
    assert!(RecoveryFile::open_read(&path)
        .unwrap()
        .is_valid_for(0x1122_3344_5566_7788));
    crate::db::bfile::fail_next_sync();
    let error =
        RecoveryFile::invalidate_snapshot(&path, 0x1122_3344_5566_7788, 7, 512, Vec::new())
            .expect_err("invalid baseline sync failure must propagate");
    assert_eq!(error, GbfError::io("injected sync failure"));
    let head = header(&path);
    assert_eq!(head.param(VALID_KEY), Some(0));
    assert_eq!(head.param(MAP_KEY), None, "map chain must not be published");
    assert_eq!(
        head.param(FREE_KEY),
        None,
        "free chain must not be published"
    );
    assert!(
        stored_data(&path).is_empty(),
        "no chain blocks may be written"
    );
    assert!(
        RecoveryFile::open_read(&path).is_err(),
        "an incomplete invalid baseline must not be selectable"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn close_pre_valid_sync_failure_leaves_snapshot_invalid_and_open() {
    let (path, mut file) = create("close-pre-valid-sync-failure", 1019);
    put(&mut file, 7, 1);
    file.close().unwrap();
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    put(&mut write, 7, 2); // successful invalidation is sync call 1
    write.file.fail_sync_at(2);
    let error = write
        .close()
        .expect_err("pre-valid sync failure must propagate");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(header(&path).param(VALID_KEY), Some(0));
    assert!(!write.is_valid_for(0x1122_3344_5566_7788));
    assert!(!write.valid);
    assert!(write.modified);
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn close_final_sync_failure_does_not_claim_valid_or_closed() {
    let (path, mut file) = create("close-final-sync-failure", 1019);
    put(&mut file, 7, 1);
    file.close().unwrap();
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    put(&mut write, 7, 2); // successful invalidation is sync call 1
    write.file.fail_sync_at(3); // pre-valid metadata sync is call 2
    let error = write
        .close()
        .expect_err("final sync failure must propagate");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(
        header(&path).param(VALID_KEY),
        Some(VALID),
        "the final header write reaches disk before its sync fails"
    );
    assert!(!write.is_valid_for(0x1122_3344_5566_7788));
    assert!(!write.valid);
    assert!(write.modified);
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn put_buffer_after_final_sync_failure_reinvalidates_before_mutating() {
    let (path, mut write, original_data) =
        after_failed_final_publication("put-after-final-sync-failure");
    let original_keys = write.map.keys();
    let original_physical = write.map.get(7);
    let original_indexes = write.indexes.free_indexes();
    write.file.fail_sync_at(4); // re-invalidation must be the next sync

    let error = write
        .put_buffer(7, &vec![3; write.file.buffer_size()])
        .expect_err("failed re-invalidation must stop the mutation");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(header(&path).param(VALID_KEY), Some(0));
    assert!(
        stored_data(&path) == original_data,
        "buffer, map, free, and physical-free data must be unchanged"
    );
    assert_eq!(write.map.keys(), original_keys);
    assert_eq!(write.map.get(7), original_physical);
    assert_eq!(write.indexes.free_indexes(), original_indexes);
    assert!(!write.valid);
    assert!(write.modified);
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());

    // The one-shot failure is past. Retrying must durably re-invalidate before
    // changing the buffer, and the updated snapshot must still publish.
    write
        .put_buffer(7, &vec![3; write.file.buffer_size()])
        .unwrap();
    assert_eq!(header(&path).param(VALID_KEY), Some(0));
    assert_eq!(block(&path, 0), vec![3; 1019]);
    write.close().unwrap();
    assert!(write.valid);
    assert!(write.closed);
    assert_eq!(header(&path).param(VALID_KEY), Some(VALID));
    drop(write);

    let mut read = RecoveryFile::open_read(&path).unwrap();
    let mut data = [0; 1019];
    assert_eq!(read.get_buffer(7, &mut data).unwrap(), Some(7));
    assert_eq!(data, [3; 1019]);
    read.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn close_retry_after_final_sync_failure_reinvalidates_before_saving_chains() {
    let (path, mut write, _) =
        after_failed_final_publication("close-retry-after-final-sync-failure");
    // Make a premature save_chain observable: it would restore this map
    // source id before the pre-valid sync if re-invalidation were skipped.
    let map = header(&path).param(MAP_KEY).unwrap();
    patch_block(&path, map, 4, &99i32.to_be_bytes());
    let original_data = stored_data(&path);
    write.file.fail_sync_at(4); // re-invalidation must precede save_chain

    let error = write
        .close()
        .expect_err("failed re-invalidation must stop the close retry");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert_eq!(header(&path).param(VALID_KEY), Some(0));
    assert_eq!(read_i32(&block(&path, map), 4).unwrap(), 99);
    assert!(
        stored_data(&path) == original_data,
        "close retry must not rewrite buffer, map, free, or physical-free data"
    );
    assert!(!write.valid);
    assert!(write.modified);
    assert!(!write.closed);
    assert!(!write.file.is_closed_for_test());

    // The one-shot failure is past. A successful retry must re-invalidate,
    // repair the pending chain, and publish the complete snapshot.
    write.close().unwrap();
    assert!(write.valid);
    assert!(write.closed);
    assert_eq!(header(&path).param(VALID_KEY), Some(VALID));
    drop(write);

    let mut read = RecoveryFile::open_read(&path).unwrap();
    let mut data = [0; 1019];
    assert_eq!(read.get_buffer(7, &mut data).unwrap(), Some(7));
    assert_eq!(data, [2; 1019]);
    read.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn map_and_free_chains_grow_reuse_next_and_keep_stale_tails() {
    let path = path("chains");
    let mut file =
        RecoveryFile::create(&path, 0x1122_3344_5566_7788, 400, 507, Vec::new()).unwrap();
    for id in 0..130 {
        put(&mut file, id, id as u8);
    }
    file.set_free_index_list(&(130..270).collect::<Vec<_>>())
        .unwrap();
    file.close().unwrap();
    let head = header(&path);
    assert_eq!(head.param(MAP_KEY), Some(130));
    assert_eq!(head.param(FREE_KEY), Some(133));
    assert_eq!(read_i32(&block(&path, 130), 0).unwrap(), 131);
    assert_eq!(read_i32(&block(&path, 131), 0).unwrap(), 132);
    assert_eq!(read_i32(&block(&path, 132), 0).unwrap(), -1);
    assert_eq!(&block(&path, 131)[504..], &[0; 3]);
    assert_eq!(read_i32(&block(&path, 133), 0).unwrap(), 134);

    // Establish an existing physical-free node so shrinking must retain it
    // while extending the chain with newly removed map buffers.
    let mut prepare =
        RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    prepare.remove_buffer(129).unwrap();
    prepare.close().unwrap();
    drop(prepare);
    let before_header = header(&path);
    assert_eq!(before_header.first_free_index, 129);
    let original_nodes: Vec<(i32, Vec<u8>)> = [130, 131, 132, 133, 134]
        .into_iter()
        .map(|index| (index, stored_block(&path, index)))
        .collect();
    let original_physical_free = stored_block(&path, 129);

    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    write.set_free_index_list(&[269, 268]).unwrap();
    for id in (0..129).rev() {
        if id > 5 {
            write.remove_buffer(id).unwrap();
        }
    }
    write.close().unwrap();
    for (index, before) in original_nodes {
        let after = stored_block(&path, index);
        match index {
            130 => {
                assert_eq!(read_i32(&after[5..], 0).unwrap(), 131);
                assert_eq!(&before[65..], &after[65..], "stale map tail must survive");
            }
            133 => {
                assert_eq!(read_i32(&after[5..], 0).unwrap(), 134);
                assert_eq!(&before[21..], &after[21..], "stale free tail must survive");
            }
            _ => assert_eq!(
                after, before,
                "downstream old node {index} must be retained"
            ),
        }
    }

    let after_header = header(&path);
    assert_eq!(
        after_header.first_free_index,
        before_header.first_free_index
    );
    let physical_free = stored_block(&path, 129);
    assert_eq!(physical_free[0], gbf::EMPTY_BUFFER);
    assert_eq!(read_i32(&physical_free, 1).unwrap(), 128);
    assert_eq!(
        physical_free[5..],
        original_physical_free[5..],
        "physical-free payload must not be cleared"
    );
    let mut reopened = BufferFile::open(&path, true).unwrap();
    assert_eq!(reopened.get_free_indexes(), (6..=129).collect::<Vec<_>>());
    reopened.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn free_array_order_controls_lifo_physical_allocation() {
    let (path, mut file) = create("lifo", 1019);
    for id in 0..6 {
        put(&mut file, id, id as u8);
    }
    file.close().unwrap();
    drop(file);
    let mut write = RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new()).unwrap();
    for id in 0..6 {
        assert_eq!(write.map.get(id), Some(id));
    }
    write.set_free_index_list(&[4, 2, 3, 1, 0]).unwrap();
    assert_eq!(write.indexes.free_indexes(), [4, 2, 3, 1, 0]);
    put(&mut write, 90, 9);
    put(&mut write, 91, 8);
    assert_eq!(write.map.get(90), Some(0));
    assert_eq!(write.map.get(91), Some(1));
    write.close().unwrap();
    drop(write);

    let head = header(&path);
    let free = head.param(FREE_KEY).unwrap();
    assert_eq!(head.param(FREE_SIZE_KEY), Some(5));
    let node = block(&path, free);
    assert_eq!(
        (4..24)
            .step_by(4)
            .map(|offset| read_i32(&node, offset).unwrap())
            .collect::<Vec<_>>(),
        [0, 1, 2, 3, 4],
        "source free entries must be persisted in ascending order"
    );
    assert_eq!(read_i32(&node, 24).unwrap(), -1);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(read.free_indexes, [0, 1, 2, 3, 4]);
    read.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn timestamp_is_persisted_and_bounded_by_close() {
    let (path, mut file) = create("timestamp", 1019);
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    file.close().unwrap();
    let after = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let stamp = file.timestamp();
    assert!((before..=after).contains(&stamp));
    drop(file);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(read.timestamp(), stamp);
    read.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn valid_and_source_checks_reject_mismatched_or_invalid_snapshots() {
    let path = snapshot("valid", 1019);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert!(!read.is_valid_for(1));
    read.close().unwrap();
    assert_eq!(
        RecoveryFile::open_write(&path, 1, Vec::new())
            .unwrap_err()
            .message(),
        "Recovery file not associated with source file"
    );
    patch_header(&path, |head| {
        head.params.retain(|(name, _)| name != VALID_KEY)
    });
    assert_eq!(
        RecoveryFile::open_read(&path).unwrap_err().message(),
        "Corrupt recovery file"
    );
    // Recreate a valid snapshot, then invalidate its publication flag.
    std::fs::remove_file(path).unwrap();
    let path = snapshot("invalid", 1019);
    patch_header(&path, |head| {
        if let Some((_, value)) = head.params.iter_mut().find(|(name, _)| name == VALID_KEY) {
            *value = 0;
        }
    });
    assert!(!RecoveryFile::open_read(&path)
        .unwrap()
        .is_valid_for(0x1122_3344_5566_7788));
    assert_eq!(
        RecoveryFile::open_write(&path, 0x1122_3344_5566_7788, Vec::new())
            .unwrap_err()
            .message(),
        "Can not update invalid recovery file"
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn every_required_parameter_is_checked_and_magic_has_java_error() {
    for key in [
        MAGIC_KEY,
        SRC_HI,
        SRC_LOW,
        COUNT_KEY,
        MAP_KEY,
        FREE_KEY,
        FREE_SIZE_KEY,
    ] {
        let path = snapshot("missing", 1019);
        patch_header(&path, |head| head.params.retain(|(name, _)| name != key));
        let error = RecoveryFile::open_read(&path).unwrap_err();
        assert_eq!(error.message(), "Corrupt recovery file");
        std::fs::remove_file(path).unwrap();
    }
}

#[test]
fn corrupt_map_duplicate_negative_out_of_range_and_cycle_are_rejected() {
    let path = path("bad-map");
    let mut write =
        RecoveryFile::create(&path, 0x1122_3344_5566_7788, 400, 507, Vec::new()).unwrap();
    for id in 0..130 {
        put(&mut write, id, id as u8);
    }
    write.close().unwrap();
    let map = header(&path).param(MAP_KEY).unwrap();
    assert_eq!(read_i32(&block(&path, map), 4).unwrap(), 0);
    assert_eq!(read_i32(&block(&path, map), 12).unwrap(), 1);
    let original = block(&path, map);
    for (offset, bytes) in [
        (12, 0i32.to_be_bytes().as_slice()),
        (8, (-1i32).to_be_bytes().as_slice()),
        (16, 0i32.to_be_bytes().as_slice()),
        (8, 999i32.to_be_bytes().as_slice()),
        (4, (-2i32).to_be_bytes().as_slice()),
        (0, map.to_be_bytes().as_slice()),
        (0, 999i32.to_be_bytes().as_slice()),
        (0, (-2i32).to_be_bytes().as_slice()),
    ] {
        patch_block(&path, map, 0, &original);
        patch_block(&path, map, offset, bytes);
        assert_eq!(
            read_i32(&block(&path, map), offset).unwrap(),
            i32::from_be_bytes(bytes.try_into().unwrap())
        );
        let mut direct = BufferFile::open(&path, true).unwrap();
        let mut payload = vec![0; direct.buffer_size()];
        direct.get_buffer(map, &mut payload).unwrap();
        assert_eq!(
            read_i32(&payload, offset).unwrap(),
            i32::from_be_bytes(bytes.try_into().unwrap()),
            "BufferFile must read patched node"
        );
        drop(direct);
        let before_open = std::fs::read(&path).unwrap();
        let before_offset =
            (map as u64 + 1) * header(&path).block_size as u64 + 5 + offset as u64;
        assert_eq!(
            i32::from_be_bytes(
                before_open[before_offset as usize..before_offset as usize + 4]
                    .try_into()
                    .unwrap()
            ),
            i32::from_be_bytes(bytes.try_into().unwrap()),
            "patch must persist before recovery open"
        );
        match RecoveryFile::open_read(&path) {
            Err(error) => assert_eq!(error.message(), BAD_MAP),
            Ok(_) => {
                assert_eq!(
                    std::fs::read(&path).unwrap(),
                    before_open,
                    "opening must not rewrite the snapshot"
                );
                panic!("corruption at offset {offset} was accepted")
            }
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn corrupt_free_cases_are_independent_and_cover_bounds_empty_and_size() {
    #[derive(Debug, Clone, Copy)]
    enum Corruption {
        BadHeadNegative,
        BadHeadOutOfRange,
        BadNextNegative,
        BadNextOutOfRange,
        CyclicNext,
        EmptyNode,
        SizeTooSmall,
        SizeTooLarge,
    }

    let path = path("bad-free");
    let mut write =
        RecoveryFile::create(&path, 0x1122_3344_5566_7788, 200, 507, Vec::new()).unwrap();
    write
        .set_free_index_list(&(0..130).collect::<Vec<_>>())
        .unwrap();
    write.close().unwrap();
    let original_header = header(&path);
    let free = original_header.param(FREE_KEY).unwrap();
    let original_node = stored_block(&path, free);
    assert_eq!(read_i32(&original_node[5..], 0).unwrap(), free + 1);

    for corruption in [
        Corruption::BadHeadNegative,
        Corruption::BadHeadOutOfRange,
        Corruption::BadNextNegative,
        Corruption::BadNextOutOfRange,
        Corruption::CyclicNext,
        Corruption::EmptyNode,
        Corruption::SizeTooSmall,
        Corruption::SizeTooLarge,
    ] {
        patch_stored_block(&path, free, &original_node);
        restore_header(&path, &original_header);
        match corruption {
            Corruption::BadHeadNegative => patch_header(&path, |head| {
                if let Some((_, value)) =
                    head.params.iter_mut().find(|(name, _)| name == FREE_KEY)
                {
                    *value = -2;
                }
            }),
            Corruption::BadHeadOutOfRange => patch_header(&path, |head| {
                if let Some((_, value)) =
                    head.params.iter_mut().find(|(name, _)| name == FREE_KEY)
                {
                    *value = 999;
                }
            }),
            Corruption::BadNextNegative => {
                patch_block(&path, free, 0, &(-2i32).to_be_bytes());
            }
            Corruption::BadNextOutOfRange => {
                patch_block(&path, free, 0, &999i32.to_be_bytes());
            }
            Corruption::CyclicNext => patch_block(&path, free, 0, &free.to_be_bytes()),
            Corruption::EmptyNode => patch_prefix(
                &path,
                free,
                gbf::BlockPrefix {
                    flags: gbf::EMPTY_BUFFER,
                    id: -1,
                },
            ),
            Corruption::SizeTooSmall => patch_header(&path, |head| {
                if let Some((_, value)) = head
                    .params
                    .iter_mut()
                    .find(|(name, _)| name == FREE_SIZE_KEY)
                {
                    *value = 129;
                }
            }),
            Corruption::SizeTooLarge => patch_header(&path, |head| {
                if let Some((_, value)) = head
                    .params
                    .iter_mut()
                    .find(|(name, _)| name == FREE_SIZE_KEY)
                {
                    *value = 131;
                }
            }),
        }
        assert_eq!(
            RecoveryFile::open_read(&path).unwrap_err().message(),
            BAD_FREE,
            "independent corruption case: {corruption:?}"
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn java_free_list_entry_semantics_are_preserved() {
    let path = path("java-free-entries");
    let mut write =
        RecoveryFile::create(&path, 0x1122_3344_5566_7788, 200, 507, Vec::new()).unwrap();
    write.set_free_index_list(&[0, 0, 1]).unwrap();
    write.close().unwrap();
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(read.free_indexes, [0, 0, 1]);
    read.close().unwrap();

    let free = header(&path).param(FREE_KEY).unwrap();
    let original = block(&path, free);
    for (value, size, expected) in [(-2i32, 0, Vec::new()), (999, 1, vec![999])] {
        patch_block(&path, free, 0, &original);
        patch_block(&path, free, 4, &value.to_be_bytes());
        patch_block(&path, free, 8, &(-1i32).to_be_bytes());
        patch_header(&path, |head| {
            if let Some((_, stored)) = head
                .params
                .iter_mut()
                .find(|(name, _)| name == FREE_SIZE_KEY)
            {
                *stored = size;
            }
        });
        assert_eq!(
            RecoveryFile::open_read(&path).unwrap().free_indexes,
            expected
        );
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn user_parameters_filter_reserved_keys_and_clear_preserves_them() {
    let (path, mut file) = create("user", 1019);
    file.set_user_parameter("zeta", 7).unwrap();
    file.set_user_parameter("", 8).unwrap();
    file.set_user_parameter("alpha", 9).unwrap();
    file.set_parameter_order(vec!["alpha".into(), "zeta".into(), "".into()]);
    assert_eq!(file.user_parameter_names().unwrap(), ["alpha", "zeta", ""]);
    assert_eq!(file.get_user_parameter("").unwrap(), Some(8));
    file.set_user_parameter(MAGIC_KEY, 0).unwrap();
    assert_eq!(file.get_user_parameter(MAGIC_KEY).unwrap(), Some(0));
    file.set_user_parameter(MAGIC_KEY, MAGIC).unwrap();
    file.clear_user_parameters().unwrap();
    assert!(file.user_parameter_names().unwrap().is_empty());
    assert_eq!(file.get_user_parameter(MAGIC_KEY).unwrap(), Some(MAGIC));
    file.close().unwrap();
    assert_eq!(header(&path).param(VALID_KEY), Some(VALID));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn explicit_parameter_order_controls_disk_layout_and_survives_reopen() {
    let (path, mut file) = create("param-order", 1019);
    file.set_user_parameter("zeta", 7).unwrap();
    file.set_user_parameter("alpha", 9).unwrap();
    file.set_user_parameter("", 8).unwrap();
    file.set_parameter_order(vec!["alpha".into(), "zeta".into(), "".into()]);
    file.close().unwrap();
    let head = header(&path);
    assert_eq!(
        head.params[..3]
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["alpha", "zeta", ""]
    );
    drop(file);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(read.user_parameter_names().unwrap(), ["alpha", "zeta", ""]);
    assert_eq!(read.get_user_parameter("").unwrap(), Some(8));
    read.close().unwrap();
    std::fs::remove_file(path).unwrap();
}

#[test]
fn closed_and_read_only_errors_use_java_messages() {
    let path = snapshot("errors", 1019);
    let mut read = RecoveryFile::open_read(&path).unwrap();
    assert_eq!(
        read.put_buffer(1, &[0; 1019]).unwrap_err().message(),
        READ_ONLY
    );
    assert_eq!(read.remove_buffer(1).unwrap_err().message(), READ_ONLY);
    read.close().unwrap();
    assert_eq!(read.remove_buffer(1).unwrap_err().message(), CLOSED);
    std::fs::remove_file(path).unwrap();

    let (path, mut write) = create("closed", 1019);
    write.close().unwrap();
    assert_eq!(
        write.get_buffer(1, &mut [0; 1019]).unwrap_err().message(),
        CLOSED
    );
    assert_eq!(write.user_parameter_names().unwrap_err().message(), CLOSED);
    std::fs::remove_file(path).unwrap();
}

fn candidate(tag: &str, timestamp: i64, valid_for_source: bool) -> SnapshotCandidate {
    SnapshotCandidate {
        path: PathBuf::from(tag),
        valid_for_source,
        timestamp,
    }
}

#[test]
fn selection_matches_recovery_mgr_rules() {
    let a = candidate("a", 100, true);
    let b = candidate("b", 200, true);
    assert_eq!(select_snapshot(None, None), Selection::None);
    assert_eq!(select_snapshot(Some(&a), None), Selection::A);
    assert_eq!(select_snapshot(None, Some(&b)), Selection::B);
    assert_eq!(select_snapshot(Some(&a), Some(&b)), Selection::B);
    assert_eq!(select_snapshot(Some(&b), Some(&a)), Selection::A);
    let same = candidate("b2", 100, true);
    assert_eq!(
        select_snapshot(Some(&a), Some(&same)),
        Selection::AmbiguousEqualTimestamp
    );
}

#[test]
fn selection_ignores_candidates_for_another_source() {
    let a = candidate("a", 100, false);
    let b = candidate("b", 200, true);
    assert_eq!(select_snapshot(Some(&a), None), Selection::None);
    assert_eq!(select_snapshot(Some(&a), Some(&b)), Selection::B);
    assert_eq!(
        select_snapshot(Some(&a), Some(&candidate("b2", 100, false))),
        Selection::None
    );
}

#[test]
fn probe_reads_embedded_timestamp_and_swallows_failures() {
    let snapshot_path = snapshot("probe", 1019);
    let probed =
        probe_candidate(&snapshot_path, 0x1122_3344_5566_7788).expect("valid snapshot");
    assert!(probed.valid_for_source);
    assert_eq!(probed.path, snapshot_path);
    let read = RecoveryFile::open_read(&snapshot_path).unwrap();
    assert_eq!(probed.timestamp, read.timestamp());
    drop(read);
    let wrong_source = probe_candidate(&snapshot_path, 0x1).expect("file still parses");
    assert!(!wrong_source.valid_for_source);
    std::fs::remove_file(&snapshot_path).unwrap();
    assert!(probe_candidate(&snapshot_path, 0x1122_3344_5566_7788).is_none());

    let junk = path("probe-junk");
    std::fs::write(&junk, b"junk").unwrap();
    assert!(probe_candidate(&junk, 0x1122_3344_5566_7788).is_none());
    std::fs::remove_file(junk).unwrap();
}
