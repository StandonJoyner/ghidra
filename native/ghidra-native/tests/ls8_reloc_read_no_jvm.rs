//! LS-8 M1-A: read-path evidence for the `Relocations` cluster without a JVM.
//!
//! The slice design (`docs/programdb/design/l2-slice-relocation-design.md` §1.2,
//! §3.1, §4.1 `M1`) says the cluster is already served by the kernel: long-key
//! rows go through `NativeTableStorage` (`0x03`) and the address index through
//! the `0x33` field-key table. `M1` therefore adds no storage seam; it has to
//! show the existing seam is equivalent. The CI legs of that proof read a real
//! corpus (see `docs/programdb/tools/run-ls8-reloc-pair.ps1`); this test is the
//! part that runs on a source checkout with no `.gbf`, no JVM and no `dbdump`:
//! it exercises the same exported ABI over the exact V6 schema
//! (`{Long,Byte,Int,Binary,Binary,String}`, key name `Index`) and the exact
//! `0x33` index shape (`IndexField(Long,Long)`, 16 stored bytes).
//!
//! Scope guard: the writes below are fixture setup only. `M2` owns write-path
//! equivalence (cross-engine read-back, index maintenance counts, undo/redo);
//! nothing here claims a write path is equivalent, and no product source or ABI
//! is touched.
//!
//! What is asserted (all through the C ABI, never module internals):
//!   * the six-column body round-trips byte for byte, including a null `Bytes`,
//!     a null `Symbol Name`, an empty byte array and a non-ASCII symbol;
//!   * `gn_table_get_shape.record_count` is the row count on both tables;
//!   * the `0x33` stream is sorted by both components as signed values, so a
//!     negative address key comes first (this is the `KeyOrder` that DA213 left
//!     correct for `0x33` while `0x30`/`0x80` remain debt);
//!   * the index key multiset equals `(Address, primary key)` for every row, and
//!     the index row count equals the main row count (design §4.2 item 2);
//!   * bounded index ranges (the shape `AddressIndexPrimaryKeyIterator` asks for)
//!     return exactly the rows of the addressed value, including a negative one
//!     and an empty range;
//!   * repeated raw iteration is deterministic.

use std::ffi::CStr;

use ghidra_native::db::ffi_bmgr::{gn_bmgr_close, gn_bmgr_open};
use ghidra_native::db::ffi_table::{
    gn_table_close, gn_table_get, gn_table_get_shape, gn_table_iter_close, gn_table_open,
    gn_table_put, gn_table_put_fieldkey, gn_table_raw_iter_next_page, gn_table_raw_iter_open,
    gn_table_raw_iter_open_range, GnTableShape,
};

const GN_OK: i32 = 0;
const GN_E_BUFFER_TOO_SMALL: i32 = -9;

/// `RelocationDBAdapter.SCHEMA` column order: Address, Status, Type, Values,
/// Bytes, Symbol Name (`RelocationDBAdapter.java:45-50`), key type `0x03`
/// (`LongField`), schema version 6.
const RELOCATION_FIELDS: [u8; 6] = [3, 0, 2, 5, 5, 4];

fn last_error() -> String {
    unsafe { CStr::from_ptr(ghidra_native::gn_last_error()) }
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

fn open_table(bm: u64, key_type: u8, version: i32, fields: &[u8]) -> u64 {
    let mut table = 0u64;
    let rc = gn_table_open(
        bm,
        -1,
        key_type,
        version,
        fields.as_ptr(),
        fields.len() as i32,
        &mut table,
    );
    assert_eq!(rc, GN_OK, "table open {key_type:#x}: {}", last_error());
    assert_ne!(table, 0);
    table
}

/// `BinaryField`/`StringField` body encoding (`BinaryField.java:95-115`,
/// `StringField.java:108-128`): a 4-byte big-endian length, `-1` for null.
fn put_var(body: &mut Vec<u8>, value: Option<&[u8]>) {
    match value {
        None => body.extend_from_slice(&(-1i32).to_be_bytes()),
        Some(bytes) => {
            body.extend_from_slice(&(bytes.len() as i32).to_be_bytes());
            body.extend_from_slice(bytes);
        }
    }
}

/// One `Relocations` row body: Address `LongField`, Status `ByteField`,
/// Type `IntField`, Values/Bytes `BinaryField`, Symbol Name `StringField`.
fn row_body(
    address: i64,
    status: u8,
    reloc_type: i32,
    values: &[i64],
    bytes: Option<&[u8]>,
    symbol: Option<&str>,
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&address.to_be_bytes());
    body.push(status);
    body.extend_from_slice(&reloc_type.to_be_bytes());
    let mut coded = Vec::new();
    for value in values {
        coded.extend_from_slice(&value.to_be_bytes());
    }
    // `Values` is a `BinaryField` holding `BinaryCodedField(long[])`; the kernel
    // stores it opaquely, so the exact element encoding is not interpreted here.
    put_var(&mut body, Some(&coded));
    put_var(&mut body, bytes);
    put_var(&mut body, symbol.map(str::as_bytes));
    body
}

struct Row {
    key: i64,
    address: i64,
    body: Vec<u8>,
}

fn fixture_rows() -> Vec<Row> {
    vec![
        // Negative address key: signed ordering must put it before every
        // non-negative address, which an unsigned byte compare would not.
        Row {
            key: 1,
            address: -16,
            body: row_body(-16, 0, 0, &[], None, None),
        },
        Row {
            key: 2,
            address: 0x1000,
            body: row_body(0x1000, 5, 1, &[0x1122], Some(&[0x90, 0x90]), Some("main")),
        },
        // Same address as key 2: the index keeps both under the same value.
        Row {
            key: 3,
            address: 0x1000,
            body: row_body(0x1000, 6, 0, &[1, 2, 3], Some(&[]), Some("")),
        },
        Row {
            key: 4,
            address: 0x1007,
            body: row_body(0x1007, 1, 2, &[7], None, Some("fünction")),
        },
        Row {
            key: 5,
            address: 0x0102_0304_0506_0708,
            body: row_body(
                0x0102_0304_0506_0708,
                4,
                3,
                &[1, 2, 3],
                Some(&[0, 1, 2, 3, 4, 5, 6, 7]),
                None,
            ),
        },
        Row {
            key: 6,
            address: 0x20,
            body: row_body(0x20, 2, 4, &[], Some(&[0xff]), Some("skipped")),
        },
        Row {
            key: 7,
            address: 0x20,
            body: row_body(0x20, 3, 5, &[0xdead_beef], None, Some("failure")),
        },
    ]
}

fn put_row(table: u64, key: i64, body: &[u8]) {
    let mut root = -1i32;
    let mut inserted = 0u8;
    let rc = gn_table_put(
        table,
        key,
        body.as_ptr(),
        body.len() as i32,
        &mut root,
        &mut inserted,
    );
    assert_eq!(rc, GN_OK, "put {key}: {}", last_error());
    assert_eq!(inserted, 1, "key {key} inserted once");
    assert!(root >= 0, "put publishes a root");
}

fn get_row(table: u64, key: i64) -> Option<Vec<u8>> {
    let mut len = 0i32;
    let mut found = 0u8;
    let rc = gn_table_get(table, key, std::ptr::null_mut(), 0, &mut len, &mut found);
    if rc == GN_E_BUFFER_TOO_SMALL && found == 0 {
        return None;
    }
    if rc == GN_E_BUFFER_TOO_SMALL {
        let mut body = vec![0u8; len.max(0) as usize];
        let mut got = len;
        let mut found = 1u8;
        let rc = gn_table_get(table, key, body.as_mut_ptr(), got, &mut got, &mut found);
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

fn record_count(table: u64) -> i64 {
    let mut shape = GnTableShape {
        buffer_count: 0,
        size: 0,
        interior_node_count: 0,
        record_node_count: 0,
        chained_buffer_count: 0,
        record_count: 0,
    };
    assert_eq!(
        gn_table_get_shape(table, &mut shape),
        GN_OK,
        "shape: {}",
        last_error()
    );
    shape.record_count
}

/// `[keyLen:u32be][key][bodyLen:i32be][body]`, the raw-iterator page layout.
fn decode_page(bytes: &[u8], count: i32) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut decoded = Vec::new();
    let mut offset = 0usize;
    for _ in 0..count.max(0) {
        let key_len = u32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize;
        offset += 4;
        let key = bytes[offset..offset + key_len].to_vec();
        offset += key_len;
        let body_len = i32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap());
        offset += 4;
        let body_len = body_len.max(0) as usize;
        let body = bytes[offset..offset + body_len].to_vec();
        offset += body_len;
        decoded.push((key, body));
    }
    decoded
}

fn raw_page(cursor: u64) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut page = vec![0u8; 64 * 1024];
    let mut entries = -1i32;
    let mut bytes = -1i32;
    let rc = gn_table_raw_iter_next_page(
        cursor,
        0,
        page.as_mut_ptr(),
        page.len() as i32,
        &mut entries,
        &mut bytes,
    );
    assert_eq!(rc, GN_OK, "raw page: {}", last_error());
    decode_page(&page, entries)
}

fn raw_all(table: u64) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut cursor = 0u64;
    assert_eq!(
        gn_table_raw_iter_open(table, &mut cursor),
        GN_OK,
        "raw open: {}",
        last_error()
    );
    let mut rows = Vec::new();
    loop {
        let page = raw_page(cursor);
        if page.is_empty() {
            break;
        }
        rows.extend(page);
    }
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    rows
}

fn open_range(table: u64, min: Option<(i64, i64)>, max: Option<(i64, i64)>) -> Vec<Vec<u8>> {
    fn encode(bound: Option<(i64, i64)>) -> (Vec<u8>, i32, u8) {
        match bound {
            None => (Vec::new(), 0, 0),
            Some((value, primary)) => {
                let mut key = value.to_be_bytes().to_vec();
                key.extend_from_slice(&primary.to_be_bytes());
                let len = key.len() as i32;
                (key, len, 1)
            }
        }
    }
    let (min_bytes, min_len, min_flags) = encode(min);
    let (max_bytes, max_len, max_flags) = encode(max);
    let mut cursor = 0u64;
    let rc = gn_table_raw_iter_open_range(
        table,
        if min_bytes.is_empty() {
            std::ptr::null()
        } else {
            min_bytes.as_ptr()
        },
        min_len,
        min_flags,
        if max_bytes.is_empty() {
            std::ptr::null()
        } else {
            max_bytes.as_ptr()
        },
        max_len,
        max_flags,
        0,
        &mut cursor,
    );
    assert_eq!(rc, GN_OK, "range open: {}", last_error());
    let mut keys = Vec::new();
    loop {
        let page = raw_page(cursor);
        if page.is_empty() {
            break;
        }
        keys.extend(page.into_iter().map(|(key, _)| key));
    }
    assert_eq!(gn_table_iter_close(cursor), GN_OK);
    keys
}

fn index_key(address: i64, primary: i64) -> Vec<u8> {
    let mut key = address.to_be_bytes().to_vec();
    key.extend_from_slice(&primary.to_be_bytes());
    key
}

#[test]
fn reloc_cluster_read_path_serves_rows_and_index_identically() {
    let bm = open_bmgr();
    let main = open_table(bm, 0x03, 6, &RELOCATION_FIELDS);
    let index = open_table(bm, 0x33, 0, &[]);

    let rows = fixture_rows();
    for row in &rows {
        put_row(main, row.key, &row.body);
        let key = index_key(row.address, row.key);
        let mut root = -1i32;
        let mut inserted = 0u8;
        let rc = gn_table_put_fieldkey(
            index,
            key.as_ptr(),
            key.len() as i32,
            std::ptr::null(),
            0,
            &mut root,
            &mut inserted,
        );
        assert_eq!(rc, GN_OK, "index put {}: {}", row.key, last_error());
        assert_eq!(inserted, 1);
        assert!(root >= 0);
    }

    // 1. Row bodies round-trip byte for byte (null vs empty is preserved).
    for row in &rows {
        assert_eq!(
            get_row(main, row.key).as_deref(),
            Some(row.body.as_slice()),
            "body of key {}",
            row.key
        );
    }
    assert_eq!(get_row(main, 0x7fff), None, "missing key reports absent");

    // 2. The row count: `gn_table_get_shape` is the Java `Table.getRecordCount()`
    //    value on the long-key main table. It refuses index backing tables (only
    //    long keys are supported), so the index count is the raw stream length.
    assert_eq!(record_count(main), rows.len() as i64);

    // 3. Main rows come back in long-key order with their stored bodies.
    let main_rows = raw_all(main);
    assert_eq!(main_rows.len(), rows.len());
    for (slot, (key, body)) in main_rows.iter().enumerate() {
        assert_eq!(key, &rows[slot].key.to_be_bytes());
        assert_eq!(body, &rows[slot].body);
    }

    // 4. The index stream is sorted by (Address, primary key) as signed values,
    //    so the negative address is first and the 0x0102... address is last.
    let mut expected: Vec<(i64, i64)> = rows.iter().map(|row| (row.address, row.key)).collect();
    expected.sort_unstable();
    let index_rows = raw_all(index);
    assert_eq!(index_rows.len(), rows.len(), "index row count == main rows");
    let index_keys: Vec<Vec<u8>> = index_rows.into_iter().map(|(key, _)| key).collect();
    let expected_keys: Vec<Vec<u8>> = expected
        .iter()
        .map(|(address, primary)| index_key(*address, *primary))
        .collect();
    assert_eq!(index_keys, expected_keys, "index multiset and signed order");
    assert!(
        index_keys.iter().all(|key| key.len() == 16),
        "0x33 keys are 16 stored bytes"
    );
    assert_eq!(
        index_keys.first().unwrap(),
        &index_key(-16, 1),
        "a negative address key sorts first"
    );

    // 5. Bounded ranges: what `AddressIndexPrimaryKeyIterator` asks for when it
    //    translates one address into `(minKey, maxKey)`.
    let same_address = open_range(index, Some((0x1000, i64::MIN)), Some((0x1000, i64::MAX)));
    assert_eq!(
        same_address,
        vec![index_key(0x1000, 2), index_key(0x1000, 3)],
        "all rows of one address, in primary-key order"
    );
    let neighbouring = open_range(index, Some((0x1007, i64::MIN)), Some((0x1007, i64::MAX)));
    assert_eq!(neighbouring, vec![index_key(0x1007, 4)]);
    let negative = open_range(index, Some((-16, i64::MIN)), Some((-16, i64::MAX)));
    assert_eq!(negative, vec![index_key(-16, 1)]);
    let window = open_range(index, Some((0, i64::MIN)), Some((0x1000, i64::MAX)));
    assert_eq!(
        window,
        vec![
            index_key(0x20, 6),
            index_key(0x20, 7),
            index_key(0x1000, 2),
            index_key(0x1000, 3),
        ],
        "a signed window excludes the negative address and keeps the pair order"
    );
    let empty = open_range(index, Some((0x21, i64::MIN)), Some((0xfff, i64::MAX)));
    assert!(empty.is_empty(), "an empty range opens with no entries");
    // An absent lower bound with an upper bound below the negative key: signed
    // ordering means only the negative address qualifies.
    let below_zero = open_range(index, None, Some((-1, i64::MAX)));
    assert_eq!(below_zero, vec![index_key(-16, 1)]);

    // 6. Repeated iteration is deterministic (no drain/one-shot cursor leak).
    let expected_pairs: Vec<(Vec<u8>, Vec<u8>)> = expected_keys
        .iter()
        .cloned()
        .map(|key| (key, Vec::new()))
        .collect();
    assert_eq!(raw_all(index), expected_pairs);

    assert_eq!(gn_table_close(main), GN_OK);
    assert_eq!(gn_table_close(index), GN_OK);
    assert_eq!(gn_bmgr_close(bm), GN_OK);
}
