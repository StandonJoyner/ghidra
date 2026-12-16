use super::*;
use std::sync::atomic::AtomicU64;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_path(tag: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
    dir.push(format!(
        "ghidra-native-bfile-{}-{}-{}.gbf",
        tag,
        std::process::id(),
        n
    ));
    dir
}

fn cleanup(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn payload(byte: u8, len: usize) -> Vec<u8> {
    vec![byte; len]
}

#[test]
fn create_put_get_roundtrip() {
    let path = temp_path("roundtrip");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        assert_eq!(f.block_size(), 1024);
        assert_eq!(f.buffer_size(), 1019);
        assert_eq!(f.index_count(), 0);
        for i in 0..3 {
            let data = payload(b'A' + i as u8, 1019);
            f.put_buffer(i, i + 7, false, Some(&data)).unwrap();
        }
        assert_eq!(f.index_count(), 3);
        f.close().unwrap();
        assert_eq!(f.close(), Ok(()));
    }
    {
        let mut f = BufferFile::open(&path, true).unwrap();
        assert!(f.is_read_only());
        assert_eq!(f.index_count(), 3);
        for i in 0..3 {
            let mut buf = payload(0, 1019);
            let info = f.get_buffer(i, &mut buf).unwrap();
            assert_eq!(info.id, i + 7);
            assert!(!info.empty);
            assert_eq!(buf, payload(b'A' + i as u8, 1019));
        }
        f.close().unwrap();
    }
    cleanup(&path);
    assert!(!path.exists());
}

#[test]
fn header_values_survive_reopen() {
    let path = temp_path("header");
    cleanup(&path);
    let saved = {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.put_buffer(0, 42, false, Some(&payload(1, 1019))).unwrap();
        let saved = (
            f.file_id(),
            f.block_size(),
            f.buffer_size(),
            f.index_count(),
        );
        f.close().unwrap();
        saved
    };
    {
        let mut f = BufferFile::open(&path, false).unwrap();
        assert_eq!(f.file_id(), saved.0);
        assert_eq!(f.block_size(), saved.1);
        assert_eq!(f.buffer_size(), saved.2);
        assert_eq!(f.index_count(), saved.3);
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn params_roundtrip_and_order() {
    let path = temp_path("params");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.set_param("alpha", 1).unwrap();
        f.set_param("beta", 2).unwrap();
        f.set_param("gamma", 3).unwrap();
        f.set_param_order(vec![
            "gamma".to_string(),
            "alpha".to_string(),
            "beta".to_string(),
        ]);
        assert_eq!(
            f.param_names(),
            vec!["gamma".to_string(), "alpha".to_string(), "beta".to_string()]
        );
        f.close().unwrap();
    }
    {
        let mut f = BufferFile::open(&path, false).unwrap();
        assert_eq!(
            f.param_names(),
            vec!["gamma".to_string(), "alpha".to_string(), "beta".to_string()]
        );
        assert_eq!(f.get_param("alpha"), Some(1));
        assert_eq!(f.get_param("gamma"), Some(3));
        assert_eq!(f.get_param("missing"), None);
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn free_indexes_roundtrip() {
    let path = temp_path("free");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.set_free_indexes(&[7, 2, 4]).unwrap();
        assert_eq!(f.get_free_indexes().to_vec(), vec![2, 4, 7]);
        f.close().unwrap();
    }
    {
        let mut f = BufferFile::open(&path, false).unwrap();
        assert_eq!(f.get_free_indexes().to_vec(), vec![2, 4, 7]);
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn empty_buffer_read() {
    let path = temp_path("empty");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.put_buffer(0, -1, true, None).unwrap();
        assert_eq!(f.index_count(), 1);
        let mut buf = payload(0xAB, 1019);
        let info = f.get_buffer(0, &mut buf).unwrap();
        assert!(info.empty);
        assert_eq!(info.id, -1);
        assert_eq!(buf, payload(0xAB, 1019));
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn read_only_blocks_put() {
    let path = temp_path("readonly");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.put_buffer(0, 1, false, Some(&payload(5, 1019))).unwrap();
        f.close().unwrap();
    }
    {
        let mut f = BufferFile::open(&path, true).unwrap();
        let err = f
            .put_buffer(1, 2, false, Some(&payload(6, 1019)))
            .unwrap_err();
        assert_eq!(err.message(), "File is read-only");
        let err = f.delete().unwrap_err();
        assert_eq!(err.message(), "File is read-only");
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn index_too_large() {
    let path = temp_path("toolarge");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        f.put_buffer(0, 1, false, Some(&payload(1, 1019))).unwrap();
        f.put_buffer(1, 2, false, Some(&payload(2, 1019))).unwrap();
        let mut buf = payload(0, 1019);
        let err = f.get_buffer(f.index_count() + 1, &mut buf).unwrap_err();
        assert!(err.message().contains("Buffer index too large"));
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn bad_buffer_size() {
    let path = temp_path("badsize");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        let err = f
            .put_buffer(0, 1, false, Some(&payload(0, 10)))
            .unwrap_err();
        assert_eq!(err.message(), "Bad buffer size");
        let err = f.put_buffer(0, 1, false, None).unwrap_err();
        assert_eq!(err.message(), "Bad buffer size");
        let mut small = vec![0u8; 10];
        let err = f.get_buffer(0, &mut small).unwrap_err();
        assert_eq!(err.message(), "Bad buffer size");
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn delete_removes_file() {
    let path = temp_path("delete");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    assert!(path.exists());
    f.close().unwrap();
    assert!(f.delete().unwrap());
    assert!(!path.exists());
    assert!(!f.delete().unwrap());
}

#[test]
fn open_corrupt_file() {
    let path = temp_path("corrupt");
    cleanup(&path);
    std::fs::write(&path, vec![0x5Au8; 100]).unwrap();
    assert!(BufferFile::open(&path, false).is_err());
    assert!(BufferFile::open(&path, true).is_err());
    cleanup(&path);

    let empty = temp_path("emptyfile");
    cleanup(&empty);
    std::fs::write(&empty, Vec::<u8>::new()).unwrap();
    assert!(BufferFile::open(&empty, false).is_err());
    cleanup(&empty);
}

#[test]
fn truncate_grow_on_put() {
    let path = temp_path("grow");
    cleanup(&path);
    {
        let mut f = BufferFile::create(&path, 1019).unwrap();
        assert_eq!(f.index_count(), 0);
        f.put_buffer(5, 99, false, Some(&payload(0x77, 1019)))
            .unwrap();
        assert_eq!(f.index_count(), 6);
        f.close().unwrap();
    }
    {
        let mut f = BufferFile::open(&path, false).unwrap();
        assert_eq!(f.index_count(), 6);
        let mut buf = payload(0, 1019);
        let info = f.get_buffer(5, &mut buf).unwrap();
        assert_eq!(info.id, 99);
        assert!(!info.empty);
        assert_eq!(buf, payload(0x77, 1019));
        f.close().unwrap();
    }
    cleanup(&path);
}

#[test]
fn set_path_then_set_read_only_uses_new_path() {
    let old = temp_path("setpath-old");
    let new = temp_path("setpath-new");
    cleanup(&old);
    cleanup(&new);
    {
        let mut f = BufferFile::create(&old, 1019).unwrap();
        f.put_buffer(0, 11, false, Some(&payload(0x31, 1019)))
            .unwrap();
        std::fs::rename(&old, &new).unwrap();
        assert!(!old.exists());

        // The handle must be told where its file went; afterwards the
        // read-only transition reopens by the new path.
        f.set_path(&new).unwrap();
        assert_eq!(f.path(), new.as_path());
        assert!(f.set_read_only(true).unwrap());
        assert!(f.is_read_only());
        assert_eq!(f.path(), new.as_path());
        f.close().unwrap();
    }
    assert!(!old.exists());
    {
        let mut f = BufferFile::open(&new, true).unwrap();
        assert_eq!(f.index_count(), 1);
        let mut buf = payload(0, 1019);
        let info = f.get_buffer(0, &mut buf).unwrap();
        assert_eq!(info.id, 11);
        assert_eq!(buf, payload(0x31, 1019));
        f.close().unwrap();
    }
    cleanup(&new);
    assert!(!new.exists());
}

#[test]
fn failed_reopen_keeps_read_only_state() {
    let old = temp_path("stale-ro");
    let moved = temp_path("stale-ro-new");
    cleanup(&old);
    cleanup(&moved);
    let mut f = BufferFile::create(&old, 1019).unwrap();
    f.put_buffer(0, 1, false, Some(&payload(4, 1019))).unwrap();
    std::fs::rename(&old, &moved).unwrap();

    // No set_path: the reopen targets a name that no longer exists.
    let err = f.set_read_only(true).unwrap_err();
    assert!(!err.message().is_empty());
    // The flag must keep describing the last successful open; flipping it
    // here used to turn the caller's cleanup into "File is read-only".
    assert!(!f.is_read_only());
    // delete() reports "nothing at the old path" rather than an error.
    assert_eq!(f.delete(), Ok(false));
    cleanup(&moved);

    let ro = temp_path("stale-rw");
    let ro_moved = temp_path("stale-rw-new");
    cleanup(&ro);
    cleanup(&ro_moved);
    {
        let mut f = BufferFile::create(&ro, 1019).unwrap();
        f.put_buffer(0, 2, false, Some(&payload(5, 1019))).unwrap();
        f.close().unwrap();
    }
    let mut f = BufferFile::open(&ro, true).unwrap();
    std::fs::rename(&ro, &ro_moved).unwrap();
    let err = f.set_read_only(false).unwrap_err();
    assert!(!err.message().is_empty());
    // The writable reopen failed, so the handle is still read-only.
    assert!(f.is_read_only());
    f.close().unwrap();
    cleanup(&ro_moved);
}

#[test]
fn rename_then_get_put_delete() {
    let old = temp_path("rename-ops");
    let new = temp_path("rename-ops-new");
    cleanup(&old);
    cleanup(&new);
    let mut f = BufferFile::create(&old, 1019).unwrap();
    f.put_buffer(0, 21, false, Some(&payload(0x41, 1019)))
        .unwrap();
    std::fs::rename(&old, &new).unwrap();
    f.set_path(&new).unwrap();

    let mut buf = payload(0, 1019);
    assert_eq!(f.get_buffer(0, &mut buf).unwrap().id, 21);
    f.put_buffer(1, 22, false, Some(&payload(0x42, 1019)))
        .unwrap();
    assert_eq!(f.get_buffer(1, &mut buf).unwrap().id, 22);
    f.close().unwrap();

    // Cleanup after a rename must target the new name and succeed.
    assert!(f.delete().unwrap());
    assert!(!new.exists());
    assert!(!old.exists());
}

#[test]
fn set_path_rejects_missing_path() {
    let path = temp_path("setpath-missing");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.put_buffer(0, 31, false, Some(&payload(0x51, 1019)))
        .unwrap();
    let missing = temp_path("setpath-missing-target");
    cleanup(&missing);
    let err = f.set_path(&missing).unwrap_err();
    assert!(err.message().contains("File not found"));
    // A rejected path must not change the handle.
    assert_eq!(f.path(), path.as_path());
    let mut buf = payload(0, 1019);
    assert_eq!(f.get_buffer(0, &mut buf).unwrap().id, 31);
    f.close().unwrap();
    cleanup(&path);
}

#[test]
fn set_path_on_closed_file_is_rejected() {
    let path = temp_path("setpath-closed");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.close().unwrap();
    let err = f.set_path(&path).unwrap_err();
    assert_eq!(err.message(), "File is closed");
    cleanup(&path);
}

#[test]
fn sync_data_propagates_injected_sync_failure() {
    let path = temp_path("sync-failure");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.fail_sync_at(1);
    let error = f.sync_data().expect_err("sync failure must propagate");
    assert_eq!(error, GbfError::io("injected sync failure"));
    cleanup(&path);
}

/* ==================== LS-1 T5: incremental mirror (dedup) ==================== */

/// Overwrite `len` bytes at `offset` in the file behind the handle's back,
/// so a following `put_buffer` can only restore them by really writing.
fn corrupt_range(path: &Path, offset: u64, len: usize, byte: u8) {
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    f.seek(SeekFrom::Start(offset)).unwrap();
    f.write_all(&vec![byte; len]).unwrap();
}

fn file_range(path: &Path, offset: u64, len: usize) -> Vec<u8> {
    let all = std::fs::read(path).unwrap();
    all[offset as usize..offset as usize + len].to_vec()
}

#[test]
fn mirror_dedupe_off_never_records_or_skips() {
    let path = temp_path("mirror-off");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.mirror_dedupe = false;
    let data = payload(0x41, 1019);
    f.put_buffer(0, 7, false, Some(&data)).unwrap();
    assert!(
        f.mirrored.is_empty(),
        "a disabled mirror must not keep signatures"
    );

    // Block 0's data starts after the 1024-byte header block and the
    // 5-byte block prefix. Corrupt it externally: the only way the next
    // identical put can restore it is by actually writing.
    corrupt_range(&path, 1029, 1019, 0xEE);
    f.put_buffer(0, 7, false, Some(&data)).unwrap();
    assert_eq!(file_range(&path, 1029, 1019), data);
    assert!(f.mirrored.is_empty());
    f.close().unwrap();
    cleanup(&path);
}

#[test]
fn mirror_dedupe_skips_identical_rewrite_then_sync_clears_it() {
    let path = temp_path("mirror-skip-sync");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.mirror_dedupe = true;
    let data = payload(0x42, 1019);
    f.put_buffer(0, 7, false, Some(&data)).unwrap();
    assert!(
        !f.mirrored.is_empty(),
        "an enabled mirror must record signatures"
    );

    // Same payload at the same offset, inside the known file length:
    // skipped, so the externally corrupted bytes survive.
    corrupt_range(&path, 1029, 1019, 0xEE);
    f.put_buffer(0, 7, false, Some(&data)).unwrap();
    assert_eq!(file_range(&path, 1029, 1019), payload(0xEE, 1019));

    // A sync attempt is a durability boundary: the cache is emptied, so
    // the next identical put writes again.
    f.sync_data().unwrap();
    assert!(
        f.mirrored.is_empty(),
        "sync_data must clear the mirror cache"
    );
    f.put_buffer(0, 7, false, Some(&data)).unwrap();
    assert_eq!(file_range(&path, 1029, 1019), data);
    f.close().unwrap();
    cleanup(&path);
}

#[test]
fn mirror_dedupe_writes_when_payload_differs_or_lies_beyond_known_length() {
    let path = temp_path("mirror-differs-tail");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.mirror_dedupe = true;
    f.put_buffer(0, 7, false, Some(&payload(0x43, 1019)))
        .unwrap();

    // A different payload has a different signature: it must be written,
    // not skipped.
    corrupt_range(&path, 1029, 1019, 0xEE);
    f.put_buffer(0, 7, false, Some(&payload(0x44, 1019)))
        .unwrap();
    assert_eq!(file_range(&path, 1029, 1019), payload(0x44, 1019));

    // A signature recorded for an offset beyond the known file length
    // must never make a write skippable: the bytes are not on disk yet.
    let tail = f.file_len + 5000;
    f.mirrored.insert(tail, payload_sig(b"XYZ"));
    f.seek_to(tail).unwrap();
    f.write_all(b"XYZ").unwrap();
    assert_eq!(file_range(&path, tail, 3), b"XYZ".to_vec());
    f.close().unwrap();
    cleanup(&path);
}

#[test]
fn mirror_dedupe_truncate_drops_entries_beyond_the_new_length() {
    let path = temp_path("mirror-truncate");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.mirror_dedupe = true;
    f.put_buffer(0, 7, false, Some(&payload(0x45, 1019)))
        .unwrap();
    f.put_buffer(1, 8, false, Some(&payload(0x46, 1019)))
        .unwrap();
    // Block 1's data offset: (1 + 1) blocks of 1024, plus the 5-byte prefix.
    let block1_data = 2 * 1024 + 5;
    assert!(f.mirrored.contains_key(&block1_data));

    f.truncate(1).unwrap();
    assert_eq!(f.file_len, 2048);
    assert!(
        f.mirrored.keys().all(|off| *off < 2048),
        "no signature may survive past the truncated length: {:?}",
        f.mirrored.keys().collect::<Vec<_>>()
    );
    f.close().unwrap();
    cleanup(&path);
}

#[test]
fn close_propagates_sync_failure_without_reporting_success() {
    let path = temp_path("close-sync-failure");
    cleanup(&path);
    let mut f = BufferFile::create(&path, 1019).unwrap();
    f.put_buffer(0, 7, false, Some(&payload(3, 1019))).unwrap();
    f.set_free_indexes(&[0]).unwrap();
    f.set_param("written-before-sync", 9).unwrap();
    f.fail_sync_at(1);
    let error = f.close().expect_err("close must not swallow sync failure");
    assert_eq!(error, GbfError::io("injected sync failure"));
    assert!(
        !f.closed,
        "failed close must retain the handle for diagnosis"
    );
    assert!(f.file.is_some());
    let disk = BufferFile::open(&path, true).unwrap();
    assert_eq!(disk.get_param("written-before-sync"), Some(9));
    assert_eq!(disk.get_free_indexes(), [0]);
    drop(disk);
    // The one-shot failure is past, so the still-open handle can retry close.
    f.close().unwrap();
    assert!(f.closed);
    cleanup(&path);
}
