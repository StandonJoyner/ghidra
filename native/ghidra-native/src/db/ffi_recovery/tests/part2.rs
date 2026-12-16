use super::*;

#[test]
fn ffi_failed_close_sync_remains_retryable_and_handle_errors_precede_cancellation() {
    let file = TempFile::new("close-sync");
    let handle = write_snapshot(&file);
    lookup_cell(handle)
        .unwrap()
        .lock()
        .unwrap()
        .fail_close_sync_at(2);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_E_IO);
    assert_eq!(last_error(), "injected sync failure");
    let mut count = -1;
    assert_eq!(gn_recovery_get_index_count(handle, &mut count), GN_OK);
    assert_eq!(count, 6);
    assert_eq!(gn_recovery_close(handle, std::ptr::null()), GN_OK);
    let monitor = GnMonitor {
        is_cancelled: Some(cancel_immediately),
        ctx: std::ptr::null_mut(),
    };
    assert_eq!(gn_recovery_close(handle, &monitor), GN_E_CLOSED);
    let stale = encode(slot_index(handle), handle_gen(handle).wrapping_add(1));
    assert_eq!(gn_recovery_close(stale, &monitor), GN_E_BAD_HANDLE);
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
    let mut verify = 0;
    assert_eq!(
        gn_recovery_open_read(&mut verify, file.c_string().as_ptr()),
        GN_OK
    );
    let mut valid = 0;
    assert_eq!(
        gn_recovery_is_valid_for(verify, SOURCE_ID, &mut valid),
        GN_OK
    );
    assert_eq!(valid, 1);
    assert_eq!(gn_recovery_dispose(verify), GN_OK);
}

#[test]
fn ffi_argument_table_checks_every_export_and_thread_local_error() {
    let file = TempFile::new("arguments");
    let path = file.c_string();
    let handle = write_snapshot(&file);
    let payload = [0x55u8; BS];
    let oversized = [0x55u8; BS + 1];
    let alpha = CString::new("alpha").unwrap();
    let mut cases: Vec<(&str, i32, Box<dyn FnOnce() -> i32>)> = vec![
        (
            "create null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                gn_recovery_create_write(
                    std::ptr::null_mut(),
                    path.as_ptr(),
                    SOURCE_ID,
                    6,
                    BS as i32,
                )
            }),
        ),
        (
            "create null path",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_create_write(&mut h, std::ptr::null(), SOURCE_ID, 6, BS as i32)
            }),
        ),
        (
            "create negative count",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_create_write(&mut h, path.as_ptr(), SOURCE_ID, -1, BS as i32)
            }),
        ),
        (
            "create zero size",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_create_write(&mut h, path.as_ptr(), SOURCE_ID, 6, 0)
            }),
        ),
        (
            "create small size",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_create_write(&mut h, path.as_ptr(), SOURCE_ID, 6, 506)
            }),
        ),
        (
            "create huge size",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_create_write(&mut h, path.as_ptr(), SOURCE_ID, 6, i32::MAX)
            }),
        ),
        (
            "open write null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_open_write(std::ptr::null_mut(), path.as_ptr(), SOURCE_ID)),
        ),
        (
            "open write null path",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_open_write(&mut h, std::ptr::null(), SOURCE_ID)
            }),
        ),
        (
            "open read null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_open_read(std::ptr::null_mut(), path.as_ptr())),
        ),
        (
            "open read null path",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut h = 0;
                gn_recovery_open_read(&mut h, std::ptr::null())
            }),
        ),
        (
            "valid null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_is_valid_for(handle, SOURCE_ID, std::ptr::null_mut())),
        ),
        (
            "timestamp null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_get_timestamp(handle, std::ptr::null_mut())),
        ),
        (
            "source null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_get_source_id(handle, std::ptr::null_mut())),
        ),
        (
            "count null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_get_index_count(handle, std::ptr::null_mut())),
        ),
        (
            "negative index count",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_set_index_count(handle, -1)),
        ),
        (
            "free null list",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_set_free_index_list(handle, std::ptr::null(), 1)),
        ),
        (
            "free negative id",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_set_free_index_list(handle, [-1].as_ptr(), 1)),
        ),
        (
            "free empty null list",
            GN_OK,
            Box::new(|| gn_recovery_set_free_index_list(handle, std::ptr::null(), 0)),
        ),
        (
            "put null data",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_put_buffer(handle, 1, std::ptr::null(), BS as u32)),
        ),
        (
            "put negative id",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_put_buffer(handle, -1, payload.as_ptr(), BS as u32)),
        ),
        (
            "put under size",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_put_buffer(handle, 1, payload.as_ptr(), (BS - 1) as u32)),
        ),
        (
            "put exact size",
            GN_OK,
            Box::new(|| gn_recovery_put_buffer(handle, 1, payload.as_ptr(), BS as u32)),
        ),
        (
            "put over size",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_put_buffer(handle, 1, oversized.as_ptr(), (BS + 1) as u32)),
        ),
        (
            "get null len",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                gn_recovery_get_buffer(
                    handle,
                    1,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            }),
        ),
        (
            "get null found",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut len = 0;
                gn_recovery_get_buffer(
                    handle,
                    1,
                    std::ptr::null_mut(),
                    0,
                    &mut len,
                    std::ptr::null_mut(),
                )
            }),
        ),
        (
            "get negative id",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut len = 0;
                let mut found = 0;
                gn_recovery_get_buffer(
                    handle,
                    -1,
                    std::ptr::null_mut(),
                    0,
                    &mut len,
                    &mut found,
                )
            }),
        ),
        (
            "remove negative id",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_remove_buffer(handle, -1)),
        ),
        (
            "params null bytes",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                gn_recovery_get_user_params(
                    handle,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            }),
        ),
        (
            "params null count",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut bytes = 0;
                gn_recovery_get_user_params(
                    handle,
                    std::ptr::null_mut(),
                    0,
                    &mut bytes,
                    std::ptr::null_mut(),
                )
            }),
        ),
        (
            "param null name",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                let mut value = 0;
                gn_recovery_get_user_param(handle, std::ptr::null(), &mut value)
            }),
        ),
        (
            "param null out",
            GN_E_ILLEGAL_ARG,
            Box::new(|| {
                gn_recovery_get_user_param(handle, alpha.as_ptr(), std::ptr::null_mut())
            }),
        ),
        (
            "set param null name",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_set_user_param(handle, std::ptr::null(), 1)),
        ),
        (
            "order null list",
            GN_E_ILLEGAL_ARG,
            Box::new(|| gn_recovery_set_parameter_order(handle, std::ptr::null(), 1)),
        ),
        (
            "order empty null list",
            GN_OK,
            Box::new(|| gn_recovery_set_parameter_order(handle, std::ptr::null(), 0)),
        ),
        (
            "apply bad recovery",
            GN_E_BAD_HANDLE,
            Box::new(|| gn_recovery_apply(0, 0, std::ptr::null())),
        ),
        (
            "apply bad bm",
            GN_E_BAD_HANDLE,
            Box::new(|| gn_recovery_apply(handle, 0, std::ptr::null())),
        ),
    ];
    for (name, expected, call) in cases.drain(..) {
        assert_eq!(call(), expected, "{name}");
        assert!(
            !last_error().is_empty(),
            "{name} must set thread-local error"
        );
    }
    assert_eq!(gn_recovery_dispose(handle), GN_OK);
}

#[test]
fn ffi_user_params_undersized_probe_is_no_touch_and_empty_result_is_exact() {
    let file = TempFile::new("param-probe");
    let snapshot = create_snapshot(&file);
    assert_eq!(gn_recovery_dispose(snapshot), GN_OK);
    let mut read = 0;
    assert_eq!(
        gn_recovery_open_read(&mut read, file.c_string().as_ptr()),
        GN_OK
    );
    let mut bytes = 0;
    let mut count = 0;
    let mut packed = [0xa5u8; 12];
    assert_eq!(
        gn_recovery_get_user_params(
            read,
            packed.as_mut_ptr().cast(),
            10,
            &mut bytes,
            &mut count
        ),
        GN_OK
    );
    assert_eq!((bytes, count), (11, 2));
    assert_eq!(packed, [0xa5; 12]);
    assert_eq!(gn_recovery_clear_user_params(read), GN_E_IO);
    assert_eq!(gn_recovery_dispose(read), GN_OK);
    let mut update = 0;
    assert_eq!(
        gn_recovery_open_write(&mut update, file.c_string().as_ptr(), SOURCE_ID),
        GN_OK
    );
    assert_eq!(gn_recovery_clear_user_params(update), GN_OK);
    assert_eq!(gn_recovery_close(update, std::ptr::null()), GN_OK);
    assert_eq!(gn_recovery_dispose(update), GN_OK);
    assert_eq!(
        gn_recovery_open_read(&mut read, file.c_string().as_ptr()),
        GN_OK
    );
    assert_eq!(
        gn_recovery_get_user_params(
            read,
            packed.as_mut_ptr().cast(),
            0,
            &mut bytes,
            &mut count
        ),
        GN_OK
    );
    assert_eq!((bytes, count), (0, 0));
    assert_eq!(packed, [0xa5; 12]);
    assert_eq!(gn_recovery_dispose(read), GN_OK);
}
