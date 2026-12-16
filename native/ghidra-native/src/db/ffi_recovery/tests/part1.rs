use super::*;

#[test]
fn ffi_create_read_update_params_close_and_reopen_roundtrip() {
    let file = TempFile::new("roundtrip");
    let write = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(write), GN_OK);

    let mut read = 0;
    assert_eq!(
        gn_recovery_open_read(&mut read, file.c_string().as_ptr()),
        GN_OK
    );
    let mut valid = 0;
    assert_eq!(gn_recovery_is_valid_for(read, SOURCE_ID, &mut valid), GN_OK);
    assert_eq!(valid, 1);
    assert_eq!(
        gn_recovery_is_valid_for(read, SOURCE_ID + 1, &mut valid),
        GN_OK
    );
    assert_eq!(valid, 0);
    let mut source = 0;
    let mut count = 0;
    let mut timestamp = 0;
    assert_eq!(gn_recovery_get_source_id(read, &mut source), GN_OK);
    assert_eq!(source, SOURCE_ID);
    assert_eq!(gn_recovery_get_index_count(read, &mut count), GN_OK);
    assert_eq!(count, 6);
    assert_eq!(gn_recovery_get_timestamp(read, &mut timestamp), GN_OK);
    assert!(timestamp > 0);

    let mut len = u32::MAX;
    let mut found = 0;
    assert_eq!(
        gn_recovery_get_buffer(read, 5, std::ptr::null_mut(), 0, &mut len, &mut found,),
        GN_OK
    );
    assert_eq!((len, found), (BS as u32, 1));
    let mut tiny = [0u8; 1];
    assert_eq!(
        gn_recovery_get_buffer(read, 5, tiny.as_mut_ptr(), 1, &mut len, &mut found),
        GN_OK
    );
    assert_eq!((len, found, tiny), (BS as u32, 1, [0]));
    let mut data = [0u8; BS];
    assert_eq!(
        gn_recovery_get_buffer(read, 5, data.as_mut_ptr(), BS as u32, &mut len, &mut found),
        GN_OK
    );
    assert_eq!((len, found), (BS as u32, 1));
    assert_eq!(data, [0x55; BS]);
    assert_eq!(
        gn_recovery_get_buffer(read, 2, data.as_mut_ptr(), BS as u32, &mut len, &mut found),
        GN_OK
    );
    assert_eq!((len, found), (0, 0));

    let mut bytes = 0;
    let mut names = 0;
    assert_eq!(
        gn_recovery_get_user_params(read, std::ptr::null_mut(), 0, &mut bytes, &mut names),
        GN_OK
    );
    assert_eq!((bytes, names), (11, 2));
    let mut packed = vec![0u8; bytes as usize];
    assert_eq!(
        gn_recovery_get_user_params(
            read,
            packed.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
            &mut names,
        ),
        GN_OK
    );
    assert_eq!(packed, b"zeta\0alpha\0");
    let mut value = 0;
    assert_eq!(
        gn_recovery_get_user_param(read, b"alpha\0".as_ptr().cast(), &mut value),
        GN_OK
    );
    assert_eq!(value, 7);
    assert_eq!(
        gn_recovery_get_user_param(read, b"missing\0".as_ptr().cast(), &mut value),
        GN_E_NO_SUCH_ELEMENT
    );
    assert_eq!(gn_recovery_remove_buffer(read, 5), GN_E_IO);
    assert_eq!(last_error(), "Version file is read-only");
    assert_eq!(gn_recovery_close(read, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_close(read, std::ptr::null()), GN_E_CLOSED);
    assert_eq!(gn_recovery_dispose(read), GN_OK);
    assert_eq!(
        gn_recovery_get_index_count(read, &mut count),
        GN_E_BAD_HANDLE
    );

    let mut update = 0;
    assert_eq!(
        gn_recovery_open_write(&mut update, file.c_string().as_ptr(), SOURCE_ID),
        GN_OK
    );
    assert_eq!(gn_recovery_remove_buffer(update, 5), GN_OK);
    let payload = vec![0x33; BS];
    assert_eq!(
        gn_recovery_put_buffer(update, 2, payload.as_ptr(), BS as u32),
        GN_OK
    );
    assert_eq!(gn_recovery_clear_user_params(update), GN_OK);
    assert_eq!(gn_recovery_close(update, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(update), GN_OK);

    let mut verify = 0;
    assert_eq!(
        gn_recovery_open_read(&mut verify, file.c_string().as_ptr()),
        GN_OK
    );
    assert_eq!(
        gn_recovery_get_buffer(
            verify,
            2,
            data.as_mut_ptr(),
            BS as u32,
            &mut len,
            &mut found
        ),
        GN_OK
    );
    assert_eq!(data, [0x33; BS]);
    assert_eq!(
        gn_recovery_get_buffer(
            verify,
            5,
            data.as_mut_ptr(),
            BS as u32,
            &mut len,
            &mut found
        ),
        GN_OK
    );
    assert_eq!((len, found), (0, 0));
    assert_eq!(
        gn_recovery_get_user_params(verify, std::ptr::null_mut(), 0, &mut bytes, &mut names),
        GN_OK
    );
    assert_eq!((bytes, names), (0, 0));
    assert_eq!(gn_recovery_dispose(verify), GN_OK);
}

fn packed_parameter_names(names: &[&str]) -> Vec<u8> {
    let mut packed = Vec::new();
    for name in names {
        packed.extend_from_slice(name.as_bytes());
        packed.push(0);
    }
    packed
}

#[test]
fn ffi_two_phase_enumeration_preserves_map_free_and_all_parameter_names() {
    let file = TempFile::new("enumerate");
    let handle = write_snapshot(&file);
    let reserved = CString::new("~RF.CustomReserved").unwrap();
    assert_eq!(
        gn_recovery_set_user_param(handle, reserved.as_ptr(), 42),
        GN_OK
    );
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    let mut handle = 0;
    assert_eq!(
        gn_recovery_open_read(&mut handle, file.c_string().as_ptr()),
        GN_OK
    );

    let mut count = u32::MAX;
    assert_eq!(
        gn_recovery_get_buffer_indexes(handle, std::ptr::null_mut(), 0, &mut count),
        GN_OK
    );
    assert_eq!(count, 2);
    let mut indexes = [0i32; 2];
    assert_eq!(
        gn_recovery_get_buffer_indexes(
            handle,
            indexes.as_mut_ptr(),
            indexes.len() as u32,
            &mut count
        ),
        GN_OK
    );
    assert_eq!(indexes, [1, 5], "map keys use Rust/Java bucket order");

    assert_eq!(
        gn_recovery_get_free_index_list(handle, std::ptr::null_mut(), 0, &mut count),
        GN_OK
    );
    assert_eq!(count, 2);
    let mut free = [0i32; 2];
    assert_eq!(
        gn_recovery_get_free_index_list(
            handle,
            free.as_mut_ptr(),
            free.len() as u32,
            &mut count
        ),
        GN_OK
    );
    assert_eq!(free, [0, 3], "free list retains stored order");

    let mut bytes = 0;
    assert_eq!(
        gn_recovery_get_parameter_names(
            handle,
            std::ptr::null_mut(),
            0,
            &mut bytes,
            &mut count
        ),
        GN_OK
    );
    let expected = [
        "zeta",
        "alpha",
        "~RF.VersionFile",
        "~RF.OrigBufCnt",
        "~RF.SrcIdHi",
        "~RF.SrcIdLow",
        "~RF.BufferCount",
        "~RF.CustomReserved",
        "~RF.FreeListSize",
        "~RF.FreeListIndex",
        "~RF.MapIndex",
        "~RF.TimestampHi",
        "~RF.TimestampLow",
    ];
    assert_eq!(count, expected.len() as u32);
    assert_eq!(bytes, packed_parameter_names(&expected).len() as u32);
    let mut names = vec![0u8; bytes as usize];
    assert_eq!(
        gn_recovery_get_parameter_names(
            handle,
            names.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
            &mut count
        ),
        GN_OK
    );
    assert_eq!(names, packed_parameter_names(&expected));
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
}

#[test]
fn ffi_rejects_bad_closed_stale_handles_and_null_outputs() {
    let mut out = 0;
    assert_eq!(gn_recovery_get_index_count(0, &mut out), GN_E_BAD_HANDLE);
    assert_eq!(last_error(), "bad handle");
    assert_eq!(gn_recovery_dispose(0), GN_OK);
    let cancelled_monitor = GnMonitor {
        is_cancelled: Some(cancel_immediately),
        ctx: std::ptr::null_mut(),
    };
    assert_eq!(
        gn_recovery_close(0, &cancelled_monitor),
        GN_E_BAD_HANDLE,
        "handle errors take precedence over monitor cancellation"
    );
    assert_eq!(
        gn_recovery_get_index_count(0, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(last_error(), "null out pointer");

    let file = TempFile::new("handles");
    let handle = write_snapshot(&file);
    let stale = ((handle >> 32) << 32) | ((handle as u32).wrapping_add(1) as u64);
    assert_eq!(
        gn_recovery_get_index_count(stale, &mut out),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        gn_recovery_get_index_count(handle, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_recovery_put_buffer(handle, 0, std::ptr::null(), BS as u32),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_recovery_put_buffer(handle, 0, [0u8; BS].as_ptr(), (BS - 1) as u32),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(last_error(), "Bad buffer size");
    assert_eq!(
        gn_recovery_set_free_index_list(handle, std::ptr::null(), 1),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_recovery_set_parameter_order(handle, std::ptr::null(), 1),
        GN_E_ILLEGAL_ARG
    );
    let monitor = GnMonitor {
        is_cancelled: Some(cancel_immediately),
        ctx: std::ptr::null_mut(),
    };
    assert_eq!(gn_recovery_close(handle, &monitor), GN_E_CANCELLED);
    assert_eq!(gn_recovery_get_index_count(handle, &mut out), GN_OK);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_get_index_count(handle, &mut out), GN_E_CLOSED);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_E_CLOSED);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    assert_eq!(
        gn_recovery_get_index_count(handle, &mut out),
        GN_E_BAD_HANDLE
    );
}

#[test]
fn ffi_second_call_on_recovery_handle_waits_for_the_first() {
    let file = TempFile::new("queue");
    let handle = write_snapshot(&file);
    let cell = lookup_cell(handle).unwrap();
    let guard = lock_recovery(&cell);
    let finished = Arc::new(AtomicBool::new(false));
    let finished_in_thread = Arc::clone(&finished);
    let queued = std::thread::spawn(move || {
        let mut count = 0;
        let rc = gn_recovery_get_index_count(handle, &mut count);
        finished_in_thread.store(true, Ordering::SeqCst);
        rc
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!finished.load(Ordering::SeqCst));
    drop(guard);
    assert_eq!(queued.join().unwrap(), GN_OK);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
}

#[test]
fn ffi_apply_success_reconciles_complete_populated_target_state() {
    let file = TempFile::new("apply-success");
    let snapshot = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
    let mut recovery = 0;
    assert_eq!(
        gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
        GN_OK
    );
    let bm = open_bm(1024);
    prepare_populated_bm(bm);
    let mut modified = 1;
    assert_eq!(gn_bmgr_modified_since_snapshot(bm, &mut modified), GN_OK);
    assert_eq!(modified, 1);
    assert_eq!(gn_recovery_apply(recovery, bm, std::ptr::null()), GN_OK);
    assert_bm_buffer(bm, 1, 0x11);
    assert_bm_buffer(bm, 5, 0x55);
    assert_bm_buffer(bm, 2, 0xa2);
    let mut free_len = 0;
    assert_eq!(
        gn_bmgr_get_free_indexes(bm, std::ptr::null_mut(), 0, &mut free_len),
        GN_OK
    );
    assert_eq!(free_len, 2);
    let mut free = [0i32; 2];
    assert_eq!(
        gn_bmgr_get_free_indexes(bm, free.as_mut_ptr(), 2, &mut free_len),
        GN_OK
    );
    assert_eq!(free, [0, 3]);
    let mut allocated = -1;
    let mut corrupted = 255u8;
    let mut changed = 255u8;
    let mut checkpointed = 255u8;
    let mut undo = -1;
    let mut redo = -1;
    assert_eq!(gn_bmgr_get_allocated_count(bm, &mut allocated), GN_OK);
    assert_eq!(allocated, 4);
    assert_eq!(gn_bmgr_modified_since_snapshot(bm, &mut modified), GN_OK);
    assert_eq!(modified, 0);
    assert_eq!(gn_bmgr_is_corrupted(bm, &mut corrupted), GN_OK);
    assert_eq!(corrupted, 0);
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_is_changed(bm, &mut changed),
        GN_OK
    );
    assert_eq!(changed, 0);
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_at_checkpoint(bm, &mut checkpointed),
        GN_OK
    );
    assert_eq!(checkpointed, 1);
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_get_undo_count(bm, &mut undo),
        GN_OK
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_get_redo_count(bm, &mut redo),
        GN_OK
    );
    assert_eq!((undo, redo), (0, 0));
    let mut data = vec![0u8; BS];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: BS as u32,
    };
    let mut id = -1;
    let mut empty = 1;
    let mut dirty = 0;
    assert_eq!(
        gn_bmgr_get_buffer(bm, 0, &mut buf, &mut id, &mut empty, &mut dirty),
        GN_E_IO
    );
    assert_eq!(gn_bmgr_dispose(bm), GN_OK);
    assert_eq!(gn_recovery_dispose(recovery), GN_OK);
}

#[test]
fn ffi_failed_apply_disposes_bm_after_releasing_locks() {
    let mut corrupted = 255u8;
    let file = TempFile::new("cancel");
    let snapshot = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
    let mut recovery = 0;
    assert_eq!(
        gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
        GN_OK
    );
    let bm = open_bm(1024);
    let monitor = GnMonitor {
        is_cancelled: Some(cancel_immediately),
        ctx: std::ptr::null_mut(),
    };
    assert_eq!(gn_recovery_apply(recovery, bm, &monitor), GN_E_CANCELLED);
    assert_eq!(last_error(), "cancelled");
    assert_eq!(gn_bmgr_is_corrupted(bm, &mut corrupted), GN_E_BAD_HANDLE);
    assert_eq!(gn_bmgr_dispose(bm), GN_OK);
    assert_eq!(gn_recovery_dispose(recovery), GN_OK);

    let file = TempFile::new("mismatch");
    let mut handle = 0;
    assert_eq!(
        gn_recovery_create_write(
            &mut handle,
            file.c_string().as_ptr(),
            SOURCE_ID,
            1,
            (BS - 1) as i32,
        ),
        GN_OK
    );
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    assert_eq!(
        gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
        GN_OK
    );
    let bm = open_bm(1024);
    let mut size = 0;
    assert_eq!(gn_bmgr_get_buffer_size(bm, &mut size), GN_OK);
    assert_eq!(size, BS as i32);
    assert_eq!(
        gn_recovery_apply(recovery, bm, std::ptr::null()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(last_error(), "Bad buffer size");
    assert_eq!(gn_bmgr_is_corrupted(bm, &mut corrupted), GN_E_BAD_HANDLE);
    assert_eq!(gn_bmgr_dispose(bm), GN_OK);
    assert_eq!(gn_recovery_dispose(recovery), GN_OK);
}

#[test]
fn ffi_apply_independently_rejects_java_parseable_bad_free_entry() {
    use crate::db::bfile::BufferFile;

    let file = TempFile::new("bad-free");
    let mut snapshot = 0;
    assert_eq!(
        gn_recovery_create_write(
            &mut snapshot,
            file.c_string().as_ptr(),
            SOURCE_ID,
            1,
            BS as i32,
        ),
        GN_OK
    );
    let free = [0];
    assert_eq!(
        gn_recovery_set_free_index_list(snapshot, free.as_ptr(), 1),
        GN_OK
    );
    assert_eq!(gn_recovery_close(snapshot, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
    {
        let mut raw = BufferFile::open(&file.0, false).unwrap();
        let node = raw.get_param("~RF.FreeListIndex").unwrap();
        let mut payload = vec![0u8; raw.buffer_size()];
        raw.get_buffer(node, &mut payload).unwrap();
        payload[4..8].copy_from_slice(&999i32.to_be_bytes());
        raw.put_buffer(node, node, false, Some(&payload)).unwrap();
        raw.close().unwrap();
    }
    let mut recovery = 0;
    assert_eq!(
        gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
        GN_OK,
        "the Java-compatible parser accepts the historical entry value"
    );
    let bm = open_bm(1024);
    prepare_populated_bm(bm);
    let before = bm_observable_state(bm);
    assert_eq!(gn_recovery_apply(recovery, bm, std::ptr::null()), GN_E_IO);
    assert_eq!(last_error(), "Recovery file is corrupt - bad free list");
    let mut allocated = -1;
    assert_eq!(
        gn_bmgr_get_allocated_count(bm, &mut allocated),
        GN_E_BAD_HANDLE
    );
    let mut data = vec![0u8; BS];
    let mut buf = GnBuf {
        id: 0,
        empty: 0,
        dirty: 0,
        _pad: [0; 2],
        data: data.as_mut_ptr(),
        data_len: BS as u32,
    };
    let mut ok = 0u8;
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_create_buffer(bm, &mut buf, &mut allocated),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_undo(bm, 1, &mut ok),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_redo(bm, &mut ok),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_set_max_undos(bm, 1),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        crate::db::ffi_bmgr::gn_bmgr_clear_checkpoints(bm),
        GN_E_BAD_HANDLE
    );
    assert!(before.contains("allocated=6"));
    assert!(before.contains("modified=1"));
    assert_eq!(gn_bmgr_dispose(bm), GN_OK);
    assert_eq!(gn_recovery_dispose(recovery), GN_OK);
}

#[test]
fn ffi_apply_rejects_bad_map_without_publishing_bm_state() {
    use crate::db::bfile::BufferFile;

    let file = TempFile::new("bad-map");
    let snapshot = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
    {
        let mut raw = BufferFile::open(&file.0, false).unwrap();
        let map = raw.get_param("~RF.MapIndex").unwrap();
        let mut payload = vec![0u8; raw.buffer_size()];
        raw.get_buffer(map, &mut payload).unwrap();
        // Keep the map structurally valid but make its source id disagree
        // with the stored buffer prefix. The parser must accept it; apply
        // independently rejects it before publishing any Bm state.
        payload[4..8].copy_from_slice(&2i32.to_be_bytes());
        raw.put_buffer(map, map, false, Some(&payload)).unwrap();
        raw.close().unwrap();
    }
    let mut recovery = 0;
    assert_eq!(
        gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
        GN_OK
    );
    let bm = open_bm(1024);
    prepare_populated_bm(bm);
    let before = bm_observable_state(bm);
    assert_eq!(gn_recovery_apply(recovery, bm, std::ptr::null()), GN_E_IO);
    assert_eq!(last_error(), "Recovery file is corrupt - bad buffer map");
    let mut allocated = -1;
    assert_eq!(
        gn_bmgr_get_allocated_count(bm, &mut allocated),
        GN_E_BAD_HANDLE
    );
    assert!(before.contains("allocated=6"));
    assert!(before.contains("checkpointed=1"));
    assert_eq!(gn_bmgr_dispose(bm), GN_OK);
    assert_eq!(gn_recovery_dispose(recovery), GN_OK);
}

#[test]
fn ffi_reused_slot_and_wraparound_never_alias_old_handles() {
    use crate::db::recovery::RecoveryFile;

    let file = TempFile::new("slot-reuse");
    let path = std::path::Path::new(&file.0);
    let mut table = Table::default();
    let old = table.insert(
        0,
        RecoveryFile::create(path, SOURCE_ID, 6, BS as i32, Vec::new()).unwrap(),
    );
    table.next_index = 1;
    table.slots[0].recovery = None;
    let new = table.insert(
        0,
        RecoveryFile::create(path, SOURCE_ID, 7, BS as i32, Vec::new()).unwrap(),
    );
    assert_ne!(new, old);
    assert_eq!(handle_gen(new), 2);
    assert_eq!(table.lookup(old).unwrap_err(), GN_E_BAD_HANDLE);
    let cell = table.lookup(new).unwrap();
    assert_eq!(lock_recovery(&cell).index_count(), 7);
    drop(table);

    table = Table::default();
    table.insert(
        0,
        RecoveryFile::create(path, SOURCE_ID, 6, BS as i32, Vec::new()).unwrap(),
    );
    table.slots[0].gen = u32::MAX;
    let wrapping_old = encode(0, u32::MAX);
    assert!(table.lookup(wrapping_old).is_ok());
    table.slots[0].recovery = None;
    let new = table.insert(
        0,
        RecoveryFile::create(path, SOURCE_ID, 8, BS as i32, Vec::new()).unwrap(),
    );
    assert_eq!(new, encode(0, 1));
    assert_eq!(table.lookup(wrapping_old).unwrap_err(), GN_E_BAD_HANDLE);
    assert_eq!(lock_recovery(&table.lookup(new).unwrap()).index_count(), 8);
}

#[test]
fn ffi_constructor_validity_and_failed_constructors_publish_no_handle() {
    use crate::db::bfile::BufferFile;

    let file = TempFile::new("validity");
    let mut handle = u64::MAX;
    assert_eq!(
        gn_recovery_create_write(
            &mut handle,
            file.c_string().as_ptr(),
            SOURCE_ID,
            6,
            BS as i32
        ),
        GN_OK
    );
    let mut valid = -1;
    assert_eq!(
        gn_recovery_is_valid_for(handle, SOURCE_ID, &mut valid),
        GN_OK
    );
    assert_eq!(valid, 0);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    let mut read = 0;
    assert_eq!(
        gn_recovery_open_read(&mut read, file.c_string().as_ptr()),
        GN_OK
    );
    assert_eq!(gn_recovery_is_valid_for(read, SOURCE_ID, &mut valid), GN_OK);
    assert_eq!(valid, 1);
    assert_eq!(gn_recovery_dispose(read), GN_OK);

    // Produce a structurally complete but explicitly invalid snapshot.
    {
        let mut raw = BufferFile::open(&file.0, false).unwrap();
        raw.set_param("~RF.OrigBufCnt", 0).unwrap();
        raw.close().unwrap();
    }
    assert_eq!(
        gn_recovery_open_read(&mut read, file.c_string().as_ptr()),
        GN_OK
    );
    assert_eq!(gn_recovery_is_valid_for(read, SOURCE_ID, &mut valid), GN_OK);
    assert_eq!(valid, 0);
    assert_eq!(gn_recovery_dispose(read), GN_OK);
    let mut rejected = u64::MAX;
    assert_eq!(
        gn_recovery_open_write(&mut rejected, file.c_string().as_ptr(), SOURCE_ID),
        GN_E_IO
    );
    assert_eq!(rejected, u64::MAX);
    assert_eq!(
        gn_recovery_get_index_count(rejected, &mut valid),
        GN_E_BAD_HANDLE
    );

    {
        let mut raw = BufferFile::open(&file.0, false).unwrap();
        raw.set_param("~RF.OrigBufCnt", 1).unwrap();
        raw.close().unwrap();
    }
    let mut update = 0;
    assert_eq!(
        gn_recovery_open_write(&mut update, file.c_string().as_ptr(), SOURCE_ID),
        GN_OK
    );
    assert_eq!(gn_recovery_dispose(update), GN_OK);
    rejected = u64::MAX;
    assert_eq!(
        gn_recovery_open_write(&mut rejected, file.c_string().as_ptr(), SOURCE_ID + 1),
        GN_E_IO
    );
    assert_eq!(rejected, u64::MAX);
    assert_eq!(
        gn_recovery_get_index_count(rejected, &mut valid),
        GN_E_BAD_HANDLE
    );
    let mut verify = 0;
    assert_eq!(
        gn_recovery_open_read(&mut verify, file.c_string().as_ptr()),
        GN_OK
    );
    assert_eq!(
        gn_recovery_is_valid_for(verify, SOURCE_ID, &mut valid),
        GN_OK
    );
    assert_eq!(valid, 1);
    assert_eq!(gn_recovery_dispose(verify), GN_OK);
}

#[test]
fn ffi_failed_constructors_never_publish_their_sentinel_output() {
    let file = TempFile::new("constructor-failures");
    let path = file.c_string();
    let missing = CString::new(format!("{}.missing", file.0.display())).unwrap();
    let mut out = u64::MAX;
    assert_eq!(
        gn_recovery_create_write(&mut out, path.as_ptr(), SOURCE_ID, -1, BS as i32),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(out, u64::MAX);
    let mut count = 0;
    assert_eq!(
        gn_recovery_get_index_count(out, &mut count),
        GN_E_BAD_HANDLE
    );
    assert_eq!(
        gn_recovery_create_write(&mut out, path.as_ptr(), SOURCE_ID, 6, 0),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(out, u64::MAX);
    assert_eq!(gn_recovery_open_read(&mut out, missing.as_ptr()), GN_E_IO);
    assert_eq!(out, u64::MAX);
    let mut source = 0;
    assert_eq!(gn_recovery_get_source_id(out, &mut source), GN_E_BAD_HANDLE);
    assert_eq!(gn_recovery_open_read(&mut out, path.as_ptr()), GN_E_IO);
    assert_eq!(out, u64::MAX);
    assert_eq!(gn_recovery_dispose(out), GN_OK);
}

#[test]
fn ffi_queued_getter_and_apply_revalidate_after_concurrent_close() {
    for apply in [false, true] {
        let file = TempFile::new(if apply {
            "queued-apply"
        } else {
            "queued-getter"
        });
        let snapshot = create_snapshot(&file);
        assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
        let mut recovery = 0;
        assert_eq!(
            gn_recovery_open_read(&mut recovery, file.c_string().as_ptr()),
            GN_OK
        );
        let bm = open_bm(1024);
        let cell = lookup_cell(recovery).unwrap();
        let guard = lock_recovery(&cell);
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let gate = lookup_gate();
            tx.send(Arc::clone(&gate)).unwrap();
            let mut out = -1;
            let rc = if apply {
                gn_recovery_apply(recovery, bm, std::ptr::null())
            } else {
                gn_recovery_get_index_count(recovery, &mut out)
            };
            (rc, out)
        });
        let gate = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        await_lookup(&gate);
        let closer = std::thread::spawn(move || gn_recovery_close(recovery, std::ptr::null()));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !read_handles().slots[slot_index(recovery) as usize].closed {
            assert!(
                std::time::Instant::now() < deadline,
                "close did not mark the slot"
            );
            std::thread::yield_now();
        }
        release_lookup(&gate);
        drop(guard);
        assert_eq!(closer.join().unwrap(), GN_OK);
        let (rc, out) = worker.join().unwrap();
        assert_eq!(rc, GN_E_CLOSED);
        if !apply {
            assert_eq!(out, -1);
        }
        let mut corrupted = 255u8;
        assert_eq!(gn_bmgr_is_corrupted(bm, &mut corrupted), GN_OK);
        assert_eq!(
            corrupted, 0,
            "source close must not poison a healthy target"
        );
        assert_eq!(gn_bmgr_dispose(bm), GN_OK);
        assert_eq!(gn_recovery_dispose(recovery), GN_OK);
    }
}

#[test]
fn ffi_cancellable_close_checks_during_map_finalization_and_remains_retryable() {
    let file = TempFile::new("close-cancel-finalization");
    let handle = write_snapshot(&file);
    let checks = AtomicUsize::new(0);
    let monitor = GnMonitor {
        is_cancelled: Some(cancel_on_second_check),
        ctx: &checks as *const AtomicUsize as *mut c_void,
    };
    assert_eq!(
        gn_recovery_close_cancellable(handle, &monitor),
        GN_E_CANCELLED
    );
    assert_eq!(last_error(), "cancelled");
    assert_eq!(checks.load(Ordering::SeqCst), 2);
    let mut count = -1;
    assert_eq!(gn_recovery_get_index_count(handle, &mut count), GN_OK);
    assert_eq!(count, 6);
    assert_eq!(
        gn_recovery_close_cancellable(handle, std::ptr::null()),
        GN_OK
    );
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
}
