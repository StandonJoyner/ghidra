use super::*;

#[test]
fn inst_get_missing_found_zero() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]); // INT, BYTE
    let mut out = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(t, 100, &mut out) }, 0);
    assert_eq!((out.found, out.proto_id, out.flags), (0, 0, 0));
}

#[test]
fn inst_get_decodes_row() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    let mut body = 42i32.to_be_bytes().to_vec();
    body.push(0xA5);
    put(t, 100, &body);
    let mut out = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(t, 100, &mut out) }, 0);
    assert_eq!(
        (out.key, out.found, out.proto_id, out.flags),
        (100, 1, 42, 0xA5)
    );
}

#[test]
fn inst_boundary_direction_and_inclusive() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    for k in [10i64, 20, 30] {
        let mut b = (k as i32).to_be_bytes().to_vec();
        b.push(0);
        put(t, k, &b);
    }
    let mut o = empty_inst(0);
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 25, 1, 0, &mut o) },
        0
    );
    assert_eq!((o.key, o.found), (30, 1));
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 30, 0, 0, &mut o) },
        0
    );
    assert_eq!(o.found, 0);
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 25, 1, 1, &mut o) },
        0
    );
    assert_eq!((o.key, o.found), (20, 1));
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, 10, 20, 100, 1, 1, &mut o) },
        0
    );
    assert_eq!(o.key, 20);
}

/// DA126: the stateless merge page walks inst/data/projection streams
/// in (key, rank) order, resumes strictly after the last emitted row,
/// refuses a stale projection generation, and degrades to the two
/// table streams when `bm` is 0.
#[test]
fn unit_merge_page_merges_tables_and_projection() {
    use crate::db::ffi_mem::{
        gn_mem_attach, gn_mem_initialized_generation, gn_mem_set_block_addr,
        gn_mem_set_span_keys, GnMemSpanKey, GnMemSub,
    };
    let bm = open_bmgr();
    let inst = open_table(bm, &[2, 0]);
    let data = open_table(bm, &[3]);
    for (key, proto, flags) in [(100i64, 7i32, 0x40u8), (130, 8, 0)] {
        let mut body = proto.to_be_bytes().to_vec();
        body.push(flags);
        put(inst, key, &body);
    }
    put(data, 100, &55i64.to_be_bytes());
    put(data, 120, &56i64.to_be_bytes());
    // One Buffer span (served) + one Uninitialized span (skipped),
    // keys 100..164 and 164..180, perm 5 (read+execute).
    let subs = [
        GnMemSub {
            kind: 2,
            chain_id: -1,
            byte_len: 64,
            block_offset: 0,
            chain_base: 0,
        },
        GnMemSub {
            kind: 3,
            chain_id: -1,
            byte_len: 16,
            block_offset: 64,
            chain_base: 0,
        },
    ];
    assert_eq!(unsafe { gn_mem_attach(bm, 1, subs.as_ptr(), 2) }, 0);
    assert_eq!(unsafe { gn_mem_set_block_addr(bm, 1, 0, 0, 5) }, 0);
    let keys = [
        GnMemSpanKey {
            key_lo: 100,
            key_hi: 164,
        },
        GnMemSpanKey {
            key_lo: 164,
            key_hi: 180,
        },
    ];
    assert_eq!(unsafe { gn_mem_set_span_keys(bm, 1, keys.as_ptr(), 2) }, 0);
    let mut gen = 0u64;
    assert_eq!(unsafe { gn_mem_initialized_generation(bm, &mut gen) }, 0);

    let page = |bm: u64,
                resume_key: i64,
                resume_rank: u8,
                expected: u64,
                cap: i32|
     -> (i32, Vec<(i64, u8, i64, u8)>, u8, i64, u8) {
        let mut out = [GnCodeUnitRow {
            key: 0,
            ref_id: 0,
            kind: 0,
            flags: 0,
            _pad: [0; 6],
        }; 8];
        let (mut count, mut more, mut next_key, mut next_rank) = (0i32, 0u8, 0i64, 0u8);
        let rc = unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                200,
                resume_key,
                resume_rank,
                expected,
                out.as_mut_ptr(),
                cap,
                &mut count,
                &mut more,
                &mut next_key,
                &mut next_rank,
            )
        };
        let rows = out[..count.max(0) as usize]
            .iter()
            .map(|r| (r.key, r.kind, r.ref_id, r.flags))
            .collect();
        (rc, rows, more, next_key, next_rank)
    };

    let (rc, rows, more, nk, nr) = page(bm, 0, code::MERGE_RESUME_START, gen, 3);
    assert_eq!(rc, 0);
    assert_eq!(
        rows,
        [(100, 0, 7, 0x40), (100, 1, 55, 0), (100, 2, 5, 0)],
        "tie at 100 orders inst < data < memory"
    );
    assert_eq!((more, nk, nr), (1, 100, 2));

    let (rc, rows, more, _, _) = page(bm, nk, nr, gen, 8);
    assert_eq!(rc, 0);
    assert_eq!(rows, [(120, 1, 56, 0), (130, 0, 8, 0)]);
    assert_eq!(more, 0);

    // A stale generation refuses rather than serving a torn merge.
    let (rc, _, _, _, _) = page(bm, 0, code::MERGE_RESUME_START, gen + 999, 8);
    assert_ne!(rc, 0, "generation mismatch must refuse");

    // bm == 0: table streams only, no memory rows.
    let (rc, rows, more, _, _) = page(0, 0, code::MERGE_RESUME_START, u64::MAX, 8);
    assert_eq!(rc, 0);
    assert_eq!(
        rows,
        [
            (100, 0, 7, 0x40),
            (100, 1, 55, 0),
            (120, 1, 56, 0),
            (130, 0, 8, 0)
        ]
    );
    assert_eq!(more, 0);

    // Reversed bounds are illegal, not an empty page.
    let mut row = GnCodeUnitRow {
        key: 0,
        ref_id: 0,
        kind: 0,
        flags: 0,
        _pad: [0; 6],
    };
    let (mut c, mut m, mut k, mut r) = (0i32, 0u8, 0i64, 0u8);
    assert_ne!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                200,
                0,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                &mut row,
                1,
                &mut c,
                &mut m,
                &mut k,
                &mut r,
            )
        },
        0
    );
}

#[test]
fn data_get_and_malformed_body_reports_reason() {
    let bm = open_bmgr();
    let t = open_table(bm, &[3]); // LONG
    put(t, 5, &77i64.to_be_bytes());
    let mut o = empty_data(0);
    assert_eq!(unsafe { gn_code_data_get(t, 5, &mut o) }, 0);
    assert_eq!((o.found, o.datatype_id), (1, 77));

    // A variable-length schema lets the test store a corrupt 4-byte body
    // that the write path would otherwise reject; the decoder still fails.
    let bad = open_table(bm, &[4]); // STRING
    put(bad, 6, &[0u8; 4]);
    assert_eq!(unsafe { gn_code_data_get(bad, 6, &mut o) }, -1);
    let message = last_error();
    assert!(message.contains("Data"), "{message}");
    assert!(message.contains("key 6"), "{message}");
}

#[test]
fn comment_get_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]); // five STRING
                                              // Captured from db.DBRecord.write: null, "", "中", "a", null.
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let mut meta = empty_comment(0);
    let mut bytes = [0u8; 64];
    let (mut used, mut required) = (0i32, 0i32);
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                bytes.as_mut_ptr(),
                64,
                &mut used,
                &mut required,
            )
        },
        0
    );
    assert_eq!(meta.found, 1);
    assert_eq!((meta.eol_len, meta.pre_len, meta.post_len), (-1, 0, 3));
    assert_eq!((meta.plate_len, meta.repeat_len), (1, -1));
    assert_eq!(
        &bytes[meta.post_off as usize..(meta.post_off + 3) as usize],
        "中".as_bytes()
    );
    assert_eq!(
        &bytes[meta.plate_off as usize..(meta.plate_off + 1) as usize],
        b"a"
    );
    assert_eq!(used, 4);
}

#[test]
fn comment_get_small_buffer_reports_required() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let mut meta = empty_comment(0);
    let mut bytes = [0u8; 1];
    let (mut used, mut required) = (0i32, 0i32);
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                bytes.as_mut_ptr(),
                1,
                &mut used,
                &mut required,
            )
        },
        -9
    );
    assert_eq!((meta.found, used, required), (0, 0, 4));

    let mut big = [0u8; 4];
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                big.as_mut_ptr(),
                4,
                &mut used,
                &mut required,
            )
        },
        0
    );
    assert_eq!((meta.found, used), (1, 4));
}

#[test]
fn bad_handle_and_null_out() {
    let mut o = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(0, 1, &mut o) }, -100);
    assert_eq!(unsafe { gn_code_inst_get(1, 1, std::ptr::null_mut()) }, -4);
}


#[test]
fn inst_iter_multi_range_no_dup_miss() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=40);
    let ranges = [10i64, 20, 21, 30, 31, 40];
    let mut cur = 0u64;
    let rc = unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 3, &mut cur) };
    assert_eq!(rc, 0, "open failed: {}", last_error());
    assert_eq!(drain_inst(cur, 4), (10..=40).collect::<Vec<_>>());
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
}

#[test]
fn inst_iter_disjoint_ranges() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=30);
    let ranges = [10i64, 12, 20, 22];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 2, &mut cur) },
        0
    );
    assert_eq!(drain_inst(cur, 2), vec![10, 11, 12, 20, 21, 22]);
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
}

#[test]
fn inst_iter_close_is_idempotent_and_bad_family_rejected() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=10);
    let ranges = [10i64, 10];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);

    let mut arr = [empty_inst(0); 1];
    let (mut n, mut more) = (1i32, 0u8);
    assert_eq!(
        unsafe { gn_code_inst_iter_next(cur, arr.as_mut_ptr(), 1, &mut n, &mut more) },
        -100
    );
    assert_eq!(unsafe { gn_code_cursor_close((0x01u64 << 56) | 1) }, -100);
}

#[test]
fn generic_cursor_page_returns_raw_envelope() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=10);
    let ranges = [10i64, 10];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut raw = [0u8; 64];
    let mut used = 0i32;
    let mut count = 4i32;
    let mut more = 0u8;
    assert_eq!(
        unsafe {
            gn_code_cursor_page(cur, raw.as_mut_ptr(), 64, &mut used, &mut count, &mut more)
        },
        0
    );
    assert_eq!((count, more), (1, 0));
    assert_eq!(i64::from_be_bytes(raw[0..8].try_into().unwrap()), 10);
    assert_eq!(i32::from_be_bytes(raw[8..12].try_into().unwrap()), 5);
    assert_eq!(used, 17);
    assert_eq!(unsafe { gn_code_cursor_close(cur) }, 0);
}

#[test]
fn comment_iter_carries_bytes_and_null() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let ranges = [1i64, 1];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_comment_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = [empty_comment(0); 4];
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (4i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                4,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!(
        (meta[0].eol_len, meta[0].pre_len, meta[0].post_len),
        (-1, 0, 3)
    );
    assert_eq!((meta[0].plate_len, meta[0].repeat_len), (1, -1));
    assert_eq!(
        &bytes[meta[0].post_off as usize..(meta[0].post_off + 3) as usize],
        "中".as_bytes()
    );
    assert_eq!(used, 4);

    n = 1;
    let (mut d_used, mut d_required, mut d_more) = (0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                4,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut d_used,
                &mut d_required,
                &mut d_more,
            )
        },
        0
    );
    assert_eq!((n, d_more), (0, 0));
    assert_eq!(unsafe { gn_code_comment_iter_close(cur) }, 0);
}

#[test]
fn comment_iter_buffer_too_small_does_not_advance() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let ranges = [1i64, 1];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_comment_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = [empty_comment(0); 1];
    let mut small = [0u8; 1];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                small.as_mut_ptr(),
                1,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        -9
    );
    assert_eq!((n, used, required, more), (0, 0, 4, 1));

    n = 1;
    let mut big = [0u8; 4];
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                big.as_mut_ptr(),
                4,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, used), (1, 4));

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                big.as_mut_ptr(),
                4,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_comment_iter_close(cur) }, 0);
}

#[test]
fn proto_iter_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[5, 3, 6]); // BINARY, LONG, BOOLEAN
                                        // Captured from db.DBRecord.write: {DE,AD}, 0x1000, true.
    put(
        t,
        7,
        &[0, 0, 0, 2, 0xde, 0xad, 0, 0, 0, 0, 0, 0, 0x10, 0, 1],
    );

    let ranges = [7i64, 7];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_proto_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = empty_proto(0);
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_proto_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!((meta.proto_id, meta.address, meta.found), (7, 0x1000, 1));
    assert_eq!(meta.in_delay_slot, 1);
    assert_eq!(&bytes[..2], &[0xde, 0xad]);

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_proto_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_proto_iter_close(cur) }, 0);
}

#[test]
fn context_iter_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4]);
    put(t, 3, &[0, 0, 0, 3, b'a', b'b', b'c']);

    let ranges = [3i64, 3];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_context_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = empty_context(0);
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_context_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!((meta.key, meta.len, meta.found), (3, 3, 1));
    assert_eq!(&bytes[meta.off as usize..(meta.off + 3) as usize], b"abc");

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_context_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_context_iter_close(cur) }, 0);
}
