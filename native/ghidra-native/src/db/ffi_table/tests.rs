use super::super::ffi_bmgr::gn_bmgr_open;
use super::*;
use std::ffi::{c_void, CStr};

use crate::db::ffi_bfile::GnMonitor;

const GN_E_CLOSED: i32 = -3;
const GN_E_CANCELLED: i32 = -6;
const GN_E_BAD_HANDLE: i32 = -100;

fn last_error() -> String {
    unsafe { CStr::from_ptr(crate::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn open_bmgr() -> u64 {
    let mut handle = 0u64;
    let rc = gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut handle);
    assert_eq!(rc, GN_OK, "bmgr open failed: {}", last_error());
    assert_ne!(handle, 0);
    handle
}

fn open_table(bm: u64, root: i32, field_types: &[u8]) -> u64 {
    let mut handle = 0u64;
    let rc = gn_table_open(
        bm,
        root,
        3,
        0,
        field_types.as_ptr(),
        field_types.len() as i32,
        &mut handle,
    );
    assert_eq!(rc, GN_OK, "table open failed: {}", last_error());
    assert_ne!(handle, 0);
    handle
}

fn put(table: u64, key: i64, body: &[u8]) -> (i32, i32, u8) {
    let mut root = -99i32;
    let mut inserted = 9u8;
    let rc = gn_table_put(
        table,
        key,
        body.as_ptr(),
        body.len() as i32,
        &mut root,
        &mut inserted,
    );
    (rc, root, inserted)
}

fn get(table: u64, key: i64, cap: usize) -> (i32, i32, u8, Vec<u8>) {
    let mut body = vec![0xAAu8; cap];
    let mut len = -5i32;
    let mut found = 9u8;
    let rc = gn_table_get(
        table,
        key,
        body.as_mut_ptr(),
        cap as i32,
        &mut len,
        &mut found,
    );
    (rc, len, found, body)
}

fn has(table: u64, key: i64) -> (i32, u8) {
    let mut found = 9u8;
    let rc = gn_table_has(table, key, &mut found);
    (rc, found)
}

fn delete(table: u64, key: i64) -> (i32, i32, u8) {
    let mut root = -99i32;
    let mut deleted = 9u8;
    let rc = gn_table_delete(table, key, &mut root, &mut deleted);
    (rc, root, deleted)
}

/// One `gn_table_iter_*` page as seen by the caller.
struct PageView {
    rc: i32,
    bytes: i32,
    count: i32,
    has_more: u8,
    buffer: Vec<u8>,
    entries: Vec<(i64, Vec<u8>)>,
}

impl PageView {
    fn keys(&self) -> Vec<i64> {
        self.entries.iter().map(|(key, _)| *key).collect()
    }

    fn bodies(&self) -> Vec<&[u8]> {
        self.entries
            .iter()
            .map(|(_, body)| body.as_slice())
            .collect()
    }
}

fn decode_entries(bytes: &[u8], count: i32) -> Vec<(i64, Vec<u8>)> {
    let mut entries = Vec::new();
    let mut at = 0usize;
    for _ in 0..count {
        assert!(
            at + 12 <= bytes.len(),
            "truncated page entry header at {at} of {}",
            bytes.len()
        );
        let key = i64::from_be_bytes(bytes[at..at + 8].try_into().expect("key bytes"));
        let body_len =
            i32::from_be_bytes(bytes[at + 8..at + 12].try_into().expect("length bytes"));
        assert!(body_len >= 0, "negative body length in page");
        let body_len = body_len as usize;
        assert!(
            at + 12 + body_len <= bytes.len(),
            "truncated page entry body at {at} of {}",
            bytes.len()
        );
        entries.push((key, bytes[at + 12..at + 12 + body_len].to_vec()));
        at += 12 + body_len;
    }
    assert_eq!(at, bytes.len(), "page must be fully consumed");
    entries
}

fn page_from(rc: i32, buffer: Vec<u8>, bytes: i32, count: i32, has_more: u8) -> PageView {
    let entries = if rc == GN_OK && bytes > 0 {
        decode_entries(&buffer[..bytes as usize], count)
    } else {
        Vec::new()
    };
    assert_eq!(entries.len() as i32, if rc == GN_OK { count } else { 0 });
    PageView {
        rc,
        bytes,
        count,
        has_more,
        buffer,
        entries,
    }
}

fn iter_first_page(
    table: u64,
    min: i64,
    max: i64,
    start: i64,
    inclusive: u8,
    direction: u8,
    cap: usize,
) -> (u64, PageView) {
    let mut page = vec![0xAAu8; cap];
    let mut bytes = -5i32;
    let mut count = -5i32;
    let mut has_more = 9u8;
    let mut cursor = 0u64;
    let rc = gn_table_iter_open(
        table,
        min,
        max,
        start,
        inclusive,
        direction,
        page.as_mut_ptr(),
        cap as i32,
        &mut bytes,
        &mut count,
        &mut has_more,
        &mut cursor,
    );
    (cursor, page_from(rc, page, bytes, count, has_more))
}

fn iter_page(cursor: u64, direction: u8, cap: usize) -> PageView {
    let mut page = vec![0xAAu8; cap];
    let mut bytes = -5i32;
    let mut count = -5i32;
    let mut has_more = 9u8;
    let rc = gn_table_iter_next_page(
        cursor,
        direction,
        page.as_mut_ptr(),
        cap as i32,
        &mut bytes,
        &mut count,
        &mut has_more,
    );
    page_from(rc, page, bytes, count, has_more)
}

unsafe extern "C" fn cancel(_ctx: *mut c_void) -> i32 {
    1
}

unsafe extern "C" fn cancel_on_second_check(ctx: *mut c_void) -> i32 {
    let checks = &mut *(ctx as *mut std::cell::Cell<u32>);
    checks.set(checks.get() + 1);
    i32::from(checks.get() >= 2)
}

#[test]
fn open_get_put_has_delete_roundtrip() {
    let bm = open_bmgr();
    // One variable-length column (STRING_TYPE) so any body length is legal.
    let table = open_table(bm, -1, &[4]);

    let (rc, len, found, _) = get(table, 5, 32);
    assert_eq!(rc, GN_OK);
    assert_eq!(len, 0, "a missing key reports length 0");
    assert_eq!(found, 0);
    assert_eq!(has(table, 5), (GN_OK, 0));

    let (rc, root, inserted) = put(table, 5, b"hello");
    assert_eq!(rc, GN_OK, "put failed: {}", last_error());
    assert_eq!(inserted, 1);
    assert_eq!(root, 7);

    let (rc, len, found, body) = get(table, 5, 32);
    assert_eq!(rc, GN_OK);
    assert_eq!((len, found), (5, 1));
    assert_eq!(&body[..5], b"hello");
    assert_eq!(has(table, 5), (GN_OK, 1));

    // Replacing an existing key is not an insert.
    let (rc, root, inserted) = put(table, 5, b"hi");
    assert_eq!(rc, GN_OK);
    assert_eq!(inserted, 0);
    assert_eq!(root, 7);
    let (_, len, _, body) = get(table, 5, 32);
    assert_eq!(len, 2);
    assert_eq!(&body[..2], b"hi");

    // Several keys coexist and every body round-trips byte for byte.
    assert_eq!(put(table, -3, b"neg").0, GN_OK);
    assert_eq!(put(table, i64::MAX, &[]).0, GN_OK);
    let binary: Vec<u8> = (0u8..=255).collect();
    assert_eq!(put(table, 42, &binary).0, GN_OK);
    let (_, _, _, body) = get(table, 42, 300);
    assert_eq!(&body[..binary.len()], binary.as_slice());
    let (_, len, found, _) = get(table, i64::MAX, 0);
    assert_eq!((len, found), (0, 1), "an empty body is found with length 0");

    let (rc, root, deleted) = delete(table, 5);
    assert_eq!(rc, GN_OK);
    assert_eq!(deleted, 1);
    assert_eq!(root, 7, "the table still holds other records");
    assert_eq!(has(table, 5), (GN_OK, 0));
    let (_, len, found, _) = get(table, 5, 32);
    assert_eq!((len, found), (0, 0));

    let (rc, root, deleted) = delete(table, 5);
    assert_eq!(rc, GN_OK);
    assert_eq!(deleted, 0, "deleting an absent key reports deleted=0");
    assert_eq!(root, 7);

    // A fixed-length schema rejects bodies of the wrong size.
    let fixed = open_table(bm, -1, &[3]);
    let (rc, _, _) = put(fixed, 1, &[0u8; 8]);
    assert_eq!(rc, GN_OK, "fixed-length put failed: {}", last_error());
    let (rc, _, _) = put(fixed, 2, &[0u8; 7]);
    assert_eq!(rc, GN_E_ILLEGAL_ARG);
    assert!(!last_error().is_empty());
    let (rc, _, _) = put(fixed, 3, &[0u8; 9]);
    assert_eq!(rc, GN_E_ILLEGAL_ARG);

    // Every stored byte is returned verbatim; a 256-byte body needs 256 bytes.
    let (rc, len, found, body) = get(table, 42, 256);
    assert_eq!(rc, GN_OK);
    assert_eq!((len, found), (256, 1));
    assert_eq!(&body[..256], binary.as_slice());

    assert_eq!(gn_table_close(table), GN_OK);
    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(gn_table_close(fixed), GN_OK);
    assert_eq!(gn_table_dispose(fixed), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn put_delete_return_root_and_flags() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[]);

    // The test engine reports the fixed root id 7 while the table is non-empty
    // and -1 for an empty table.
    let (rc, root, inserted) = put(table, 1, &[]);
    assert_eq!(rc, GN_OK);
    assert_eq!((root, inserted), (7, 1));

    let (rc, root, inserted) = put(table, 1, &[]);
    assert_eq!(rc, GN_OK);
    assert_eq!((root, inserted), (7, 0), "same body, still not an insert");

    let (rc, root, deleted) = delete(table, 2);
    assert_eq!(rc, GN_OK);
    assert_eq!((root, deleted), (7, 0), "absent key leaves the root alone");

    let (rc, root, deleted) = delete(table, 1);
    assert_eq!(rc, GN_OK);
    assert_eq!((root, deleted), (-1, 1), "an emptied table has no root");

    // Re-opening an existing root id is accepted; the root is recomputed.
    let reopened = open_table(bm, 7, &[]);
    assert_eq!(put(reopened, 9, &[]).1, 7);
    assert_eq!(delete(reopened, 9).1, -1);

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(gn_table_dispose(reopened), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn reopen_same_root_restores_rows_on_same_manager() {
    let bm = open_bmgr();
    let first = open_table(bm, -1, &[4]);
    assert_eq!(put(first, 10, b"ten").0, GN_OK);
    assert_eq!(put(first, 20, b"twenty").0, GN_OK);
    assert_eq!(put(first, 30, b"thirty").0, GN_OK);
    let (_, root, _) = put(first, 50, b"fifty");
    assert_eq!(root, 7);
    assert_eq!(gn_table_close(first), GN_OK);
    assert_eq!(gn_table_dispose(first), GN_OK);

    let second = open_table(bm, root, &[4]);
    assert_eq!(has(second, 10), (GN_OK, 1));
    assert_eq!(has(second, 20), (GN_OK, 1));
    assert_eq!(has(second, 30), (GN_OK, 1));
    assert_eq!(has(second, 50), (GN_OK, 1));
    let (_, len, found, body) = get(second, 10, 32);
    assert_eq!((len, found), (3, 1));
    assert_eq!(&body[..3], b"ten");

    assert_eq!(gn_table_dispose(second), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn buffer_too_small_reports_required_bytes() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[4]);
    assert_eq!(put(table, 1, b"0123456789").0, GN_OK);

    // Too small: exact required length, no partial body written.
    let (rc, len, found, body) = get(table, 1, 4);
    assert_eq!(rc, GN_E_BUFFER_TOO_SMALL);
    assert_eq!(len, 10, "out_len carries the exact body length");
    assert_eq!(found, 1);
    assert_eq!(body, vec![0xAAu8; 4], "no partial body may be written");

    // Exact size succeeds.
    let (rc, len, found, body) = get(table, 1, 10);
    assert_eq!(rc, GN_OK);
    assert_eq!((len, found), (10, 1));
    assert_eq!(body, b"0123456789");

    // A NULL body pointer is a size probe, not a partial write.
    let mut len = -5i32;
    let mut found = 9u8;
    assert_eq!(
        gn_table_get(table, 1, std::ptr::null_mut(), 0, &mut len, &mut found),
        GN_E_BUFFER_TOO_SMALL
    );
    assert_eq!((len, found), (10, 1));

    // Zero-length bodies need no buffer at all.
    assert_eq!(put(table, 2, &[]).0, GN_OK);
    let mut len = -5i32;
    let mut found = 9u8;
    assert_eq!(
        gn_table_get(table, 2, std::ptr::null_mut(), 0, &mut len, &mut found),
        GN_OK
    );
    assert_eq!((len, found), (0, 1));

    // A missing key keeps its two-phase answer even with no buffer.
    let mut len = -5i32;
    let mut found = 9u8;
    assert_eq!(
        gn_table_get(table, 3, std::ptr::null_mut(), 0, &mut len, &mut found),
        GN_OK
    );
    assert_eq!((len, found), (0, 0));

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn iterator_forward_reverse_and_bounds() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[0]);
    for key in [10i64, 20, 30, 40, 50] {
        assert_eq!(put(table, key, &[key as u8]).0, GN_OK);
    }

    let (cursor, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MIN, 1, 0, 4096);
    assert_eq!(page.rc, GN_OK);
    assert_eq!(page.keys(), vec![10, 20, 30, 40, 50]);
    assert_eq!(page.count, 5);
    assert_eq!(page.has_more, 0);
    assert_eq!(page.bodies()[2], &[30u8]);
    assert_ne!(cursor, 0);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // min/max are inclusive bounds.
    let (cursor, page) = iter_first_page(table, 20, 40, 20, 1, 0, 4096);
    assert_eq!(page.keys(), vec![20, 30, 40]);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 25, 45, 25, 1, 0, 4096);
    assert_eq!(page.keys(), vec![30, 40]);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 100, 200, 100, 1, 0, 4096);
    assert_eq!(page.rc, GN_OK, "an empty range is not an error");
    assert!(page.keys().is_empty());
    assert_eq!((page.bytes, page.count, page.has_more), (0, 0, 0));
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 40, 20, 40, 1, 0, 4096);
    assert!(page.keys().is_empty(), "min above max yields an empty page");
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // start_key with start_inclusive 1 (inclusive) and 0 (exclusive).
    let (cursor, page) = iter_first_page(table, 10, 50, 30, 1, 0, 4096);
    assert_eq!(page.keys(), vec![30, 40, 50]);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 10, 50, 30, 0, 0, 4096);
    assert_eq!(
        page.keys(),
        vec![40, 50],
        "start_inclusive=0 skips the start key"
    );
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // Reverse: the first page starts at start_key and walks down.
    let (cursor, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MAX, 1, 1, 4096);
    assert_eq!(page.keys(), vec![50, 40, 30, 20, 10]);
    assert_eq!(page.has_more, 0);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 10, 50, 40, 1, 1, 4096);
    assert_eq!(page.keys(), vec![40, 30, 20, 10]);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    let (cursor, page) = iter_first_page(table, 10, 50, 40, 0, 1, 4096);
    assert_eq!(page.keys(), vec![30, 20, 10]);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // Pages split on capacity and resume where they stopped.
    // One entry is 12 header bytes + 1 body byte = 13 bytes.
    let (cursor, page) = iter_first_page(table, 10, 50, 10, 1, 0, 26);
    assert_eq!(page.keys(), vec![10, 20]);
    assert_eq!((page.bytes, page.count, page.has_more), (26, 2, 1));
    let page = iter_page(cursor, 0, 26);
    assert_eq!(page.keys(), vec![30, 40]);
    assert_eq!(page.has_more, 1);
    let page = iter_page(cursor, 0, 4096);
    assert_eq!(page.keys(), vec![50]);
    assert_eq!(page.has_more, 0);
    let page = iter_page(cursor, 0, 4096);
    assert_eq!((page.rc, page.count, page.has_more), (GN_OK, 0, 0));
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // Switching direction resumes strictly beyond the last returned key.
    let (cursor, page) = iter_first_page(table, 10, 50, 10, 1, 0, 39);
    assert_eq!(page.keys(), vec![10, 20, 30]);
    let page = iter_page(cursor, 1, 4096);
    assert_eq!(page.keys(), vec![20, 10]);
    assert_eq!(page.has_more, 0);
    let page = iter_page(cursor, 1, 4096);
    assert_eq!((page.rc, page.count), (GN_OK, 0));
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // An illegal direction is rejected.
    let (_, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MIN, 1, 2, 4096);
    assert_eq!(page.rc, GN_E_ILLEGAL_ARG);
    assert!(!last_error().is_empty());

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn iterator_page_too_small_retries_without_position_change() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[4]);
    for key in [1i64, 2, 3] {
        assert_eq!(put(table, key, &[7u8; 10]).0, GN_OK);
    }
    // One entry is 12 + 10 = 22 bytes.

    let (cursor, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MIN, 1, 0, 30);
    assert_eq!(page.rc, GN_OK);
    assert_eq!(page.keys(), vec![1]);
    assert_eq!(page.has_more, 1);

    // A NULL page with capacity 0 is the documented probe: no write, the
    // required size of the next entry, and no position change.
    let mut bytes = -1i32;
    let mut count = -1i32;
    let mut has_more = 9u8;
    assert_eq!(
        gn_table_iter_next_page(
            cursor,
            0,
            std::ptr::null_mut(),
            0,
            &mut bytes,
            &mut count,
            &mut has_more
        ),
        GN_E_BUFFER_TOO_SMALL
    );
    assert_eq!((bytes, count, has_more), (22, 0, 1));

    // The next entry does not fit: exact required bytes, nothing written,
    // and the cursor must not move.
    let page = iter_page(cursor, 0, 21);
    assert_eq!(page.rc, GN_E_BUFFER_TOO_SMALL);
    assert_eq!(page.bytes, 22, "out_bytes is the required entry size");
    assert_eq!(page.count, 0);
    assert_eq!(page.has_more, 1);
    assert_eq!(
        page.buffer,
        vec![0xAAu8; 21],
        "no partial page may be written"
    );

    let page = iter_page(cursor, 0, 21);
    assert_eq!(page.rc, GN_E_BUFFER_TOO_SMALL);
    assert_eq!(page.bytes, 22);

    // Retrying with enough room yields the same entry, not the one after it.
    let page = iter_page(cursor, 0, 22);
    assert_eq!(page.rc, GN_OK);
    assert_eq!(page.keys(), vec![2]);
    assert_eq!((page.bytes, page.count, page.has_more), (22, 1, 1));

    let page = iter_page(cursor, 0, 4096);
    assert_eq!(page.keys(), vec![3]);
    assert_eq!(page.has_more, 0);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    // A single record larger than the page is reported, never truncated.
    let big = open_table(bm, -1, &[4]);
    assert_eq!(put(big, 1, &[0x5Au8; 100]).0, GN_OK);
    let (cursor, page) = iter_first_page(big, i64::MIN, i64::MAX, i64::MIN, 1, 0, 50);
    assert_eq!(page.rc, GN_E_BUFFER_TOO_SMALL);
    assert_eq!(page.bytes, 112, "12 header bytes plus a 100 byte body");
    assert_eq!(page.count, 0);
    assert_ne!(cursor, 0, "the cursor survives so the caller can retry");
    let page = iter_page(cursor, 0, 112);
    assert_eq!(page.rc, GN_OK);
    assert_eq!(page.keys(), vec![1]);
    assert_eq!(page.bodies()[0], &[0x5Au8; 100][..]);
    assert_eq!(page.has_more, 0);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(gn_table_dispose(big), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn statistics_and_consistency() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[4]);

    let mut stats = GnTableStatistics {
        buffer_count: -1,
        size: -1,
        interior_node_count: -1,
        record_node_count: -1,
        chained_buffer_count: -1,
    };
    assert_eq!(gn_table_get_statistics(table, &mut stats), GN_OK);
    assert_eq!(
        (
            stats.buffer_count,
            stats.size,
            stats.interior_node_count,
            stats.record_node_count,
            stats.chained_buffer_count
        ),
        (0, 0, 0, 0, 0),
        "an empty table has no node and no bytes"
    );

    assert_eq!(put(table, 1, b"abc").0, GN_OK);
    assert_eq!(put(table, 2, b"def").0, GN_OK);
    assert_eq!(gn_table_get_statistics(table, &mut stats), GN_OK);
    assert_eq!(stats.buffer_count, 1, "the flat engine has one record node");
    assert_eq!(stats.record_node_count, 1);
    assert_eq!(stats.interior_node_count, 0);
    assert_eq!(stats.chained_buffer_count, 0);
    assert_eq!(stats.size, 2 * (12 + 3), "key + length header + body");
    assert_eq!(
        gn_table_get_statistics(table, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );

    let mut consistent = 9u8;
    assert_eq!(
        gn_table_is_consistent(table, std::ptr::null(), &mut consistent),
        GN_OK
    );
    assert_eq!(consistent, 1);

    // A cancelled monitor reports GN_E_CANCELLED and writes no verdict.
    let monitor = GnMonitor {
        is_cancelled: Some(cancel),
        ctx: std::ptr::null_mut(),
    };
    let mut consistent = 9u8;
    assert_eq!(
        gn_table_is_consistent(table, &monitor, &mut consistent),
        GN_E_CANCELLED
    );
    assert_eq!(consistent, 9);

    let checks = std::cell::Cell::new(0u32);
    let monitor = GnMonitor {
        is_cancelled: Some(cancel_on_second_check),
        ctx: std::ptr::addr_of!(checks).cast_mut().cast(),
    };
    let mut consistent = 9u8;
    assert_eq!(
        gn_table_is_consistent(table, &monitor, &mut consistent),
        GN_E_CANCELLED
    );
    assert_eq!(checks.get(), 2);
    assert_eq!(consistent, 9, "mid-check cancellation writes no verdict");

    assert_eq!(
        gn_table_is_consistent(table, std::ptr::null(), std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

/// `gn_table_get_shape` is the row-level invalidation signal: the five
/// counters agree with `gn_table_get_statistics`, and `record_count` moves
/// with inserts and deletes (`LS-4` 缺口②, contract §10.1 item 4).
#[test]
fn shape_reports_row_count_next_to_node_statistics() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[4]);

    let mut shape = GnTableShape {
        buffer_count: -1,
        size: -1,
        interior_node_count: -1,
        record_node_count: -1,
        chained_buffer_count: -1,
        record_count: -1,
    };
    assert_eq!(gn_table_get_shape(table, &mut shape), GN_OK);
    assert_eq!(shape.record_count, 0, "an empty table has no rows");

    assert_eq!(put(table, 1, b"abc").0, GN_OK);
    assert_eq!(put(table, 2, b"def").0, GN_OK);
    assert_eq!(gn_table_get_shape(table, &mut shape), GN_OK);
    assert_eq!(shape.record_count, 2);

    let mut stats = GnTableStatistics::default();
    assert_eq!(gn_table_get_statistics(table, &mut stats), GN_OK);
    assert_eq!(
        (
            shape.buffer_count,
            shape.size,
            shape.interior_node_count,
            shape.record_node_count,
            shape.chained_buffer_count
        ),
        (
            stats.buffer_count,
            stats.size,
            stats.interior_node_count,
            stats.record_node_count,
            stats.chained_buffer_count
        ),
        "the counters are the same answer as gn_table_get_statistics"
    );

    let mut root = 0i32;
    let mut deleted = 0u8;
    assert_eq!(gn_table_delete(table, 1, &mut root, &mut deleted), GN_OK);
    assert_eq!(deleted, 1);
    assert_eq!(gn_table_get_shape(table, &mut shape), GN_OK);
    assert_eq!(shape.record_count, 1, "a delete lowers the row count");

    assert_eq!(
        gn_table_get_shape(table, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_table_get_shape(u64::MAX, &mut shape),
        GN_E_BAD_HANDLE,
        "an unknown handle is an ABI error, not a zero-row answer"
    );

    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn close_dispose_and_bad_handle() {
    let bm = open_bmgr();
    let table = open_table(bm, -1, &[4]);
    assert_eq!(put(table, 1, b"x").0, GN_OK);
    let (cursor, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MIN, 1, 0, 4096);
    assert_eq!(page.rc, GN_OK);

    // close is idempotent, and afterwards every table call reports GN_E_CLOSED.
    assert_eq!(gn_table_close(table), GN_OK);
    assert_eq!(gn_table_close(table), GN_OK, "close must be idempotent");
    assert_eq!(get(table, 1, 8).0, GN_E_CLOSED);
    assert_eq!(has(table, 1).0, GN_E_CLOSED);
    assert_eq!(put(table, 2, b"y").0, GN_E_CLOSED);
    assert_eq!(delete(table, 1).0, GN_E_CLOSED);
    let (_, page) = iter_first_page(table, i64::MIN, i64::MAX, i64::MIN, 1, 0, 8);
    assert_eq!(page.rc, GN_E_CLOSED);
    assert_eq!(
        gn_table_get_statistics(table, &mut GnTableStatistics::default()),
        GN_E_CLOSED
    );
    // Closing the table closed its cursor too.
    assert_eq!(iter_page(cursor, 0, 4096).rc, GN_E_CLOSED);
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    assert_eq!(iter_page(cursor, 0, 4096).rc, GN_E_BAD_HANDLE);

    // dispose releases the handle; repeating it is harmless.
    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(gn_table_dispose(table), GN_OK);
    assert_eq!(get(table, 1, 8).0, GN_E_BAD_HANDLE);
    assert_eq!(gn_table_close(table), GN_E_BAD_HANDLE);

    // Handles that were never issued are rejected, including a stale generation.
    assert_eq!(get(0, 1, 8).0, GN_E_BAD_HANDLE);
    assert_eq!(get(u64::MAX, 1, 8).0, GN_E_BAD_HANDLE);
    assert_eq!(gn_table_iter_close(0), GN_E_BAD_HANDLE);
    assert_eq!(iter_page(u64::MAX, 0, 8).rc, GN_E_BAD_HANDLE);

    // Argument validation.
    let mut handle = 77u64;
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, std::ptr::null(), 1, &mut handle),
        GN_E_ILLEGAL_ARG,
        "a NULL field_types array is rejected"
    );
    assert_eq!(handle, 0, "a failed open clears out_table");
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, std::ptr::null(), -1, &mut handle),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_table_open(bm, -1, 2, 0, std::ptr::null(), 0, &mut handle),
        GN_E_ILLEGAL_ARG,
        "only long keys are supported"
    );
    let unsupported = [9u8];
    assert_eq!(
        gn_table_open(
            bm,
            -1,
            3,
            0,
            unsupported.as_ptr(),
            unsupported.len() as i32,
            &mut handle
        ),
        GN_E_ILLEGAL_ARG
    );
    let out_of_range_sparse = [4u8, 0xFF, 0x01, 0x05];
    assert_eq!(
        gn_table_open(
            bm,
            -1,
            3,
            0,
            out_of_range_sparse.as_ptr(),
            out_of_range_sparse.len() as i32,
            &mut handle
        ),
        GN_E_ILLEGAL_ARG,
        "a sparse column index past the last field is rejected"
    );
    let duplicate_sparse = [4u8, 4, 0xFF, 0x01, 0x00, 0x00];
    assert_eq!(
        gn_table_open(
            bm,
            -1,
            3,
            0,
            duplicate_sparse.as_ptr(),
            duplicate_sparse.len() as i32,
            &mut handle
        ),
        GN_E_ILLEGAL_ARG,
        "duplicate sparse columns are rejected"
    );
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, std::ptr::null(), 0, std::ptr::null_mut()),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_table_open(0, -1, 3, 0, std::ptr::null(), 0, &mut handle),
        GN_E_BAD_HANDLE,
        "the buffer manager handle must be live"
    );
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, std::ptr::null(), 0, &mut handle),
        GN_OK,
        "a sparse-free variable-length schema opens: {}",
        last_error()
    );
    let sparse = open_table(bm, -1, &[4, 4, 0xFF, 0x01, 0x00, 0x01]);
    assert_eq!(put(sparse, 1, b"sparse").0, GN_OK);

    // A NULL mandatory out pointer is an argument error, not a panic.
    assert_eq!(
        gn_table_get(
            table,
            1,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut 9u8
        ),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_table_put(handle, 1, b"z".as_ptr(), 1, std::ptr::null_mut(), &mut 9u8),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_table_iter_next_page(
            u64::MAX,
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            &mut 0i32,
            &mut 0u8
        ),
        GN_E_ILLEGAL_ARG
    );

    assert_eq!(gn_table_dispose(handle), GN_OK);
    assert_eq!(gn_table_dispose(sparse), GN_OK);
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
}

#[test]
fn persistent_engine_is_linked_by_default() {
    // The integration test proves the default export; call the persistent
    // implementation directly here as well because unit tests select the
    // memory engine for the rest of this ABI contract suite.
    use crate::db::btree::engine as persistent;

    assert_eq!(persistent::ensure_linked(), Ok(()));
    let bm = open_bmgr();
    let table = persistent::open_table(bm, -1, 7, &[4], None).expect("open empty table");
    assert_ne!(table, 0);
    assert_eq!(persistent::get_body(table, 1), Ok(None));
    assert_eq!(persistent::has_key(table, 1), Ok(false));
    // Rootless delete is "not found", not an internal error (see
    // `empty_variable_delete_reports_not_found`).
    assert_eq!(persistent::delete_key(table, 1), Ok((-1, false)));
    let cursor = persistent::open_cursor(
        table,
        Bounds {
            min_key: i64::MIN,
            max_key: i64::MAX,
            start_key: 0,
            start_inclusive: true,
        },
    )
    .expect("open empty-table cursor");
    let page = persistent::next_page(cursor, Direction::Forward, 16).unwrap();
    assert_eq!(
        (page.bytes.len(), page.count, page.has_more),
        (0usize, 0i32, false)
    );
    assert_eq!(persistent::close_cursor(cursor), Ok(()));
    assert!(matches!(
        persistent::next_page(cursor, Direction::Forward, 16),
        Err(code) if code == GN_E_BAD_HANDLE
    ));
    assert!(matches!(
        persistent::next_page(u64::MAX, Direction::Forward, 16),
        Err(code) if code == GN_E_BAD_HANDLE
    ));
    assert_eq!(persistent::close_cursor(u64::MAX), Err(GN_E_BAD_HANDLE));
    let stats = persistent::statistics(table).expect("empty-table statistics");
    assert_eq!(
        (
            stats.buffer_count,
            stats.size,
            stats.interior_node_count,
            stats.record_node_count,
            stats.chained_buffer_count,
        ),
        (0, 0, 0, 0, 0)
    );
    assert_eq!(persistent::is_consistent(table), Ok(true));

    assert_eq!(super::super::ffi_bmgr::gn_bmgr_close(bm), GN_OK);
    assert!(matches!(
        persistent::get_body(table, 1),
        Err(code) if code == GN_E_BAD_HANDLE || code == GN_E_CLOSED
    ));
    assert_eq!(super::super::ffi_bmgr::gn_bmgr_dispose(bm), GN_OK);
    assert!(matches!(
        persistent::put_body(table, 1, b"x"),
        Err(code) if code == GN_E_BAD_HANDLE || code == GN_E_CLOSED
    ));
    // Closing a table is tolerant of a manager that was closed or disposed
    // first (DBHandle resets table storage after BufferMgr replaces the
    // source file); the handle remains usable for dispose_table.
    assert_eq!(persistent::close_table(table), Ok(()));
    assert_eq!(persistent::dispose_table(table), Ok(()));
}
