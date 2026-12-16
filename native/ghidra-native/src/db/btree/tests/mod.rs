//! Task 2 golden vectors and persistent fixed-node read-path tests,
//! plus Task 3 Java-compatible fixed-record insertion vectors.

use std::sync::{Arc, Mutex};

use super::super::bmgr::Bm;
use super::super::ffi_bmgr;
use super::node::NodeImageStore;
use super::{engine, node::RecordBody, Node, OpJournal};
use crate::GN_E_INTERNAL;

const TYPE_OFFSET: usize = 0;
const COUNT_OFFSET: usize = 1;
const INTERIOR_HEADER: usize = 5;
const INTERIOR_ENTRY: usize = 12;
const LEAF_HEADER: usize = 13;
const KEY_SIZE: usize = 8;

fn put_i32(buf: &mut [u8], offset: usize, value: i32) {
    buf[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

fn put_i64(buf: &mut [u8], offset: usize, value: i64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_be_bytes());
}

// Hand-encoded from LongKeyInteriorNode's layout, not produced by the codec.
fn interior_golden() -> Vec<u8> {
    let mut buf = vec![0x5a; 64];
    buf[TYPE_OFFSET] = 0;
    put_i32(&mut buf, COUNT_OFFSET, 3);
    for (index, (key, child)) in [(i64::MIN, 7i32), (-4, 8), (i64::MAX, 9)]
        .into_iter()
        .enumerate()
    {
        let offset = INTERIOR_HEADER + index * INTERIOR_ENTRY;
        put_i64(&mut buf, offset, key);
        put_i32(&mut buf, offset + KEY_SIZE, child);
    }
    buf
}

// Hand-encoded from FixedRecNode's layout, including leaf links.
fn fixed_leaf_golden(record_length: usize) -> Vec<u8> {
    let mut buf = vec![0xa5; 64];
    buf[TYPE_OFFSET] = 2;
    put_i32(&mut buf, COUNT_OFFSET, 2);
    put_i32(&mut buf, 5, 6);
    put_i32(&mut buf, 9, 10);
    let entry = KEY_SIZE + record_length;
    for (index, (key, body)) in [(-8i64, b"ab".as_slice()), (99, b"cd".as_slice())]
        .into_iter()
        .enumerate()
    {
        let offset = LEAF_HEADER + index * entry;
        put_i64(&mut buf, offset, key);
        if body.len() == record_length {
            buf[offset + KEY_SIZE..offset + entry].copy_from_slice(body);
        }
    }
    buf
}

struct Fixture {
    bm: Arc<Mutex<Bm>>,
    handle: u64,
}

impl Fixture {
    fn new() -> Self {
        let mut handle = 0u64;
        assert_eq!(
            ffi_bmgr::gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut handle),
            crate::GN_OK
        );
        assert_ne!(handle, 0);
        Self {
            bm: ffi_bmgr::lookup_cell(handle).expect("registered bmgr"),
            handle,
        }
    }

    fn install(&self, bytes: &[u8]) -> i32 {
        let mut bm = self.bm.lock().unwrap();
        let (id, mut buffer) = bm.create_buffer().unwrap();
        assert!(bytes.len() <= buffer.len());
        buffer[..bytes.len()].copy_from_slice(bytes);
        bm.release_buffer(id, &buffer, true, false).unwrap();
        id
    }

    fn replace(&self, id: i32, bytes: &[u8]) {
        let mut bm = self.bm.lock().unwrap();
        let mut buffer = bm.get_buffer(id).unwrap();
        assert!(bytes.len() <= buffer.len());
        buffer[..bytes.len()].copy_from_slice(bytes);
        bm.release_buffer(id, &buffer, true, false).unwrap();
    }

    fn open(&self, root: i32) -> u64 {
        engine::open_table(self.handle, root, 7, &[4], Some(2)).expect("open table")
    }

    fn open_variable(&self, root: i32) -> u64 {
        engine::open_table(self.handle, root, 7, &[4], None).unwrap_or_else(|code| {
            let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) };
            panic!(
                "open variable table {root}: {code}: {}",
                message.to_string_lossy()
            )
        })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        ffi_bmgr::gn_bmgr_dispose(self.handle);
    }
}

// Two children with disjoint keys and separators equal to child minimum keys.
fn install_tree(fixture: &Fixture) -> i32 {
    let left = fixture.install(&fixed_leaf_golden(2));
    let mut right_bytes = fixed_leaf_golden(2);
    put_i64(&mut right_bytes, LEAF_HEADER, -4);
    put_i64(&mut right_bytes, LEAF_HEADER + 10, 99);
    let right = fixture.install(&right_bytes);
    let mut root = interior_golden();
    put_i32(&mut root, COUNT_OFFSET, 2);
    put_i64(&mut root, INTERIOR_HEADER, -8);
    put_i32(&mut root, INTERIOR_HEADER + KEY_SIZE, left);
    put_i64(&mut root, INTERIOR_HEADER + INTERIOR_ENTRY, -4);
    put_i32(
        &mut root,
        INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE,
        right,
    );
    assert_eq!(i64::from_be_bytes(root[17..25].try_into().unwrap()), -4);
    fixture.install(&root)
}

// Hand-encoded from FixedRecNode's layout, including leaf links. Capacity is
// exactly one 1019-byte Bm payload; keys are consecutive integers starting at 0.
fn fixed_leaf_keys(keys: &[i64], previous: i32, next: i32) -> Vec<u8> {
    let mut buf = vec![0xa5; 1019];
    buf[TYPE_OFFSET] = 2;
    put_i32(&mut buf, COUNT_OFFSET, keys.len() as i32);
    put_i32(&mut buf, 5, previous);
    put_i32(&mut buf, 9, next);
    for (index, key) in keys.iter().enumerate() {
        let offset = LEAF_HEADER + index * 10;
        put_i64(&mut buf, offset, *key);
        buf[offset + KEY_SIZE..offset + 10].copy_from_slice(&body_for(*key));
    }
    buf
}

fn interior_children(children: &[(i64, i32)]) -> Vec<u8> {
    let mut buf = vec![0x5a; 1019];
    buf[TYPE_OFFSET] = 0;
    put_i32(&mut buf, COUNT_OFFSET, children.len() as i32);
    for (index, (key, child)) in children.iter().enumerate() {
        put_i64(&mut buf, INTERIOR_HEADER + index * INTERIOR_ENTRY, *key);
        put_i32(
            &mut buf,
            INTERIOR_HEADER + index * INTERIOR_ENTRY + KEY_SIZE,
            *child,
        );
    }
    buf
}

fn body_for(key: i64) -> Vec<u8> {
    vec![key as u8, (key >> 8) as u8]
}

#[test]
fn close_table_tolerates_a_disposed_manager_handle() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    assert!(engine::put_body(table, 1, b"ab").unwrap().1);
    let cursor = engine::open_cursor(
        table,
        crate::db::table::Bounds {
            min_key: i64::MIN,
            max_key: i64::MAX,
            start_key: i64::MIN,
            start_inclusive: true,
        },
    )
    .unwrap();
    assert_eq!(ffi_bmgr::gn_bmgr_dispose(fixture.handle), crate::GN_OK);
    assert_eq!(engine::close_table(table), Ok(()));
    assert!(
        matches!(engine::next_page(cursor, crate::db::table::Direction::Forward, 4096),
                Err(code) if code == crate::db::table::GN_E_CLOSED)
    );
    assert_eq!(engine::dispose_table(table), Ok(()));
}

#[test]
fn phase0_engine_and_image_store_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<engine::Engine>();
    assert_send::<NodeImageStore>();

    let store = NodeImageStore::new();
    assert_eq!(store.len(), 0);
    assert_eq!(store.generation(), 0);
}

#[test]
fn phase0_lock_count_zero_after_each_engine_operation() {
    fn lock_count(fixture: &Fixture) -> i32 {
        fixture.bm.lock().unwrap().lock_count()
    }

    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    assert_eq!(lock_count(&fixture), 0, "after open_table");

    assert!(engine::put_body(table, 1, b"ab").expect("put").1);
    assert_eq!(lock_count(&fixture), 0, "after put_body");
    assert!(engine::put_body(table, 2, b"cd").expect("put").1);

    assert_eq!(
        engine::get_body(table, 1).expect("get"),
        Some(b"ab".to_vec())
    );
    assert_eq!(lock_count(&fixture), 0, "after get_body");

    assert!(engine::has_key(table, 2).expect("has"));
    assert_eq!(lock_count(&fixture), 0, "after has_key");

    let bounds = crate::db::table::Bounds {
        min_key: i64::MIN,
        max_key: i64::MAX,
        start_key: i64::MIN,
        start_inclusive: true,
    };
    let cursor = engine::open_cursor(table, bounds).expect("open cursor");
    assert_eq!(lock_count(&fixture), 0, "after open_cursor");

    let page =
        engine::next_page(cursor, crate::db::table::Direction::Forward, 4096).expect("next page");
    assert!(page.count > 0);
    assert_eq!(lock_count(&fixture), 0, "after next_page");

    engine::close_cursor(cursor).expect("close cursor");
    assert_eq!(lock_count(&fixture), 0, "after close_cursor");

    assert!(engine::delete_key(table, 1).expect("delete").1);
    assert_eq!(lock_count(&fixture), 0, "after delete_key");

    engine::dispose_table(table).expect("dispose table");
    assert_eq!(lock_count(&fixture), 0, "after dispose_table");
}

mod fixed_put;
mod fixed_delete;
mod variable_leaf;
mod node_codec;
mod read_path;
mod cursor;
mod statistics;
mod root_split_new_minimum;
mod p1_image_store;
mod p5_window_read;
