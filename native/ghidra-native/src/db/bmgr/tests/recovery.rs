use super::*;

/* -------------------------------------------------------------- *
 * L1 B2 controlled recovery application
 * -------------------------------------------------------------- */

fn recovery_path(tag: &str) -> std::path::PathBuf {
std::env::temp_dir().join(format!(
    "gn_bmgr_recovery_{}_{}_{}.grf",
    tag,
    std::process::id(),
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
))
}

fn recovery_snapshot(tag: &str) -> std::path::PathBuf {
use crate::db::recovery::RecoveryFile;

let path = recovery_path(tag);
let mut file = RecoveryFile::create(&path, 77, 6, 1019, Vec::new()).unwrap();
file.put_buffer(5, &vec![0x55; 1019]).unwrap();
file.put_buffer(1, &vec![0x11; 1019]).unwrap();
file.set_free_index_list(&[0, 3]).unwrap();
file.close().unwrap();
path
}

fn stored_buffer(bm: &Bm, id: i32) -> &[u8] {
let node = bm.get_cached_buffer_node(id).unwrap().unwrap();
bm.nodes[node].buffer.as_deref().unwrap()
}

#[test]
fn recovery_restores_indexes_free_list_buffers_and_snapshot_flag() {
use crate::db::recovery::RecoveryFile;

let path = recovery_snapshot("success");
let mut bm = open(10);
bm.modified_since_snapshot = true;
let mut recovery = RecoveryFile::open_read(&path).unwrap();
recovery.apply_to_bm(&mut bm, &|| false).unwrap();

assert_eq!(bm.index_provider.index_count(), 6);
assert_eq!(bm.get_free_indexes(), [0, 3]);
assert_eq!(bm.allocated_count(), 4);
assert!(bm.at_checkpoint());
assert!(!bm.is_changed());
assert!(!bm.modified_since_snapshot());
assert!(!bm.is_corrupted());
let node1 = bm.get_cached_buffer_node(1).unwrap().unwrap();
let node5 = bm.get_cached_buffer_node(5).unwrap().unwrap();
assert_eq!(
    bm.nodes[node1].disk_cache_index, 0,
    "source id 1 installs first"
);
assert_eq!(
    bm.nodes[node5].disk_cache_index, 1,
    "source id 5 installs second"
);
for (id, byte) in [(1, 0x11), (5, 0x55)] {
    let data = bm.get_buffer(id).unwrap();
    assert_eq!(data, vec![byte; 1019]);
    bm.release_buffer(id, &data, false, false).unwrap();
}
bm.dispose();
fs::remove_file(path).unwrap();
}

#[test]
fn recovery_setters_restore_layout_and_reset_snapshot_flag() {
let mut bm = open(10);
bm.set_index_count(6).unwrap();
bm.set_free_index_list(&[0, 3]).unwrap();
bm.modified_since_snapshot = true;
bm.reset_modified_since_snapshot().unwrap();
assert_eq!(bm.index_provider.index_count(), 6);
assert_eq!(bm.get_free_indexes(), [0, 3]);
assert!(!bm.modified_since_snapshot());
assert_eq!(bm.allocated_count(), 4);
bm.dispose();
}

#[test]
fn recovery_checkpoints_an_open_target_checkpoint() {
let mut bm = open(10);
bm.start_checkpoint();
bm.modified_since_snapshot = true;
assert!(!bm.at_checkpoint());
bm.apply_recovery(1, &[], vec![(0, vec![0x44; 1019])], &|| false)
    .unwrap();
assert!(bm.at_checkpoint());
assert!(!bm.modified_since_snapshot());
assert_eq!(bm.get_buffer(0).unwrap(), vec![0x44; 1019]);
bm.release_buffer(0, &vec![0x44; 1019], false, false)
    .unwrap();
bm.dispose();
}

#[test]
fn recovery_rejects_size_mismatch_before_changing_target() {
use crate::db::recovery::RecoveryFile;

let path = recovery_path("size");
let mut file = RecoveryFile::create(&path, 77, 6, 1018, Vec::new()).unwrap();
file.put_buffer(1, &vec![0x11; 1018]).unwrap();
file.close().unwrap();
let mut bm = open(10);
let (id, data) = bm.create_buffer().unwrap();
bm.release_buffer(id, &data, true, false).unwrap();
bm.checkpoint().unwrap();

let mut recovery = RecoveryFile::open_read(&path).unwrap();
let error = recovery.apply_to_bm(&mut bm, &|| false).unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalArg);
assert_eq!(error.message(), "Bad buffer size");
assert_eq!(bm.index_provider.index_count(), 1);
assert_eq!(stored_buffer(&bm, id), data);
assert!(
    bm.is_corrupted(),
    "a failed recovery must poison the target"
);
bm.dispose();
fs::remove_file(path).unwrap();
}

#[test]
fn recovery_cancellation_and_bad_data_never_publish_partial_state() {
let mut bm = open(10);
let (id, mut original) = bm.create_buffer().unwrap();
original.fill(0x7a);
bm.release_buffer(id, &original, true, false).unwrap();
bm.checkpoint().unwrap();

let error = bm
    .apply_recovery(6, &[0, 3], vec![(5, vec![0x55; 1019])], &|| true)
    .unwrap_err();
assert_eq!(error.kind(), BmErrorKind::Cancelled);
assert_eq!(bm.index_provider.index_count(), 1);
assert!(bm.get_free_indexes().is_empty());
assert_eq!(stored_buffer(&bm, id), original);
assert!(bm.is_corrupted());

let mut bad = open(10);
let error = bad
    .apply_recovery(
        6,
        &[0, 3],
        vec![(1, vec![0x11; 1019]), (5, vec![0x55; 1018])],
        &|| false,
    )
    .unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalArg);
assert_eq!(error.message(), "Bad buffer size");
assert_eq!(bad.index_provider.index_count(), 0);
assert!(bad.get_free_indexes().is_empty());
assert!(bad.is_corrupted());
bad.dispose();
bm.dispose();
}

#[test]
fn recovery_mid_cancellation_poisons_published_indexes_before_buffers() {
let mut bm = open(10);
let calls = std::sync::atomic::AtomicUsize::new(0);
let error = bm
    .apply_recovery(6, &[0, 3], vec![(5, vec![0x55; 1019])], &|| {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 2
    })
    .unwrap_err();
assert_eq!(error.kind(), BmErrorKind::Cancelled);
assert_eq!(bm.index_provider.index_count(), 6);
assert_eq!(bm.get_free_indexes(), [0, 3]);
assert!(bm.get_cached_buffer_node(5).unwrap().is_none());
assert!(bm.is_corrupted());
bm.dispose();
}

#[test]
fn recovery_late_cache_io_failure_poisons_target() {
use crate::db::recovery::RecoveryFile;

let path = recovery_snapshot("io");
let mut bm = open(10);
bm.cache_file.as_mut().unwrap().close().unwrap();
let mut recovery = RecoveryFile::open_read(&path).unwrap();
let error = recovery.apply_to_bm(&mut bm, &|| false).unwrap_err();
assert_eq!(error.kind(), BmErrorKind::Io);
assert_eq!(
    bm.index_provider.index_count(),
    6,
    "index publication preceded cache I/O"
);
assert!(bm.is_corrupted());
assert!(bm.get_buffer(5).is_err());
bm.dispose();
fs::remove_file(path).unwrap();
}

fn recovery_observable_state(bm: &Bm) -> String {
format!(
    "index={:?} free={:?} table={:?} nodes={:#?} checkpoints={:?} redo={:?} current={:?} cp={} mods={} modified={} nonundo={} locks={} cache_free={:?} params={:?}",
    bm.index_provider,
    bm.get_free_indexes(),
    bm.buffer_table,
    bm.nodes,
    bm.checkpoint_heads,
    bm.redo_checkpoint_heads,
    bm.current_checkpoint_head,
    bm.current_checkpoint,
    bm.mod_count,
    bm.modified_since_snapshot,
    bm.has_non_undoable_changes,
    bm.lock_count,
    bm.cache_index_provider.free_indexes(),
    bm.cache_file.as_ref().map(|f| f.param_names()),
)
}

fn write_allocated_dirty(bm: &mut Bm, byte: u8) {
let (_, mut data) = bm.create_buffer().unwrap();
data.fill(byte);
bm.release_buffer(bm.index_provider.index_count() - 1, &data, true, false)
    .unwrap();
}

#[test]
fn recovery_source_cancellation_between_reads_never_publishes() {
use crate::db::bfile::BufferFile;
use crate::db::recovery::RecoveryFile;

let path = recovery_snapshot("between-reads");
// The second mapped source buffer has a bad stored prefix. If it is read,
// staging fails with BAD_MAP instead of observing the cancellation first.
{
    let mut file = BufferFile::open(&path, false).unwrap();
    file.put_buffer(0, 99, false, Some(&vec![0x55; 1019]))
        .unwrap();
    file.close().unwrap();
}
let mut bm = open(10);
write_allocated_dirty(&mut bm, 0x7a);
bm.checkpoint().unwrap();
let before = recovery_observable_state(&bm);
let calls = std::sync::atomic::AtomicUsize::new(0);
let mut recovery = RecoveryFile::open_read(&path).unwrap();
let error = recovery
    .apply_to_bm(&mut bm, &|| {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 2
    })
    .unwrap_err();
assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
assert_eq!(
    error.kind(),
    BmErrorKind::Cancelled,
    "poll 3 must cancel before the second source read"
);
assert_eq!(
    bm.recovery_cache_writes, 0,
    "no staged buffer was published"
);
assert_eq!(recovery_observable_state(&bm), before);
assert!(bm.is_corrupted());
bm.dispose();
fs::remove_file(path).unwrap();
}

#[test]
fn recovery_failure_quarantines_every_data_and_history_mutator() {
let mut bm = open(10);
bm.apply_recovery(1, &[], vec![(0, vec![1; 1019])], &|| true)
    .unwrap_err();
let before = recovery_observable_state(&bm);
assert!(bm.create_buffer().is_err());
assert!(bm.release_buffer(9, &[1; 1019], true, false).is_err());
assert!(bm.delete_buffer(9).is_err());
assert!(bm.undo(true).is_err());
assert!(bm.redo().is_err());
assert!(bm.set_max_undos(2).is_err());
assert!(bm.clear_checkpoints().is_err());
assert!(bm.checkpoint().is_err());
assert!(bm.set_index_count(2).is_err());
assert!(bm.set_free_index_list(&[0]).is_err());
assert!(bm.set_parameter("x", 1).is_err());
assert!(bm.set_parameter_order(&["x"]).is_err());
assert!(bm.reset_modified_since_snapshot().is_err());
let out = recovery_path("quarantined-save");
assert!(bm.save(&out, &|| false).is_err());
assert!(bm.save_as(&out, &|| false).is_err());
assert_eq!(recovery_observable_state(&bm), before);
assert!(bm.is_corrupted());
bm.dispose();
let _ = fs::remove_file(out);
}

#[test]
fn recovery_disposes_old_history_and_keeps_reused_version_links_acyclic() {
let mut bm = open(10);
write_allocated_dirty(&mut bm, 0x11);
bm.checkpoint().unwrap();
let mut second = bm.get_buffer(0).unwrap();
second.fill(0x22);
bm.release_buffer(0, &second, true, false).unwrap();
bm.checkpoint().unwrap();
assert!(bm.undo(true).unwrap());
assert!(bm.has_redo());
let redo_node = bm.nodes[bm.redo_checkpoint_heads[0]]
    .next_in_checkpoint
    .unwrap();

bm.apply_recovery(6, &[3], vec![(0, vec![0x55; 1019])], &|| false)
    .unwrap();
assert!(!bm.has_undo());
assert!(!bm.has_redo());
assert_eq!(bm.checkpoint_heads.len(), 1);
assert!(!bm.redo().unwrap());
let node = bm.get_cached_buffer_node(0).unwrap().unwrap();
let head = bm.table_get(0).unwrap();
let tail = bm.nodes[node].next_version.unwrap();
assert_eq!(bm.nodes[tail].id, TAIL);
assert_eq!(bm.nodes[node].prev_version, Some(head));
assert_eq!(bm.nodes[node].next_version, Some(tail));
assert_eq!(bm.nodes[tail].prev_version, Some(node));
assert_ne!(node, redo_node);
assert_eq!(bm.get_buffer(0).unwrap(), vec![0x55; 1019]);
bm.release_buffer(0, &vec![0x55; 1019], false, false)
    .unwrap();
bm.dispose();
}

#[test]
fn recovery_empties_populated_free_node_and_reuses_its_id() {
let mut bm = open(10);
let (id, mut old) = bm.create_buffer().unwrap();
old.fill(0x7a);
bm.release_buffer(id, &old, true, false).unwrap();
bm.checkpoint().unwrap();

bm.apply_recovery(6, &[3, 0], vec![], &|| false).unwrap();
assert!(bm.get_buffer(0).is_err());
assert_eq!(bm.get_free_indexes(), [3, 0]);
let (reused, buf) = bm.create_buffer().unwrap();
assert_eq!(reused, 0);
assert_eq!(buf.len(), 1019);
bm.release_buffer(reused, &buf, true, false).unwrap();
bm.dispose();
}

#[test]
fn recovery_index_setter_shrink_also_disposes_all_high_versions() {
let mut bm = open(10);
bm.set_index_count(9).unwrap();
let (id, data) = bm.create_buffer().unwrap();
assert_eq!(id, 9);
bm.release_buffer(id, &data, true, false).unwrap();
bm.checkpoint().unwrap();
let mut next = bm.get_buffer(9).unwrap();
next[0] = 0x44;
bm.release_buffer(9, &next, true, false).unwrap();
bm.checkpoint().unwrap();
bm.set_index_count(2).unwrap();
assert_eq!(
    bm.buffer_table.len(),
    2 + INITIAL_BUFFER_TABLE_SIZE as usize
);
for head in &bm.checkpoint_heads {
    let mut at = bm.nodes[*head].next_in_checkpoint;
    while let Some(node) = at {
        assert!(bm.nodes[node].id < 2);
        at = bm.nodes[node].next_in_checkpoint;
    }
}
assert!(bm.get_buffer(9).is_err());
let (id, _) = bm.create_buffer().unwrap();
assert_eq!(id, 2);
bm.dispose();
}

#[test]
fn recovery_index_setter_shrink_removes_only_out_of_range_redo_state() {
let mut bm = open(10);
for byte in [0x11, 0x22, 0x33] {
    let (id, mut data) = bm.create_buffer().unwrap();
    data.fill(byte);
    bm.release_buffer(id, &data, true, false).unwrap();
}
bm.checkpoint().unwrap();
for (id, byte) in [(1, 0x44), (2, 0x55)] {
    let mut data = bm.get_buffer(id).unwrap();
    data.fill(byte);
    bm.release_buffer(id, &data, true, false).unwrap();
}
bm.checkpoint().unwrap();
assert!(bm.undo(true).unwrap());
assert_eq!(bm.redo_count(), 1);
let redo_head = bm.redo_checkpoint_heads[0];
let first_redo = bm.nodes[redo_head].next_in_checkpoint.unwrap();
let in_range_redo = bm.nodes[first_redo].next_in_checkpoint.unwrap();
let redo_tail = bm.nodes[in_range_redo].next_in_checkpoint.unwrap();
assert_eq!(bm.nodes[first_redo].id, 2);
assert_eq!(bm.nodes[in_range_redo].id, 1);
assert_eq!(bm.nodes[redo_tail].id, TAIL);

bm.set_index_count(2).unwrap();
assert_eq!(
    bm.buffer_table.len(),
    2 + INITIAL_BUFFER_TABLE_SIZE as usize
);
assert_eq!(bm.redo_count(), 1, "in-range redo must survive");
assert_eq!(bm.redo_checkpoint_heads, [redo_head]);
assert_eq!(bm.nodes[redo_head].next_in_checkpoint, Some(in_range_redo));
assert_eq!(bm.nodes[in_range_redo].next_in_checkpoint, Some(redo_tail));
assert_eq!(bm.nodes[redo_tail].prev_in_checkpoint, Some(in_range_redo));
assert_eq!(bm.nodes[first_redo].prev_in_checkpoint, None);
assert_eq!(bm.nodes[first_redo].next_in_checkpoint, None);
assert_eq!(bm.nodes[first_redo].disk_cache_index, -1);
assert!(bm.get_buffer(2).is_err());
for head in &bm.checkpoint_heads {
    let mut node = bm.nodes[*head].next_in_checkpoint;
    while let Some(n) = node {
        assert!(bm.nodes[n].id < 2);
        node = bm.nodes[n].next_in_checkpoint;
    }
}
for entry in bm.buffer_table.iter().flatten() {
    let mut version = bm.nodes[*entry].next_version;
    while let Some(node) = version {
        assert!(bm.nodes[node].id < 2);
        version = bm.nodes[node].next_version;
    }
}

assert!(bm.redo().unwrap(), "in-range redo must still execute");
assert_eq!(bm.index_provider.index_count(), 2);
assert_eq!(bm.get_buffer(1).unwrap(), vec![0x44; 1019]);
bm.release_buffer(1, &vec![0x44; 1019], false, false)
    .unwrap();
assert!(
    !bm.redo().unwrap(),
    "high-ID redo must not re-extend the table"
);
assert_eq!(bm.index_provider.index_count(), 2);
assert!(bm.get_buffer(2).is_err());
bm.dispose();
}

#[test]
fn recovery_free_id_is_unreadable_even_when_source_still_has_data() {
use crate::db::bfile::BufferFile;

let path = recovery_path("free-source");
let mut source = BufferFile::create(&path, 1019).unwrap();
source
    .put_buffer(0, 0, false, Some(&vec![0x7a; 1019]))
    .unwrap();
source.close().unwrap();
let mut bm = Bm::open(Some(&path), 1024, MINIMUM_CACHE_SIZE, 10).unwrap();
bm.apply_recovery(1, &[0], vec![], &|| false).unwrap();
assert!(
    bm.get_buffer(0).is_err(),
    "a free id must not fall through to source I/O"
);
let (id, data) = bm.create_buffer().unwrap();
assert_eq!(id, 0);
bm.release_buffer(id, &data, true, false).unwrap();
bm.dispose();
fs::remove_file(path).unwrap();
}

#[test]
fn recovery_shrink_disposes_high_nodes_and_checkpoint_references() {
let mut bm = open(10);
bm.set_index_count(9).unwrap();
let (high, data) = bm.create_buffer().unwrap();
assert_eq!(high, 9);
bm.release_buffer(high, &data, true, false).unwrap();
bm.set_index_count(10).unwrap();
bm.checkpoint().unwrap();

bm.apply_recovery(2, &[], vec![(1, vec![0x44; 1019])], &|| false)
    .unwrap();
assert_eq!(
    bm.buffer_table.len(),
    2 + INITIAL_BUFFER_TABLE_SIZE as usize
);
assert!(bm.get_buffer(9).is_err());
for head in &bm.checkpoint_heads {
    let mut at = bm.nodes[*head].next_in_checkpoint;
    while let Some(node) = at {
        assert!(bm.nodes[node].id < 2);
        at = bm.nodes[node].next_in_checkpoint;
    }
}
for entry in bm.buffer_table.iter().flatten() {
    assert!(bm.nodes[*entry]
        .next_version
        .map_or(true, |n| bm.nodes[n].id < 2));
}
let (id, _) = bm.create_buffer().unwrap();
assert_eq!(id, 2);
bm.dispose();
}

#[test]
fn recovery_cancellation_after_checkpoint_preserves_snapshot_flag() {
let mut bm = open(10);
bm.modified_since_snapshot = true;
let calls = std::sync::atomic::AtomicUsize::new(0);
let error = bm
    .apply_recovery(1, &[], vec![(0, vec![0x44; 1019])], &|| {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 4
    })
    .unwrap_err();
assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 5);
assert_eq!(error.kind(), BmErrorKind::Cancelled);
assert!(bm.at_checkpoint());
assert!(bm.modified_since_snapshot());
assert!(bm.is_corrupted());
bm.dispose();
}

#[test]
fn recovery_validation_table_rejects_bad_ids_without_publication() {
let cases = [
    (-1, vec![], vec![], "Bad index count"),
    (
        crate::db::gbf::MAX_BUFFER_INDEX + 1,
        vec![],
        vec![],
        "Bad index count",
    ),
    (
        2,
        vec![-1],
        vec![],
        "Recovery file is corrupt - bad free list",
    ),
    (
        2,
        vec![2],
        vec![],
        "Recovery file is corrupt - bad free list",
    ),
    (
        2,
        vec![0, 0],
        vec![],
        "Recovery file is corrupt - bad free list",
    ),
    (
        2,
        vec![],
        vec![(-1, vec![1; 1019])],
        "Recovery file is corrupt - bad buffer map",
    ),
    (
        2,
        vec![],
        vec![(2, vec![1; 1019])],
        "Recovery file is corrupt - bad buffer map",
    ),
    (
        2,
        vec![],
        vec![(0, vec![1; 1019]), (0, vec![2; 1019])],
        "Recovery file is corrupt - bad buffer map",
    ),
    (
        2,
        vec![0],
        vec![(0, vec![1; 1019])],
        "Recovery file is corrupt - bad buffer map",
    ),
    (2, vec![], vec![(0, vec![1; 1018])], "Bad buffer size"),
];
for (count, free, buffers, message) in cases {
    let mut bm = open(10);
    write_allocated_dirty(&mut bm, 0x7a);
    bm.checkpoint().unwrap();
    let before = recovery_observable_state(&bm);
    let error = bm
        .apply_recovery(count, &free, buffers, &|| false)
        .unwrap_err();
    assert_eq!(error.message(), message);
    assert_eq!(recovery_observable_state(&bm), before);
    assert!(bm.is_corrupted());
    bm.dispose();
}
}

#[test]
fn recovery_sorts_direct_input_and_cancels_at_later_boundaries() {
let mut bm = open(10);
bm.apply_recovery(
    6,
    &[],
    vec![(5, vec![0x55; 1019]), (1, vec![0x11; 1019])],
    &|| false,
)
.unwrap();
assert_eq!(
    bm.nodes[bm.get_cached_buffer_node(1).unwrap().unwrap()].disk_cache_index,
    0
);
assert_eq!(
    bm.nodes[bm.get_cached_buffer_node(5).unwrap().unwrap()].disk_cache_index,
    1
);
bm.dispose();

for threshold in [3, 4] {
    let mut bm = open(10);
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let error = bm
        .apply_recovery(
            6,
            &[],
            vec![(1, vec![0x11; 1019]), (5, vec![0x55; 1019])],
            &|| calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= threshold,
        )
        .unwrap_err();
    assert_eq!(error.kind(), BmErrorKind::Cancelled);
    assert_eq!(
        calls.load(std::sync::atomic::Ordering::SeqCst),
        threshold + 1
    );
    if threshold == 3 {
        assert!(bm.get_cached_buffer_node(1).unwrap().is_some());
        assert!(bm.get_cached_buffer_node(5).unwrap().is_none());
    } else {
        assert!(bm.get_cached_buffer_node(5).unwrap().is_some());
        assert_eq!(
            bm.nodes[bm.get_cached_buffer_node(5).unwrap().unwrap()].disk_cache_index,
            1
        );
    }
    assert!(bm.is_corrupted());
    bm.dispose();
}
}

#[test]
fn recovery_later_cache_write_failure_keeps_sticky_corruption() {
let mut bm = open(10);
bm.cache_write_fail_at = Some(2);
let error = bm
    .apply_recovery(
        6,
        &[],
        vec![(1, vec![0x11; 1019]), (5, vec![0x55; 1019])],
        &|| false,
    )
    .unwrap_err();
assert_eq!(error.kind(), BmErrorKind::Io);
assert_eq!(bm.recovery_cache_writes, 2);
assert!(bm.get_cached_buffer_node(1).unwrap().is_some());
assert!(bm.get_cached_buffer_node(5).unwrap().is_none());
assert!(bm.is_corrupted());
assert!(bm.create_buffer().is_err());
bm.dispose();
}

#[test]
fn recovery_rejects_source_id_outside_index_and_free_map_overlap() {
let mut bm = open(10);
let error = bm
    .apply_recovery(6, &[0, 3], vec![(6, vec![0x11; 1019])], &|| false)
    .unwrap_err();
assert_eq!(error.message(), "Recovery file is corrupt - bad buffer map");
assert_eq!(bm.index_provider.index_count(), 0);
assert!(bm.is_corrupted());

let mut overlap = open(10);
let error = overlap
    .apply_recovery(6, &[0, 3], vec![(3, vec![0x33; 1019])], &|| false)
    .unwrap_err();
assert_eq!(error.message(), "Recovery file is corrupt - bad buffer map");
assert_eq!(overlap.index_provider.index_count(), 0);
assert!(overlap.is_corrupted());
overlap.dispose();
bm.dispose();
}
