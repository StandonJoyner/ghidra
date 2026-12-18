//! LS-4 A13 W2 (DA179): `File Bytes` V0 row create, kernel half.
//!
//! Java `FileBytesAdapterV0.createFileBytes` passes the five column values of
//! the V0 schema (`Filename` String, `Offset` Long, `Size` Long,
//! `Chain Buffer IDs` Binary `int[]`, `Layered Chain Buffer IDs` Binary
//! `int[]`, `FileBytesAdapterV0.java:32-40`). The kernel validates them,
//! allocates the record key with the table allocator and stores the row in one
//! write-locked step ([`crate::db::table::put_body_with_allocated_key`]), so two
//! concurrent creates can not receive the same key.
//!
//! The row body is the `DBRecord.write` byte string, so it is byte-identical to
//! the Java encoder:
//!
//! ```text
//! [be32 len][UTF-8 filename]
//! [be64 offset]
//! [be64 size]
//! [be32 2+4n][0x04][0x00][n * be32 chain id]
//! [be32 2+4m][0x04][0x00][m * be32 layered id]
//! ```
//!
//! `StringField.write` emits `be32 length + bytes` (`db/StringField.java:108`)
//! and `BinaryCodedField(int[])` emits `INT_ARRAY (4)`, a null flag (`0`) and
//! big-endian ints (`db/BinaryCodedField.java:163-178`), wrapped by
//! `BinaryField.write`'s length prefix (`db/BinaryField.java:95-101`).
//!
//! Out of scope by the approved W0 sheet: `deleteFileBytes`, `refresh`, chain
//! buffer creation/chunking and every address-arithmetic helper stay in Java.
//! The C declaration for this export is owned by W1 and is not part of this
//! file; the symbol name and signature follow the W0 sheet verbatim.
//!
//! Root publication (T2 #1): the create bypasses `Table.putRecord`, so it
//! reports the root its write produced through the mandatory
//! `int64_t *out_root`; Java writes it into the master `TableRecord` before it
//! maps the return code. A refusal that wrote nothing reports the root the
//! table had on entry, and a bad handle leaves the fail-closed `-1`.
//!
//! Errors (T2 #3): a column the codec refuses is `GN_E_ROW_INVALID` (-14) and
//! a key that already exists is `GN_E_DUPLICATE_KEY` (-12); pure descriptor
//! errors (null out pointer, null row, null id array with a positive count)
//! stay `GN_E_ILLEGAL_ARG` (-4).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::slice;

use crate::db::table;
use crate::{set_err, GN_E_ILLEGAL_ARG, GN_E_INTERNAL, GN_OK};

/// A column value the row codec refuses (name length, `size`, id counts or id
/// values).
const GN_E_ROW_INVALID: i32 = -14;

/// Upper bound for either id array, matching the W0 sheet's `1 << 20`.
const MAX_IDS: i32 = 1 << 20;

/// Upper bound for the file name, the W0 sheet's string-length policy.
const MAX_NAME_LEN: i32 = 65_535;

/// One V0 `File Bytes` row (`gn_file_bytes_row_v0` in the W0 sheet).
///
/// Layout is the published C struct: pointer, `i32`, `i64`, `i64`, pointer,
/// `i32`, pointer, `i32` with natural alignment (64 bytes on a 64-bit target).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GnFileBytesRowV0 {
    pub filename_utf8: *const u8,
    pub filename_len: i32,
    pub offset: i64,
    pub size: i64,
    pub chain_ids: *const i32,
    pub chain_count: i32,
    pub layered_ids: *const i32,
    pub layered_count: i32,
}

fn illegal(message: &str) -> i32 {
    set_err(message, GN_E_ILLEGAL_ARG);
    GN_E_ILLEGAL_ARG
}

fn row_invalid(message: &str) -> i32 {
    set_err(message, GN_E_ROW_INVALID);
    GN_E_ROW_INVALID
}

fn push_be4(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// Append one `BinaryCodedField(int[])` payload: `be32 (2 + 4n)`, type 4,
/// null flag 0, then the big-endian ids.
fn push_int_array(out: &mut Vec<u8>, ids: &[i32]) {
    push_be4(out, 2 + 4 * ids.len() as i32);
    out.push(4);
    out.push(0);
    for id in ids {
        out.extend_from_slice(&id.to_be_bytes());
    }
}

/// Copy one caller-owned byte string, enforcing the name policy.
///
/// `len == 0` is an empty name (legal for a `StringField`); a NULL pointer is
/// only legal together with `len == 0`, and a negative or oversized length is
/// refused before any read, so a bad descriptor can not walk foreign memory.
fn read_name(pointer: *const u8, len: i32) -> Result<&'static [u8], i32> {
    if !(0..=MAX_NAME_LEN).contains(&len) {
        return Err(row_invalid("file bytes filename length out of range"));
    }
    if len == 0 {
        return Ok(&[]);
    }
    if pointer.is_null() {
        return Err(illegal("null file bytes filename"));
    }
    // Safety: the caller passes `len` readable bytes for the duration of the
    // call, and `len` is bounded above before the slice is formed.
    Ok(unsafe { slice::from_raw_parts(pointer, len as usize) })
}

/// Copy one caller-owned `int[]`, enforcing the count and id policies.
fn read_ids(pointer: *const i32, count: i32, what: &str) -> Result<&'static [i32], i32> {
    if !(0..=MAX_IDS).contains(&count) {
        return Err(row_invalid(match what {
            "chain" => "file bytes chain id count out of range",
            _ => "file bytes layered id count out of range",
        }));
    }
    if count == 0 {
        return Ok(&[]);
    }
    if pointer.is_null() {
        return Err(illegal(match what {
            "chain" => "null file bytes chain id pointer",
            _ => "null file bytes layered id pointer",
        }));
    }
    // Safety: the caller passes `count` readable `int32_t` values; `count` is
    // bounded above before the slice is formed.
    Ok(unsafe { slice::from_raw_parts(pointer, count as usize) })
}

/// Validate the row and encode the five columns (no table access).
fn encode_row(row: &GnFileBytesRowV0) -> Result<Vec<u8>, i32> {
    let name = read_name(row.filename_utf8, row.filename_len)?;
    if row.size < 0 {
        return Err(row_invalid("negative file bytes size"));
    }
    if row.chain_count != row.layered_count {
        return Err(row_invalid(
            "chain and layered id counts must be equal (one layered buffer per original)",
        ));
    }
    let chain = read_ids(row.chain_ids, row.chain_count, "chain")?;
    let layered = read_ids(row.layered_ids, row.layered_count, "layered")?;
    if chain.iter().chain(layered.iter()).any(|id| *id <= 0) {
        return Err(row_invalid("buffer ids must be positive"));
    }

    let mut body = Vec::with_capacity(4 + name.len() + 16 + 2 * (4 + 2 + 4 * chain.len()));
    push_be4(&mut body, name.len() as i32);
    body.extend_from_slice(name);
    body.extend_from_slice(&row.offset.to_be_bytes());
    body.extend_from_slice(&row.size.to_be_bytes());
    push_int_array(&mut body, chain);
    push_int_array(&mut body, layered);
    Ok(body)
}

/// Create one `File Bytes` row and return its key.
///
/// * `row` - the five column values; ranges are validated before any write.
/// * `out_key` - the allocated record key (0 on failure).
/// * `out_inserted` - 1 on success; a create never replaces, so 0 is the
///   `GN_E_DUPLICATE_KEY` collision path.
/// * `out_root` - mandatory (T2 #1): the root after this write, the entry root
///   when nothing was written, `-1` for a bad handle.
///
/// Errors: `GN_E_ILLEGAL_ARG` (-4) on a bad descriptor (null out pointer, null
/// row, null id array with a positive count), `GN_E_ROW_INVALID` (-14) on a
/// column the codec refuses, `GN_E_DUPLICATE_KEY` (-12) when the peeked key
/// already exists or the engine reports a replace, `GN_E_BAD_HANDLE` (-100) for
/// a dead table handle, the engine's own code for a lower-layer write failure.
#[no_mangle]
pub extern "C" fn gn_fb_append_row(
    table_handle: u64,
    row: *const GnFileBytesRowV0,
    out_key: *mut i64,
    out_inserted: *mut u8,
    out_root: *mut i64,
) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| {
        append_impl(table_handle, row, out_key, out_inserted, out_root)
    })) {
        Ok(code) => code,
        Err(_) => {
            set_err("panic", GN_E_INTERNAL);
            GN_E_INTERNAL
        }
    }
}

fn append_impl(
    table_handle: u64,
    row: *const GnFileBytesRowV0,
    out_key: *mut i64,
    out_inserted: *mut u8,
    out_root: *mut i64,
) -> i32 {
    // Fail-closed outputs first: a bad *row* still reports 0/0, so Java never
    // sees a stale key on an error path. This is the order W1's sibling export
    // uses (`gn_addr_map_append_entry`), and the contract behind
    // "out_inserted = 0 is GN_E_DUPLICATE_KEY" in the W0 sheet.
    if out_key.is_null() || out_inserted.is_null() || out_root.is_null() {
        return illegal("null out pointer");
    }
    // Safety: all out pointers were null-checked above.
    unsafe {
        *out_key = 0;
        *out_inserted = 0;
        *out_root = -1;
    }
    if row.is_null() {
        return illegal("null file bytes row");
    }
    // Seed the root before the row is encoded: a content refusal wrote nothing,
    // so Java must rewrite the master record with the tree it already has.
    match table::current_root(table_handle) {
        // Safety: `out_root` was null-checked above.
        Ok(root) => unsafe { *out_root = i64::from(root) },
        // A bad handle keeps the fail-closed -1 and reports its own code.
        Err(code) => return code,
    }
    // Safety: `row` is non-NULL and points at one caller-owned struct.
    let row = unsafe { &*row };
    let body = match encode_row(row) {
        Ok(body) => body,
        Err(code) => return code,
    };
    match table::put_body_with_allocated_key(table_handle, &body) {
        Ok((key, written_root, true)) => {
            // Safety: all three pointers were null-checked above.
            unsafe {
                *out_key = key;
                *out_inserted = 1;
                *out_root = i64::from(written_root);
            }
            GN_OK
        }
        Ok((_key, written_root, false)) => {
            // A create must never replace; the engine checks absence first, so
            // this is only reachable if that contract changes.
            set_err("record key already exists", table::GN_E_DUPLICATE_KEY);
            // Safety: checked above; the replace left the tree at this root.
            unsafe { *out_root = i64::from(written_root) };
            table::GN_E_DUPLICATE_KEY
        }
        // The collision and the lower-layer refusals wrote nothing, so
        // `*out_root` already carries the entry root.
        Err(code) => code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ffi_bmgr::{gn_bmgr_dispose, gn_bmgr_open};
    use crate::db::ffi_table::{
        gn_table_clear_keys, gn_table_close, gn_table_dispose, gn_table_get, gn_table_get_shape,
        gn_table_has, gn_table_open, gn_table_put, GnTableShape,
    };
    use std::ffi::CStr;

    const GN_E_BAD_HANDLE: i32 = -100;
    /// T2 (#3): the collision code, owned by the table module.
    const GN_E_DUPLICATE_KEY: i32 = -12;
    const LONG_KEY: u8 = 3;
    /// The real V0 schema: String, Long, Long, Binary, Binary.
    const FILE_BYTES_FIELDS: [u8; 5] = [4, 3, 3, 5, 5];
    const GET_CAP: usize = 4096;

    fn last_error() -> String {
        unsafe { CStr::from_ptr(crate::gn_last_error()) }
            .to_string_lossy()
            .into_owned()
    }

    fn open_table(bmgr: u64, fields: &[u8]) -> u64 {
        let mut table = 0u64;
        let rc = gn_table_open(
            bmgr,
            -1,
            LONG_KEY,
            0,
            fields.as_ptr(),
            fields.len() as i32,
            &mut table,
        );
        assert_eq!(rc, GN_OK, "table open failed: {}", last_error());
        assert_ne!(table, 0);
        table
    }

    struct Fixture {
        bmgr: u64,
        table: u64,
    }

    impl Fixture {
        fn new() -> Self {
            Self::with_fields(&FILE_BYTES_FIELDS)
        }

        fn with_fields(fields: &[u8]) -> Self {
            let mut bmgr = 0u64;
            let rc = gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut bmgr);
            assert_eq!(rc, GN_OK, "bmgr open failed: {}", last_error());
            Self {
                bmgr,
                table: open_table(bmgr, fields),
            }
        }

        fn get(&self, key: i64) -> Vec<u8> {
            let mut body = vec![0u8; GET_CAP];
            let mut len = -1i32;
            let mut found = 9u8;
            let rc = gn_table_get(
                self.table,
                key,
                body.as_mut_ptr(),
                GET_CAP as i32,
                &mut len,
                &mut found,
            );
            assert_eq!(rc, GN_OK, "get {key} failed: {}", last_error());
            assert_eq!(found, 1, "key {key} must exist");
            body.truncate(len as usize);
            body
        }

        fn row_count(&self) -> i64 {
            let mut shape = GnTableShape::default();
            let rc = gn_table_get_shape(self.table, &mut shape);
            assert_eq!(rc, GN_OK, "shape failed: {}", last_error());
            shape.record_count
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = gn_table_close(self.table);
            let _ = gn_table_dispose(self.table);
            gn_bmgr_dispose(self.bmgr);
        }
    }

    fn row<'a>(
        name: &'a [u8],
        offset: i64,
        size: i64,
        chain: &[i32],
        layered: &[i32],
    ) -> GnFileBytesRowV0 {
        GnFileBytesRowV0 {
            filename_utf8: name.as_ptr(),
            filename_len: name.len() as i32,
            offset,
            size,
            chain_ids: chain.as_ptr(),
            chain_count: chain.len() as i32,
            layered_ids: layered.as_ptr(),
            layered_count: layered.len() as i32,
        }
    }

    fn append(table: u64, row: &GnFileBytesRowV0) -> (i32, i64, u8, i64) {
        let mut key = -1i64;
        let mut inserted = 9u8;
        let mut root = -9i64;
        let rc = gn_fb_append_row(table, row, &mut key, &mut inserted, &mut root);
        (rc, key, inserted, root)
    }

    /// The encoded body must be exactly what Java's `DBRecord.write` produces.
    #[test]
    fn ls4_a13_fb_five_columns_encode_like_the_java_record() {
        let fixture = Fixture::new();
        let name = b"sample.bin";
        let row = row(name, 0x1122_3344_5566_7788, 3, &[5, 6], &[7, 8]);

        let (rc, key, inserted, root) = append(fixture.table, &row);
        assert_eq!(rc, GN_OK, "append failed: {}", last_error());
        assert_eq!((key, inserted), (0, 1));
        assert!(root >= 0, "a successful create publishes a real root");

        let mut expected = Vec::new();
        expected.extend_from_slice(&(name.len() as i32).to_be_bytes());
        expected.extend_from_slice(name);
        expected.extend_from_slice(&0x1122_3344_5566_7788i64.to_be_bytes());
        expected.extend_from_slice(&3i64.to_be_bytes());
        // BinaryCodedField(int[]) = [be32 10][0x04][0x00][be32 5][be32 6]
        expected.extend_from_slice(&10i32.to_be_bytes());
        expected.extend_from_slice(&[4, 0]);
        expected.extend_from_slice(&5i32.to_be_bytes());
        expected.extend_from_slice(&6i32.to_be_bytes());
        expected.extend_from_slice(&10i32.to_be_bytes());
        expected.extend_from_slice(&[4, 0]);
        expected.extend_from_slice(&7i32.to_be_bytes());
        expected.extend_from_slice(&8i32.to_be_bytes());

        assert_eq!(fixture.get(0), expected);
        assert_eq!(fixture.row_count(), 1);
    }

    /// UTF-8 is stored as its bytes, and an empty name is a zero-length prefix.
    #[test]
    fn ls4_a13_fb_names_are_utf8_length_prefixed() {
        let fixture = Fixture::new();
        let name = "π.bin".as_bytes();
        let first = row(name, 0, 1, &[1], &[2]);
        let (rc, key, _, root) = append(fixture.table, &first);
        assert_eq!(rc, GN_OK, "append failed: {}", last_error());
        assert_eq!(key, 0);
        assert!(root >= 0, "the first create publishes a root");
        let body = fixture.get(0);
        assert_eq!(&body[..4], &(name.len() as i32).to_be_bytes());
        assert_eq!(&body[4..4 + name.len()], name);

        let empty = row(&[], 0, 0, &[], &[]);
        let (rc, key, _, root) = append(fixture.table, &empty);
        assert_eq!(rc, GN_OK, "empty name failed: {}", last_error());
        assert_eq!(key, 1);
        assert!(root >= 0, "the second create publishes a root");
        let body = fixture.get(1);
        // An empty name only zeroes the name prefix; the row still carries the
        // Offset/Size columns and two empty BinaryCodedField prefixes.
        let mut expected = Vec::new();
        expected.extend_from_slice(&0i32.to_be_bytes());
        expected.extend_from_slice(&0i64.to_be_bytes());
        expected.extend_from_slice(&0i64.to_be_bytes());
        expected.extend_from_slice(&2i32.to_be_bytes());
        expected.extend_from_slice(&[4, 0]);
        expected.extend_from_slice(&2i32.to_be_bytes());
        expected.extend_from_slice(&[4, 0]);
        assert_eq!(body, expected);
        assert_eq!(body.len(), 4 + 8 + 8 + 6 + 6);
    }

    /// The second create gets the next key: the mark rises with the first put.
    #[test]
    fn ls4_a13_fb_consecutive_creates_do_not_collide() {
        let fixture = Fixture::new();
        let first = row(b"one", 0, 1, &[1], &[2]);
        let second = row(b"two", 0, 2, &[3], &[4]);
        assert_eq!(append(fixture.table, &first).0, GN_OK);
        let (rc, key, inserted, root) = append(fixture.table, &second);
        assert_eq!(rc, GN_OK, "second append failed: {}", last_error());
        assert_eq!((key, inserted), (1, 1));
        assert!(root >= 0, "the second create publishes a root");
        assert_eq!(fixture.row_count(), 2);
    }

    /// A peek that names a live key is refused with -12 and writes nothing.
    #[test]
    fn ls4_a13_fb_existing_key_is_refused_without_writing() {
        let fixture = Fixture::new();
        // Store row 0 directly, then reset the mark so the peek names it again.
        let mut root = -1i32;
        let mut inserted = 9u8;
        let rc = gn_table_put(
            fixture.table,
            0,
            b"occupied".as_ptr(),
            8,
            &mut root,
            &mut inserted,
        );
        assert_eq!(rc, GN_OK, "seed put failed: {}", last_error());
        assert_eq!(inserted, 1);
        assert_eq!(gn_table_clear_keys(fixture.table), GN_OK);

        let entry_root = table::current_root(fixture.table).expect("root of a live table");
        assert!(entry_root >= 0);

        let row = row(b"collision", 0, 1, &[1], &[2]);
        let (rc, key, inserted, root) = append(fixture.table, &row);
        assert_eq!(rc, GN_E_DUPLICATE_KEY, "{}", last_error());
        assert_eq!((key, inserted), (0, 0));
        assert_eq!(
            root,
            i64::from(entry_root),
            "a refused create reports the unchanged root"
        );
        assert_eq!(fixture.row_count(), 1, "the refused row must not be added");
        let mut found = 9u8;
        assert_eq!(gn_table_has(fixture.table, 0, &mut found), GN_OK);
        assert_eq!(found, 1);
    }

    /// A dead handle reaches the engine and is reported unchanged.
    #[test]
    fn ls4_a13_fb_bad_handle_is_reported() {
        let fixture = Fixture::new();
        let row = row(b"x", 0, 1, &[1], &[2]);
        let (rc, key, inserted, root) = append(0xDEAD_BEEF, &row);
        assert_eq!(rc, GN_E_BAD_HANDLE, "{}", last_error());
        assert_eq!((key, inserted, root), (0, 0, -1), "fail-closed");

        assert_eq!(gn_table_close(fixture.table), GN_OK);
        let (rc, key, inserted, root) = append(fixture.table, &row);
        assert!(rc < 0, "a closed table must be refused, got {rc}");
        assert_eq!((key, inserted), (0, 0));
        assert_eq!(root, -1);
    }

    /// Every descriptor problem is -4 or -14 and leaves the table untouched.
    #[test]
    fn ls4_a13_fb_malformed_descriptors_are_rejected_before_any_write() {
        let fixture = Fixture::new();
        let good = row(b"ok", 0, 1, &[1], &[2]);

        let mut key = 7i64;
        let mut inserted = 9u8;
        let mut root = 9i64;
        assert_eq!(
            gn_fb_append_row(
                fixture.table,
                std::ptr::null(),
                &mut key,
                &mut inserted,
                &mut root
            ),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!((key, inserted, root), (0, 0, -1));
        assert_eq!(
            gn_fb_append_row(
                fixture.table,
                &good,
                std::ptr::null_mut(),
                &mut inserted,
                &mut root
            ),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(
            gn_fb_append_row(
                fixture.table,
                &good,
                &mut key,
                std::ptr::null_mut(),
                &mut root
            ),
            GN_E_ILLEGAL_ARG
        );
        assert_eq!(
            gn_fb_append_row(
                fixture.table,
                &good,
                &mut key,
                &mut inserted,
                std::ptr::null_mut()
            ),
            GN_E_ILLEGAL_ARG,
            "out_root is mandatory"
        );

        // Column values are -14; a null pointer that goes with a positive
        // count is a descriptor problem and stays -4.
        let negative_size = row(b"ok", 0, -1, &[1], &[2]);
        assert_eq!(append(fixture.table, &negative_size).0, GN_E_ROW_INVALID);

        let mut mismatched = good;
        mismatched.layered_count = 2;
        assert_eq!(append(fixture.table, &mismatched).0, GN_E_ROW_INVALID);

        let zero_id = [0i32];
        let mut zero = good;
        zero.chain_ids = zero_id.as_ptr();
        assert_eq!(append(fixture.table, &zero).0, GN_E_ROW_INVALID);

        let negative_id = [-3i32];
        let mut negative = good;
        negative.layered_ids = negative_id.as_ptr();
        assert_eq!(append(fixture.table, &negative).0, GN_E_ROW_INVALID);

        let mut null_ids = good;
        null_ids.chain_ids = std::ptr::null();
        assert_eq!(append(fixture.table, &null_ids).0, GN_E_ILLEGAL_ARG);

        let mut too_many = good;
        too_many.chain_count = MAX_IDS + 1;
        too_many.layered_count = MAX_IDS + 1;
        assert_eq!(append(fixture.table, &too_many).0, GN_E_ROW_INVALID);

        let mut negative_count = good;
        negative_count.chain_count = -1;
        negative_count.layered_count = -1;
        assert_eq!(append(fixture.table, &negative_count).0, GN_E_ROW_INVALID);

        let mut null_name = good;
        null_name.filename_utf8 = std::ptr::null();
        assert_eq!(append(fixture.table, &null_name).0, GN_E_ILLEGAL_ARG);

        let mut long_name = good;
        long_name.filename_len = MAX_NAME_LEN + 1;
        assert_eq!(append(fixture.table, &long_name).0, GN_E_ROW_INVALID);

        let mut negative_name = good;
        negative_name.filename_len = -1;
        assert_eq!(append(fixture.table, &negative_name).0, GN_E_ROW_INVALID);

        assert_eq!(fixture.row_count(), 0, "no refusal may leave a row behind");
        // The same table still accepts a valid row afterwards.
        let (rc, _, _, root) = append(fixture.table, &good);
        assert_eq!(rc, GN_OK, "{}", last_error());
        assert!(root >= 0);
        assert_eq!(fixture.row_count(), 1);
    }

    /// A lower-layer refusal (here: a fixed-length schema that can not hold a
    /// variable row) propagates and writes nothing.
    #[test]
    fn ls4_a13_fb_lower_layer_failure_propagates() {
        // LONG-only fixed 8-byte schema: the encoded File Bytes body is longer.
        let fixture = Fixture::with_fields(&[3]);
        let row = row(b"too-long", 0, 1, &[1], &[2]);
        let (rc, key, inserted, root) = append(fixture.table, &row);
        assert!(
            rc < 0,
            "a body the engine refuses must surface its code, got {rc}"
        );
        assert_eq!((key, inserted), (0, 0));
        assert_eq!(root, -1, "an empty table still reports -1");
        assert_eq!(fixture.row_count(), 0);
    }
}
