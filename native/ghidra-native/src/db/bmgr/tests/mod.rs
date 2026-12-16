use super::*;

fn open(max_undos: i32) -> Bm {
Bm::open(None, 1024, MINIMUM_CACHE_SIZE, max_undos).expect("open buffer manager")
}

fn write_dirty(bm: &mut Bm, id: i32, byte: u8) {
let mut data = vec![0u8; bm.buffer_size() as usize];
data[0] = byte;
bm.release_buffer(id, &data, true, false)
    .expect("release dirty");
}

#[test]
fn recommended_buffer_size_matches_java() {
assert_eq!(get_recommended_buffer_size(1024), 1024 - 5);
assert_eq!(get_recommended_buffer_size(0), 507);
assert_eq!(get_recommended_buffer_size(1), 507);
assert_eq!(
    get_recommended_buffer_size(DEFAULT_BUFFER_SIZE),
    DEFAULT_BUFFER_SIZE - 5
);
}

#[test]
fn create_release_roundtrip() {
let mut bm = open(10);
assert_eq!(bm.buffer_size(), 1019);
assert!(bm.at_checkpoint());
let (id, buf) = bm.create_buffer().expect("create");
assert_eq!(id, 0);
assert_eq!(buf.len(), 1019);
assert_eq!(bm.lock_count(), 1);
bm.release_buffer(id, &buf, true, false).expect("release");
assert_eq!(bm.lock_count(), 0);
assert!(!bm.at_checkpoint());
assert!(bm.checkpoint().expect("checkpoint"));
assert!(bm.at_checkpoint());
let got = bm.get_buffer(id).expect("get");
assert_eq!(got, buf);
bm.release_buffer(id, &got, false, false)
    .expect("clean release");
assert_eq!(bm.allocated_count(), 1);
assert_eq!(bm.free_count(), 0);
assert_eq!(bm.mod_count(), 1);
bm.dispose();
}

/// Regression for the Java-FFM defect where a freshly opened manager
/// reported `isChanged() == true`: JavaBufferMgr seeds `currentCheckpoint`
/// to -1 (:67) and pre-increments in startCheckpoint (:1250), so the
/// baseline is checkpoint 0 and isChanged()'s `currentCheckpoint != 0`
/// (:1237) is false right after construction.
#[test]
fn fresh_manager_is_not_changed() {
let bm = open(10);
assert_eq!(bm.current_checkpoint, 0, "baseline checkpoint id must be 0");
assert_eq!(bm.nodes[bm.baseline_checkpoint_head].checkpoint, 0);
assert!(bm.at_checkpoint());
assert!(!bm.is_changed());
assert!(!bm.has_undo());
assert!(!bm.has_redo());
assert_eq!(bm.mod_count(), 0);
assert_eq!(bm.lock_count(), 0);
assert_eq!(bm.allocated_count(), 0);
assert_eq!(bm.free_count(), 0);
assert_eq!(bm.max_undos(), 11);
assert!(
    bm.status_info().contains("Checkpoints: 0"),
    "status_info was: {}",
    bm.status_info()
);

// checkpoint() at the baseline is the upstream no-op (returns false) and
// must not be mistaken for a change.
let mut bm = bm;
assert!(!bm.checkpoint().expect("no-op checkpoint"));
assert!(!bm.is_changed());
bm.dispose();
}

/// Checkpoint ids have to be the same 0-based ids Java hands out: baseline
/// 0, then 1, 2, ...; undoing to the baseline returns currentCheckpoint to 0
/// and isChanged() to false, redo walks back up.
#[test]
fn checkpoint_ids_are_zero_based_like_java() {
let mut bm = open(10);

// Baseline: id 0, unchanged.
assert_eq!(bm.current_checkpoint, 0);
assert!(!bm.is_changed());

// create_buffer()/getBuffer() start no checkpoint; the dirty release does
// (JavaBufferMgr.java:1119-1125).
let (id0, _buf) = bm.create_buffer().expect("create");
assert_eq!(bm.current_checkpoint, 0);
write_dirty(&mut bm, id0, 1);
assert_eq!(bm.current_checkpoint, 1);
assert!(bm.is_changed());
bm.checkpoint().expect("checkpoint");

// A change after the checkpoint opens checkpoint 2.  The bytes must be
// fetched first: releaseDirtyBuffer requires node.buffer == null
// (JavaBufferMgr.java:1130-1131 asserts "Invalid buffer state" otherwise).
let mut data = bm.get_buffer(id0).expect("get for mutate");
data[0] = 2;
bm.release_buffer(id0, &data, true, false).expect("mutate");
assert_eq!(bm.current_checkpoint, 2);
let n = bm
    .get_cached_buffer_node(id0)
    .expect("node lookup")
    .expect("node");
assert_eq!(bm.nodes[n].checkpoint, 2, "node carries its checkpoint id");
bm.checkpoint().expect("checkpoint");

// undo 2 -> back at checkpoint 1, still changed vs the baseline.
assert!(bm.undo(true).expect("undo to 1"));
assert_eq!(bm.current_checkpoint, 1);
assert!(bm.is_changed());
let n = bm
    .get_cached_buffer_node(id0)
    .expect("node lookup")
    .expect("node after undo");
assert_eq!(bm.nodes[n].checkpoint, 1);

// undo again -> the baseline: checkpoint 0, unchanged again.
assert!(bm.undo(true).expect("undo to 0"));
assert_eq!(bm.current_checkpoint, 0);
assert!(!bm.is_changed(), "undo to baseline must clear isChanged()");
assert_eq!(bm.allocated_count(), 0);
assert!(bm.get_cached_buffer_node(id0).expect("lookup").is_none());

// redo -> checkpoint 1 again.
assert!(bm.redo().expect("redo"));
assert_eq!(bm.current_checkpoint, 1);
assert!(bm.is_changed());
assert_eq!(bm.allocated_count(), 1);
bm.dispose();
}

#[test]
fn undo_reuses_ids_of_buffers_created_in_the_undone_checkpoint() {
let mut bm = open(10);
let (id0, _) = bm.create_buffer().expect("create 0");
write_dirty(&mut bm, id0, 1);
bm.checkpoint().expect("checkpoint");

let (id1, _) = bm.create_buffer().expect("create 1");
write_dirty(&mut bm, id1, 2);
bm.checkpoint().expect("checkpoint");
assert_eq!((id0, id1), (0, 1));
assert_eq!(bm.allocated_count(), 2);

// Undo the checkpoint that created id 1: its version list ends up with a
// single TAIL entry, so the id is dropped from the table and the index
// provider is truncated back (BufferMgr.java:1316-1326).  The next
// createBuffer therefore reuses exactly that id.
assert!(bm.undo(true).expect("undo"));
assert_eq!(bm.allocated_count(), 1);
assert_eq!(bm.free_count(), 0);
let (id2, _) = bm.create_buffer().expect("create after undo");
assert_eq!(id2, id1, "undo must release the id for reuse");
bm.dispose();
}

#[test]
fn undo_restores_index_when_previous_version_exists() {
let mut bm = open(10);
let (id, buf) = bm.create_buffer().expect("create");
write_dirty(&mut bm, id, 1);
bm.checkpoint().expect("checkpoint");

// Delete the buffer, then undo the delete: the previous (non-empty)
// version must be restored and the id re-allocated (BM:1330-1340).
bm.delete_buffer(id).expect("delete");
assert_eq!(bm.free_count(), 1);
assert!(bm.undo(true).expect("undo"));
assert_eq!(bm.free_count(), 0);
assert_eq!(bm.allocated_count(), 1);
let mut got = bm.get_buffer(id).expect("restored buffer");
assert_eq!(got[0], 1);
got[0] = 7;
bm.release_buffer(id, &got, true, false).expect("release");
let _ = buf;
bm.dispose();
}

/// Regression for the native-mode `BufferMgrTest.testRedo` failure
/// (BufferMgrTest.java:581): a buffer that is freed in one checkpoint and
/// re-allocated in a later one.  Java's undo calls `indexProvider.freeIndex`
/// with no guard at all (JavaBufferMgr.java:1355-1358), so undoing the
/// re-allocation must succeed even though the index is currently allocated -
/// an invented "should be allocated but is free" check breaks a correct
/// sequence.  Redo re-allocates the index (JavaBufferMgr.java:1440-1445).
#[test]
fn undo_and_redo_of_a_reallocated_buffer_do_not_reconcile() {
let mut bm = open(10);

let (id, _) = bm.create_buffer().expect("create");
assert_eq!(id, 0);
write_dirty(&mut bm, id, 1);
bm.checkpoint().expect("checkpoint 1");

bm.delete_buffer(id).expect("delete");
assert_eq!(bm.free_count(), 1, "delete frees the index");
bm.checkpoint().expect("checkpoint 2");

let (reused, buf) = bm.create_buffer().expect("re-create");
assert_eq!(reused, id, "the freed index is handed out again");
bm.release_buffer(reused, &buf, true, false)
    .expect("release");
bm.checkpoint().expect("checkpoint 3");
assert_eq!(bm.free_count(), 0, "the index is allocated again");

// undo checkpoint 3: new version non-empty, previous version empty.
assert!(
    bm.undo(true)
        .expect("undo must not report a reconciliation failure"),
    "undo should have reverted checkpoint 3"
);
assert!(bm.index_provider.is_free(0), "buffer 0 is empty again");
assert_eq!(bm.free_count(), 1);
assert_eq!(bm.allocated_count(), 0);

// redo checkpoint 3: node non-empty, current version empty -> allocate.
assert!(bm
    .redo()
    .expect("redo must not report a reconciliation failure"));
assert_eq!(bm.free_count(), 0);
assert_eq!(bm.allocated_count(), 1);

let mut got = bm.get_buffer(0).expect("re-allocated buffer is readable");
assert_eq!(got[0], 1);
got[0] = 9;
bm.release_buffer(0, &got, true, false).expect("release");
bm.dispose();
}

/// Redo counterpart of the same defect: undo a delete (index re-allocated),
/// then redo it.  Java frees the index unconditionally
/// (JavaBufferMgr.java:1433-1439).
#[test]
fn redo_of_a_deleted_buffer_frees_the_index_without_reconciling() {
let mut bm = open(10);
let (id, _) = bm.create_buffer().expect("create");
write_dirty(&mut bm, id, 1);
bm.checkpoint().expect("checkpoint 1");

bm.delete_buffer(id).expect("delete");
bm.checkpoint().expect("checkpoint 2");
assert_eq!(bm.free_count(), 1);

// Undo the delete: previous version non-empty -> allocate (BM:1349-1353).
assert!(bm.undo(true).expect("undo delete"));
assert_eq!(bm.free_count(), 0);
assert_eq!(bm.allocated_count(), 1);

// Redo the delete: node empty, current version non-empty -> free.
assert!(bm
    .redo()
    .expect("redo must not report a reconciliation failure"));
assert_eq!(bm.free_count(), 1);
assert!(bm.index_provider.is_free(0));
assert_eq!(bm.allocated_count(), 0);
bm.dispose();
}

#[test]
fn undo_false_clears_the_redo_stack() {
let mut bm = open(10);
for i in 0..3 {
    let (id, _) = bm.create_buffer().expect("create");
    write_dirty(&mut bm, id, i as u8);
    bm.checkpoint().expect("checkpoint");
}
assert_eq!(bm.undo_count(), 3);
assert!(bm.undo(true).expect("undo"));
assert!(bm.has_redo());
assert_eq!(bm.redo_count(), 1);
assert!(bm.undo(false).expect("non-redoable undo"));
// undo(false) disposes the redo stack (BM:1353-1357).
assert!(!bm.has_redo());
assert_eq!(bm.redo_count(), 0);
bm.dispose();
}

#[test]
fn redo_replays_a_non_redoable_undo() {
let mut bm = open(10);
let (id, _) = bm.create_buffer().expect("create");
write_dirty(&mut bm, id, 1);
bm.checkpoint().expect("checkpoint");
assert_eq!(bm.allocated_count(), 1);
assert!(bm.undo(true).expect("undo"));
assert_eq!(bm.allocated_count(), 0);
assert!(bm.redo().expect("redo"));
assert_eq!(bm.allocated_count(), 1);
assert_eq!(bm.redo_count(), 0);
bm.dispose();
}

#[test]
fn pack_checkpoints_marks_non_undoable_changes() {
// maxUndos = 2 -> maxCheckpoints = 3, so the fourth checkpoint packs the
// oldest one into the baseline (BM:484-510).
let mut bm = open(2);
assert_eq!(bm.max_undos(), 3);
for i in 0..5 {
    let (id, _) = bm.create_buffer().expect("create");
    write_dirty(&mut bm, id, i as u8);
    bm.checkpoint().expect("checkpoint");
}
assert!(bm.undo_count() <= 2);
assert!(bm.has_non_undoable_changes());
// Undo everything: the history is gone but isChanged() stays true
// (BM:1220, intentional).
while bm.has_undo() {
    assert!(bm.undo(true).expect("undo"));
}
assert!(bm.at_checkpoint());
assert!(bm.is_changed());
bm.dispose();
}

#[test]
fn max_undos_truncation_packs_history() {
let mut bm = open(10);
assert_eq!(bm.max_undos(), 11);
for i in 0..4 {
    let (id, _) = bm.create_buffer().expect("create");
    write_dirty(&mut bm, id, i as u8);
    bm.checkpoint().expect("checkpoint");
}
assert_eq!(bm.undo_count(), 4);
bm.set_max_undos(2).expect("set max undos");
assert_eq!(bm.max_undos(), 3);
assert!(bm.undo_count() <= 2);
assert!(bm.has_non_undoable_changes());
bm.dispose();
}

#[test]
fn clear_checkpoints_preserves_the_upstream_plus_one_drift() {
let mut bm = open(3);
assert_eq!(bm.max_undos(), 4);
let (id, _) = bm.create_buffer().expect("create");
write_dirty(&mut bm, id, 1);
bm.clear_checkpoints().expect("clear");
// faithful to BufferMgr.clearCheckpoints (DA27-recon §2.4): upstream +1
// drift preserved — 4 -> 5, not 4.
assert_eq!(bm.max_undos(), 5);
bm.clear_checkpoints().expect("clear");
assert_eq!(bm.max_undos(), 6);
bm.dispose();
}

#[test]
fn corrupted_state_disables_can_save_and_buffer_access() {
let mut bm = open(10);
let (id, buf) = bm.create_buffer().expect("create");
bm.release_buffer(id, &buf, true, false).expect("release");
bm.set_corrupted_state();
assert!(bm.is_corrupted());
assert!(!bm.can_save());
let err = bm
    .get_buffer(id)
    .expect_err("corrupted manager must refuse");
assert_eq!(err.message(), "Corrupted BufferMgr state");
assert_eq!(err.kind(), BmErrorKind::Io);
bm.dispose();
}

#[test]
fn checkpoint_rejects_locked_buffers() {
let mut bm = open(10);
let (id0, buf) = bm.create_buffer().expect("create");
bm.release_buffer(id0, &buf, true, false).expect("release");
// An *open* checkpoint plus a locked buffer is what the asserts guard
// (BufferMgr.java:1195-1196 / 1289-1290 / 1379-1380).
let (_id1, _locked) = bm.create_buffer().expect("create locked");
let err = bm
    .checkpoint()
    .expect_err("checkpoint with a lock must fail");
assert!(err
    .message()
    .starts_with("Can't checkpoint with locked buffers"));
assert_eq!(err.kind(), BmErrorKind::IllegalState);
let err = bm.undo(true).expect_err("undo with a lock must fail");
assert!(err.message().starts_with("Can't undo with locked buffers"));
let err = bm.redo().expect_err("redo with a lock must fail");
assert!(err.message().starts_with("Can't redo with locked buffers"));
bm.dispose();
}

#[test]
fn source_file_backed_manager_reads_buffers_and_free_indexes() {
use crate::db::bfile::BufferFile;

let path = std::env::temp_dir().join(format!(
    "gn_bmgr_src_{}_{}.gbf",
    std::process::id(),
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
));
{
    let mut f = BufferFile::create(&path, 1019).expect("create source");
    let data = vec![0x5au8; 1019];
    f.put_buffer(0, 0, false, Some(&data)).expect("put 0");
    f.put_buffer(1, 1, true, None).expect("put 1");
    f.set_free_indexes(&[1]).expect("free indexes");
    f.close().expect("close");
}

let mut bm = Bm::open(Some(&path), 0, MINIMUM_CACHE_SIZE, 10).expect("open from source");
assert_eq!(bm.buffer_size(), 1019);
assert_eq!(bm.allocated_count(), 1);
assert_eq!(bm.free_count(), 1);
assert!(bm.can_save());

let got = bm.get_buffer(0).expect("get buffer 0");
assert_eq!(got[0], 0x5a);
bm.release_buffer(0, &got, false, false)
    .expect("clean release");

let err = bm.get_buffer(1).expect_err("empty buffer must be rejected");
assert_eq!(err.message(), "Invalid buffer: 1");

bm.dispose();
let _ = fs::remove_file(&path);
}

#[test]
fn index_provider_matches_java_semantics() {
let mut p = IndexProvider::new();
assert_eq!(p.allocate_index(), 0);
assert_eq!(p.allocate_index(), 1);
p.free_index(0);
assert!(p.is_free(0));
assert_eq!(p.allocate_index(), 0);
assert!(!p.allocate_index_at(0));
assert!(p.allocate_index_at(4));
assert_eq!(p.index_count(), 5);
assert_eq!(p.free_indexes(), vec![2, 3]);
assert!(!p.truncate(5));
assert!(p.truncate(3));
assert_eq!(p.index_count(), 3);
assert_eq!(p.free_indexes(), vec![2]);
}

#[test]
fn status_info_reports_the_java_fields() {
let mut bm = open(10);
let info = bm.status_info();
assert!(info.contains("Checkpoints: "));
assert!(info.contains("Buffer size: 1019"));
assert!(info.contains("Cache hits: "));
assert!(info.contains("Locked buffers: 0"));
assert!(info.ends_with('\n'));
assert!(!info.contains("Corrupt"));
bm.set_corrupted_state();
assert!(bm.status_info().starts_with("BufferMgr is Corrupt!\n"));
bm.dispose();
}

mod save;
mod recovery;
mod views;
