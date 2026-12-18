//! LS-4 A13 (DA179) W1: `gn_addr_map_put_entries` / `gn_addr_map_append_entry`
//! over the kernel table engine.
//!
//! The table is the real V1 `ADDRESS MAP` schema (`{String,Int,Boolean}`); the
//! row bodies asserted here are the ones `AddressMapDBAdapterV1` writes
//! (`StringField` `[BE4 len][UTF-8]`, `IntField` BE4, `BooleanField` one byte).
//! Success, the dense batch, the explicit-key append and every refusal are
//! driven through the exported ABI, never through the module internals.
#![allow(unused_unsafe)]

use std::ffi::CStr;

use ghidra_native::db::addr_map_write::{
    gn_addr_map_append_entry, gn_addr_map_put_entries, GnAddrMapRowV1,
};
use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_open};
use ghidra_native::db::ffi_table::{gn_table_get, gn_table_get_shape, gn_table_open, GnTableShape};

const GN_OK: i32 = 0;
const GN_E_ILLEGAL_ARG: i32 = -4;
const GN_E_ILLEGAL_STATE: i32 = -7;
const GN_E_BAD_HANDLE: i32 = -100;

/// `AddressMapDBAdapterV1.SCHEMA`: `{String,Int,Boolean}`, version 1.
const ADDR_MAP_FIELDS: [u8; 3] = [4, 2, 6];

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
        .to_string_lossy()
        .into_owned()
}

fn be4(value: i32) -> [u8; 4] {
    (value as u32).to_be_bytes()
}

fn expected_row(space: &str, segment: i32, deleted: bool) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&be4(space.len() as i32));
    body.extend_from_slice(space.as_bytes());
    body.extend_from_slice(&segment.to_be_bytes());
    body.push(u8::from(deleted));
    body
}

struct Fixture {
    bm: u64,
    table: u64,
}

impl Fixture {
    fn new() -> Self {
        let mut bm = 0u64;
        assert_eq!(
            gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bm),
            GN_OK,
            "bmgr open: {}",
            last_error()
        );
        let mut table = 0u64;
        assert_eq!(
            gn_table_open(
                bm,
                -1,
                3,
                1,
                ADDR_MAP_FIELDS.as_ptr(),
                ADDR_MAP_FIELDS.len() as i32,
                &mut table,
            ),
            GN_OK,
            "table open: {}",
            last_error()
        );
        Fixture { bm, table }
    }

    fn read(&self, key: i64) -> Option<Vec<u8>> {
        let mut len = 0i32;
        let mut found = 0u8;
        let rc = unsafe {
            gn_table_get(
                self.table,
                key,
                std::ptr::null_mut(),
                0,
                &mut len,
                &mut found,
            )
        };
        if rc == -9 {
            if found == 0 {
                return None;
            }
            let mut body = vec![0u8; len.max(0) as usize];
            let mut got = len;
            let mut found = 1u8;
            let rc = unsafe {
                gn_table_get(
                    self.table,
                    key,
                    body.as_mut_ptr(),
                    got,
                    &mut got,
                    &mut found,
                )
            };
            assert_eq!(rc, GN_OK, "get {key}: {}", last_error());
            body.truncate(got.max(0) as usize);
            return Some(body);
        }
        assert_eq!(rc, GN_OK, "probe {key}: {}", last_error());
        if found == 0 {
            None
        } else {
            Some(Vec::new())
        }
    }

    fn record_count(&self) -> i64 {
        let mut shape = GnTableShape {
            buffer_count: 0,
            size: 0,
            interior_node_count: 0,
            record_node_count: 0,
            chained_buffer_count: 0,
            record_count: 0,
        };
        assert_eq!(
            gn_table_get_shape(self.table, &mut shape),
            GN_OK,
            "shape: {}",
            last_error()
        );
        shape.record_count
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        unsafe {
            gn_bmgr_close(self.bm);
        }
    }
}

fn row(name: &[u8], segment: i32, deleted: u8) -> GnAddrMapRowV1 {
    GnAddrMapRowV1 {
        space_name_utf8: name.as_ptr(),
        space_name_len: name.len() as i32,
        segment,
        deleted,
    }
}

#[test]
fn ls4_a13_addr_ffi_writes_a_dense_batch_and_appends() {
    let fixture = Fixture::new();
    let ram = b"ram";
    let ov = b"Deleted_ov_1";
    let rows = [row(ram, 0, 0), row(ov, 0, 1), row(b"rom", 2, 0)];
    let mut written = -1i32;
    assert_eq!(
        gn_addr_map_put_entries(
            fixture.table,
            rows.as_ptr(),
            rows.len() as i32,
            &mut written
        ),
        GN_OK,
        "put_entries: {}",
        last_error()
    );
    assert_eq!(written, 3);
    assert_eq!(fixture.record_count(), 3);
    assert_eq!(fixture.read(0), Some(expected_row("ram", 0, false)));
    assert_eq!(fixture.read(1), Some(expected_row("Deleted_ov_1", 0, true)));
    assert_eq!(fixture.read(2), Some(expected_row("rom", 2, false)));

    // addBaseAddress: the key is the caller's (addresses.length), not the
    // table shape.
    let mut key = 0i64;
    let mut inserted = 0u8;
    assert_eq!(
        gn_addr_map_append_entry(
            fixture.table,
            &row(b"exp", 3, 0),
            3,
            &mut key,
            &mut inserted
        ),
        GN_OK,
        "append_entry: {}",
        last_error()
    );
    assert_eq!((key, inserted), (3, 1));
    assert_eq!(fixture.record_count(), 4);
    assert_eq!(fixture.read(3), Some(expected_row("exp", 3, false)));
}

#[test]
fn ls4_a13_addr_ffi_refuses_a_non_empty_table_and_an_existing_key() {
    let fixture = Fixture::new();
    let ram = b"ram";
    let mut written = -1i32;
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, &row(ram, 0, 0), 1, &mut written),
        GN_OK
    );
    assert_eq!(written, 1);

    // A second setEntries would replace rows; it is an illegal state instead.
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, &row(ram, 0, 0), 1, &mut written),
        GN_E_ILLEGAL_STATE,
        "setEntries on a non-empty table must be refused"
    );
    assert_eq!(written, 0, "a refused batch reports zero written");

    // addBaseAddress with a key that is already present.
    let mut key = 0i64;
    let mut inserted = 1u8;
    assert_eq!(
        gn_addr_map_append_entry(fixture.table, &row(ram, 0, 0), 0, &mut key, &mut inserted),
        GN_E_ILLEGAL_STATE
    );
    assert_eq!(inserted, 0);
    assert_eq!(fixture.read(0), Some(expected_row("ram", 0, false)));
}

#[test]
fn ls4_a13_addr_ffi_rejects_bad_arguments_before_writing() {
    let fixture = Fixture::new();
    let mut written = 9i32;
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, std::ptr::null(), 1, &mut written),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(written, 0);
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, std::ptr::null(), -1, &mut written),
        GN_E_ILLEGAL_ARG
    );
    let bad = row(b"ram", 0, 2);
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, &bad, 1, &mut written),
        GN_E_ILLEGAL_ARG,
        "deleted=2 is refused"
    );
    let empty = row(b"", 0, 0);
    assert_eq!(
        gn_addr_map_put_entries(fixture.table, &empty, 1, &mut written),
        GN_E_ILLEGAL_ARG,
        "an empty Space Name is refused"
    );
    assert_eq!(fixture.record_count(), 0, "no refused call writes a row");

    let mut key = 0i64;
    let mut inserted = 0u8;
    assert_eq!(
        gn_addr_map_append_entry(
            fixture.table,
            &row(b"ram", 0, 0),
            -1,
            &mut key,
            &mut inserted
        ),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_addr_map_append_entry(fixture.table, std::ptr::null(), 0, &mut key, &mut inserted),
        GN_E_ILLEGAL_ARG
    );
    assert_eq!(
        gn_addr_map_append_entry(
            fixture.table,
            &row(b"ram", 0, 0),
            0,
            &mut key,
            std::ptr::null_mut()
        ),
        GN_E_ILLEGAL_ARG
    );
}

#[test]
fn ls4_a13_addr_ffi_reports_a_bad_table_handle() {
    let ram = b"ram";
    let mut written = 0i32;
    assert_eq!(
        gn_addr_map_put_entries(u64::MAX, &row(ram, 0, 0), 1, &mut written),
        GN_E_BAD_HANDLE
    );
    let mut key = 0i64;
    let mut inserted = 0u8;
    assert_eq!(
        gn_addr_map_append_entry(u64::MAX, &row(ram, 0, 0), 0, &mut key, &mut inserted),
        GN_E_BAD_HANDLE
    );
}
