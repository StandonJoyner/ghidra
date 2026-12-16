use super::*;

/* -------------------------------------------------------------- *
 * S3 save plane
 * -------------------------------------------------------------- */

fn temp_file(tag: &str) -> std::path::PathBuf {
std::env::temp_dir().join(format!(
    "gn_bmgr_save_{}_{}_{}.gbf",
    tag,
    std::process::id(),
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
))
}

fn never_cancel() -> impl Fn() -> bool {
|| false
}

/// `save()` with no source file: Java throws `IOException("Save not allowed")`
/// (`BufferMgr.save` first check, JavaBufferMgr.java:1847-1849).
#[test]
fn save_without_a_source_file_is_not_allowed() {
let mut bm = open(10);
let out = temp_file("nosource");
let err = bm.save(&out, &never_cancel()).expect_err("save must fail");
assert_eq!(err.kind(), BmErrorKind::Io);
assert_eq!(err.message(), "Save not allowed");
assert!(!out.exists(), "no target may be written");
bm.dispose();
}

/// `save()` and `saveAs()` refuse to run while a buffer is locked
/// (JavaBufferMgr.java:1856-1858 / 1949-1953).
#[test]
fn save_rejects_locked_buffers() {
use crate::db::bfile::BufferFile;

let src = temp_file("locked_src");
{
    let mut f = BufferFile::create(&src, 1019).expect("create source");
    f.close().expect("close");
}
let mut bm = Bm::open(Some(&src), 0, MINIMUM_CACHE_SIZE, 10).expect("open source");
let (id, buf) = bm.create_buffer().expect("create");
let err = bm
    .save(&temp_file("locked_out"), &never_cancel())
    .expect_err("save must fail");
assert_eq!(err.message(), "Attempted save while buffers are locked");
let err = bm
    .save_as(&temp_file("locked_out2"), &never_cancel())
    .expect_err("saveAs must fail");
assert_eq!(err.message(), "Attempted saveAs while buffers are locked");
bm.release_buffer(id, &buf, true, false).expect("release");
bm.dispose();
let _ = fs::remove_file(&src);
}

/// `saveAs` needs an empty target (`LocalBufferFile.getIndexCount() != 0`
/// → `IllegalArgumentException("Empty buffer file must be provided")`).
#[test]
fn save_as_requires_an_empty_target() {
use crate::db::bfile::BufferFile;

let src = temp_file("ne_src");
{
    let mut f = BufferFile::create(&src, 1019).expect("create source");
    f.close().expect("close");
}
let out = temp_file("ne_out");
{
    let mut f = BufferFile::create(&out, 1019).expect("create target");
    f.put_buffer(0, 0, false, Some(&vec![7u8; 1019]))
        .expect("put target block");
    f.close().expect("close");
}
let mut bm = Bm::open(Some(&src), 0, MINIMUM_CACHE_SIZE, 10).expect("open source");
let err = bm
    .save_as(&out, &never_cancel())
    .expect_err("saveAs must fail");
assert_eq!(err.kind(), BmErrorKind::IllegalArg);
assert_eq!(err.message(), "Empty buffer file must be provided");
bm.dispose();
let _ = fs::remove_file(&src);
let _ = fs::remove_file(&out);
}

/// The monitor short-circuits the save with `GN_E_CANCELLED` semantics.
#[test]
fn save_reports_monitor_cancellation() {
let mut bm = open(10);
let (id, buf) = bm.create_buffer().expect("create");
bm.release_buffer(id, &buf, true, false).expect("release");
let err = bm
    .save_as(&temp_file("cancel"), &|| true)
    .expect_err("save must be cancelled");
assert_eq!(err.kind(), BmErrorKind::Cancelled);
bm.dispose();
}

/// `saveAs` into a zero-length file (what `new LocalBufferFile(file,
/// bufferSize)` leaves on disk, LocalBufferFile.java:244-266) must create
/// the `.gbf` header itself.
#[test]
fn save_as_creates_the_header_of_a_fresh_empty_file() {
use crate::db::bfile::BufferFile;

let out = temp_file("empty");
fs::File::create(&out).expect("create empty file");
assert_eq!(fs::metadata(&out).expect("stat").len(), 0);

let mut bm = open(10);
let (id, mut buf) = bm.create_buffer().expect("create");
buf[0] = 0x11;
buf[1018] = 0x22;
bm.release_buffer(id, &buf, true, false).expect("release");
bm.save_as(&out, &never_cancel()).expect("saveAs");

let mut f = BufferFile::open(&out, true).expect("reopen");
assert_eq!(f.index_count(), 1);
assert_eq!(f.buffer_size(), 1019);
let mut got = vec![0u8; 1019];
f.get_buffer(0, &mut got).expect("get");
assert_eq!(got[0], 0x11);
assert_eq!(got[1018], 0x22);
bm.dispose();
let _ = fs::remove_file(&out);
}

/// Full round trip: data, free chain, index count and parameters survive
/// the native save and are readable by a freshly opened manager.
#[test]
fn save_as_writes_buffers_free_chain_and_parameters() {
use crate::db::bfile::BufferFile;

// Parameters live in the cache file, which is seeded from the source
// (initialize_cache) — that is what `doSave` copies into the target.
let src = temp_file("full_src");
{
    let mut f = BufferFile::create(&src, 1019).expect("create source");
    f.set_param("Language", 17).expect("source param");
    f.close().expect("close");
}

let mut bm = Bm::open(Some(&src), 0, MINIMUM_CACHE_SIZE, 10).expect("open source");
let mut ids = Vec::new();
for i in 0..4i32 {
    let (id, mut buf) = bm.create_buffer().expect("create");
    buf[0] = 0xa0 + i as u8;
    bm.release_buffer(id, &buf, true, false).expect("release");
    ids.push(id);
}
// Free id 1 and id 3: the free chain must carry both.
bm.delete_buffer(1).expect("delete 1");
bm.delete_buffer(3).expect("delete 3");
assert_eq!(bm.get_free_indexes(), vec![1, 3]);

let out = temp_file("full");
bm.save_as(&out, &never_cancel()).expect("saveAs");

let mut f = BufferFile::open(&out, true).expect("reopen");
assert_eq!(f.index_count(), 4);
assert_eq!(f.get_free_indexes().to_vec(), vec![1, 3]);
assert_eq!(f.get_param("Language"), Some(17));
let mut got = vec![0u8; 1019];
f.get_buffer(0, &mut got).expect("get 0");
assert_eq!(got[0], 0xa0);
f.get_buffer(2, &mut got).expect("get 2");
assert_eq!(got[0], 0xa2);
drop(f);

let mut reopened =
    Bm::open(Some(&out), 0, MINIMUM_CACHE_SIZE, 10).expect("reopen as source");
assert_eq!(reopened.allocated_count(), 2);
assert_eq!(reopened.free_count(), 2);
assert!(reopened.can_save());
assert!(!reopened.is_changed());
reopened.dispose();

bm.dispose();
let _ = fs::remove_file(&src);
let _ = fs::remove_file(&out);
}

/// `save()` into the save file of an existing source: unchanged buffers are
/// not re-streamed (the target keeps the source content through the
/// checkpoint rule `id < preSaveCnt && checkpoint == 0 && !modified`), while
/// the modified one is.
#[test]
fn save_only_streams_the_modified_buffers() {
use crate::db::bfile::BufferFile;

let src = temp_file("mod_src");
{
    let mut f = BufferFile::create(&src, 1019).expect("create source");
    for id in 0..2i32 {
        f.put_buffer(id, id, false, Some(&vec![0x30 + id as u8; 1019]))
            .expect("put");
    }
    f.close().expect("close");
}

let mut bm = Bm::open(Some(&src), 0, MINIMUM_CACHE_SIZE, 10).expect("open source");
// Load buffer 1 and modify it; buffer 0 stays untouched.
let mut buf = bm.get_buffer(1).expect("get 1");
buf[0] = 0x99;
bm.release_buffer(1, &buf, true, false).expect("release 1");

let out = temp_file("mod_out");
bm.save(&out, &never_cancel()).expect("save");

let mut f = BufferFile::open(&out, true).expect("reopen");
assert_eq!(f.index_count(), 2);
let mut got = vec![0u8; 1019];
f.get_buffer(0, &mut got).expect("get 0");
assert_eq!(got[0], 0x30, "untouched buffer comes from the source");
f.get_buffer(1, &mut got).expect("get 1");
assert_eq!(got[0], 0x99, "modified buffer was streamed");
bm.dispose();
let _ = fs::remove_file(&src);
let _ = fs::remove_file(&out);
}

/// The `save()` target is the session's pre-save scratch file: its Java side
/// writes whole buffers through `put()` before the `.gbf` header exists
/// (LocalManagedBufferFile.PreSaveTask), so the target can be a non-empty
/// raw buffer stream.  The kernel must restart such a target, not fail with
/// "Unrecognized file format" — a byte-for-byte snapshot follows anyway.
#[test]
fn save_restarts_a_target_that_is_not_a_buffer_file_yet() {
use crate::db::bfile::BufferFile;

let out = temp_file("raw_target");
// Whole blocks of non-header bytes: length is a multiple of the block
// size, so this is what an unflushed Java pre-save file looks like.
fs::write(&out, vec![0x7eu8; 1024 * 2]).expect("write raw target");

let src = temp_file("raw_src");
{
    let mut f = BufferFile::create(&src, 1019).expect("create source");
    f.put_buffer(0, 0, false, Some(&vec![0x31u8; 1019]))
        .expect("put");
    f.close().expect("close");
}
let mut bm = Bm::open(Some(&src), 0, MINIMUM_CACHE_SIZE, 10).expect("open source");
let mut buf = bm.get_buffer(0).expect("get");
buf[0] = 0x42;
bm.release_buffer(0, &buf, true, false).expect("release");
bm.save(&out, &never_cancel()).expect("save");

let mut f = BufferFile::open(&out, true).expect("reopen");
assert_eq!(f.index_count(), 1);
let mut got = vec![0u8; 1019];
f.get_buffer(0, &mut got).expect("get");
assert_eq!(got[0], 0x42);
bm.dispose();
let _ = fs::remove_file(&src);
let _ = fs::remove_file(&out);
}
