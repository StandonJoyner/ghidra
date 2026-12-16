use super::*;
use std::ffi::CString;
use std::time::{SystemTime, UNIX_EPOCH};

const P1_BUFFER_SIZE: usize = 1019;

/// Hand-encoded Java VarRecNode with sorted records.
fn var_leaf(records: &[(i64, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0u8; P1_BUFFER_SIZE];
    bytes[0] = 1;
    put_i32(&mut bytes, 1, records.len() as i32);
    put_i32(&mut bytes, 5, -1);
    put_i32(&mut bytes, 9, -1);
    let mut offset = P1_BUFFER_SIZE;
    for (index, (key, body)) in records.iter().enumerate() {
        offset -= body.len();
        let entry = LEAF_HEADER + index * 13;
        put_i64(&mut bytes, entry, *key);
        put_i32(&mut bytes, entry + KEY_SIZE, offset as i32);
        bytes[25 + index * 13] = 0;
        bytes[offset..offset + body.len()].copy_from_slice(body);
    }
    bytes
}

/// An engine over the fixture's buffer manager with its own image store, so
/// the test can inspect the store without going through the handle registry.
fn standalone_engine(fixture: &Fixture, root: i32) -> engine::Engine {
    engine::Engine {
        bm: Arc::clone(&fixture.bm),
        images: Arc::new(Mutex::new(NodeImageStore::new())),
        scoped_cache: false,
        max_key_dirty: false,
        bmgr: fixture.handle,
        root,
        commit_failed: false,
        key_type: crate::db::btree::fieldkey::LONG_KEY_TYPE,
        fixed_length: None,
        schema_version: 7,
        field_types: vec![4],
        view_epoch: 0,
        root_image: None,
        max_key: i64::MIN,
        master: None,
        stored_schema_version: None,
    }
}

/// Read `key` through a read-only operation; the value proves which page
/// the descent actually used.
fn read_value(engine: &mut engine::Engine, key: i64) -> Vec<u8> {
    let root = engine.root;
    engine::with_node_cache(engine, true, |cache| {
        let node = cache.get(root)?;
        let leaf = node.as_var_leaf(cache).expect("variable leaf");
        let index = leaf.key_index(key);
        if index < 0 {
            return Ok(Vec::new());
        }
        leaf.body(index as usize)
    })
    .expect("read")
}

fn store_len(engine: &engine::Engine) -> usize {
    engine.images.lock().unwrap().len()
}

/// P6: the same engine with per-page version coherence instead of the
/// store-wide `mod_count` generation.
fn scoped_engine(fixture: &Fixture, root: i32) -> engine::Engine {
    let mut engine = standalone_engine(fixture, root);
    engine.scoped_cache = true;
    engine
}

fn temp_source(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "gn_p1_store_{}_{}_{}.gbf",
        tag,
        std::process::id(),
        nanos
    ));
    drop(crate::db::bfile::BufferFile::create(&path, P1_BUFFER_SIZE as i32).expect("create"));
    path
}

#[test]
fn a_store_hit_skips_buffer_manager_and_parse() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = standalone_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(store_len(&engine), 1, "the read imaged the leaf");

    // Replace the image with a page BufferMgr does not hold. A read that
    // still touches BufferMgr would return "ab"; only a store hit can see
    // the sentinel.
    engine
        .images
        .lock()
        .unwrap()
        .insert(root, Arc::new(var_leaf(&[(7, b"zz")])));
    assert_eq!(read_value(&mut engine, 7), b"zz".to_vec());
    assert_eq!(read_value(&mut engine, 7), b"zz".to_vec());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_direct_write_between_operations_is_not_served_from_the_store() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = standalone_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    engine
        .images
        .lock()
        .unwrap()
        .insert(root, Arc::new(var_leaf(&[(7, b"zz")])));

    // A BufferMgr write that bypasses the engine entirely: it bumps
    // mod_count but not the root, so only the entry generation check can
    // see it.
    fixture.replace(root, &var_leaf(&[(7, b"cd")]));

    assert_eq!(read_value(&mut engine, 7), b"cd".to_vec());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn an_unattributed_mod_count_inside_an_operation_clears_every_image() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = standalone_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    engine
        .images
        .lock()
        .unwrap()
        .insert(root, Arc::new(var_leaf(&[(7, b"zz")])));

    // A write this operation cannot attribute to its own releases: a direct
    // BufferMgr mutation, i.e. a writer it cannot see.
    engine::with_node_cache(&mut engine, true, |_cache| {
        let mut bm = fixture.bm.lock().unwrap();
        let (id, plane) = bm
            .create_buffer()
            .unwrap_or_else(|e| panic!("{}", e.message()));
        bm.release_buffer(id, &plane, true, false)
            .unwrap_or_else(|e| panic!("{}", e.message()));
        Ok(())
    })
    .expect("operation");

    assert_eq!(
        store_len(&engine),
        0,
        "M_end - M0 != k drops the whole store"
    );
    assert_eq!(
        read_value(&mut engine, 7),
        b"ab".to_vec(),
        "the stale image is not served"
    );
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_committed_write_evicts_every_id_it_touched() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = standalone_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(store_len(&engine), 1);

    engine::with_node_cache(&mut engine, false, |cache| {
        let node = cache.get(root)?;
        let mut leaf = node.as_var_leaf(cache).expect("variable leaf");
        assert!(leaf.update(0, b"cd")?);
        node.write(cache, true)?;
        Ok(())
    })
    .expect("write");

    assert_eq!(store_len(&engine), 0, "commit drops every touched image");
    assert_eq!(read_value(&mut engine, 7), b"cd".to_vec());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_page_stamp_moves_only_for_the_page_that_was_written() {
    let fixture = Fixture::new();
    let first = fixture.install(&var_leaf(&[(7, b"ab")]));
    let second = fixture.install(&var_leaf(&[(9, b"cd")]));

    let before_first = fixture.bm.lock().unwrap().page_version(first);
    let before_second = fixture.bm.lock().unwrap().page_version(second);
    assert!(before_first.is_some());
    assert_ne!(before_first, before_second);

    fixture.replace(first, &var_leaf(&[(7, b"zz")]));

    let after_first = fixture.bm.lock().unwrap().page_version(first);
    let after_second = fixture.bm.lock().unwrap().page_version(second);
    assert_ne!(after_first, before_first, "the written page is re-stamped");
    assert_eq!(
        after_second, before_second,
        "an unrelated page keeps its stamp"
    );
}

#[test]
fn a_scoped_store_keeps_its_images_across_an_unrelated_write() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = scoped_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(store_len(&engine), 1);

    // A write to a different buffer id (another table, or a direct
    // BufferMgr writer) must not drop this tree's images.
    engine::with_node_cache(&mut engine, true, |_cache| {
        let mut bm = fixture.bm.lock().unwrap();
        let (id, plane) = bm
            .create_buffer()
            .unwrap_or_else(|e| panic!("{}", e.message()));
        bm.release_buffer(id, &plane, true, false)
            .unwrap_or_else(|e| panic!("{}", e.message()));
        Ok(())
    })
    .expect("operation");

    assert_eq!(store_len(&engine), 1, "an unrelated write keeps the image");
    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_scoped_store_drops_an_image_whose_page_stamp_moved() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let mut engine = scoped_engine(&fixture, root);

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());

    // A direct BufferMgr write to this very page re-stamps it; the image
    // taken at the old stamp must be dropped, not served.
    fixture.replace(root, &var_leaf(&[(7, b"cd")]));

    assert_eq!(read_value(&mut engine, 7), b"cd".to_vec());
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_scoped_commit_evicts_only_the_ids_it_touched() {
    let fixture = Fixture::new();
    let first = fixture.install(&var_leaf(&[(7, b"ab")]));
    let second = fixture.install(&var_leaf(&[(9, b"cd")]));
    let mut engine = scoped_engine(&fixture, first);
    engine.root = first;

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    engine::with_node_cache(&mut engine, true, |cache| {
        cache.get(second)?;
        Ok(())
    })
    .expect("read second");
    assert_eq!(store_len(&engine), 2);

    engine::with_node_cache(&mut engine, false, |cache| {
        let node = cache.get(second)?;
        node.write(cache, true)?;
        Ok(())
    })
    .expect("write second");

    let mut store = engine.images.lock().unwrap();
    assert!(
        store.get(first).is_some(),
        "an untouched image survives the commit"
    );
    assert!(store.get(second).is_none(), "a touched image is evicted");
}

#[test]
fn image_store_evicts_by_budget_and_by_id() {
    let mut store = NodeImageStore::with_budget(300);
    for id in 0..3 {
        store.insert(id, Arc::new(vec![0u8; 100]));
    }
    assert_eq!(store.len(), 3);
    assert_eq!(store.used_bytes(), 300);

    assert!(store.get(0).is_some());
    store.insert(3, Arc::new(vec![0u8; 100]));
    assert_eq!(store.len(), 3, "the byte budget keeps three images");
    assert!(
        store.get(1).is_none(),
        "the least recently used id is evicted"
    );

    assert!(store.remove(0));
    assert_eq!(store.used_bytes(), 200);
    assert!(store.get(2).is_some());
    assert!(store.get(3).is_some());
    assert!(!store.remove(99));
}

#[test]
fn a_store_hit_borrows_the_image_for_reads_but_never_for_writes() {
    let fixture = Fixture::new();
    let original = var_leaf(&[(7, b"ab")]);
    let root = fixture.install(&original);
    let store = Arc::new(Mutex::new(NodeImageStore::new()));
    let image = Arc::new(var_leaf(&[(7, b"ab")]));
    store.lock().unwrap().insert(root, Arc::clone(&image));

    // Read path: the node reads the image in place, so its bytes are the
    // very allocation the store hands out.
    let mut cache = OpJournal::with_store(Arc::clone(&fixture.bm), Arc::clone(&store), true);
    let node = cache.get(root).unwrap();
    assert!(node.borrows_image(&image), "a store hit copied the page");
    assert_eq!(node.buffer().as_ptr(), image.as_ptr());
    assert_eq!(&node.buffer()[..original.len()], &original[..]);
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);

    // Write path: a shared image is never handed to a writer (that would
    // force a 16 KiB copy-on-write promotion). The BufferMgr plane is used
    // instead, and the snapshot taken by an arbitrary mutable borrow is a
    // copy of that plane.
    let mut cache = OpJournal::with_store(Arc::clone(&fixture.bm), Arc::clone(&store), false);
    let node = cache.get(root).unwrap();
    assert!(
        node.owns_bytes(),
        "a write operation borrowed the shared image"
    );
    assert!(!node.has_original_snapshot());
    assert_eq!(&node.buffer()[..original.len()], &original[..]);
    node.bytes_mut()[100] = 0x11;
    assert!(node.has_original_snapshot());
    let working_ptr = node.buffer().as_ptr();
    assert_ne!(working_ptr, image.as_ptr());
    node.bytes_mut()[101] = 0x22;
    assert_eq!(
        node.buffer().as_ptr(),
        working_ptr,
        "second write copied again"
    );
    assert_eq!(
        &node.buffer()[..original.len()],
        &{
            let mut mutated = original.clone();
            mutated[100] = 0x11;
            mutated[101] = 0x22;
            mutated
        }[..]
    );
    assert_eq!(&node.original_snapshot()[..original.len()], &original[..]);
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_write_operation_never_images_a_page_it_reads() {
    let fixture = Fixture::new();
    let root = fixture.install(&var_leaf(&[(7, b"ab")]));
    let store = Arc::new(Mutex::new(NodeImageStore::new()));

    let mut cache = OpJournal::with_store(Arc::clone(&fixture.bm), Arc::clone(&store), false);
    let node = cache.get(root).unwrap();
    assert!(node.owns_bytes(), "a miss should keep the BufferMgr plane");
    assert_eq!(store.lock().unwrap().len(), 0, "a write op imaged a page");
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 1);
    node.write(&mut cache, true).unwrap();
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_read_only_miss_images_through_the_same_allocation_it_reads() {
    let fixture = Fixture::new();
    let original = var_leaf(&[(7, b"ab")]);
    let root = fixture.install(&original);
    let store = Arc::new(Mutex::new(NodeImageStore::new()));

    let mut cache = OpJournal::with_store(Arc::clone(&fixture.bm), Arc::clone(&store), true);
    let node = cache.get(root).unwrap();
    let image = store
        .lock()
        .unwrap()
        .get(root)
        .expect("the miss imaged the leaf");
    assert!(
        node.borrows_image(&image),
        "the read copied the fresh image"
    );
    assert_eq!(node.buffer().as_ptr(), image.as_ptr());
    drop(node);
    cache.release_all().unwrap();
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
}

#[test]
fn a_second_manager_on_the_same_file_disables_the_store() {
    let path = temp_source("shared");
    let c_path = CString::new(path.to_str().expect("path")).expect("cstring");
    let mut h1 = 0u64;
    let mut h2 = 0u64;
    assert_eq!(
        ffi_bmgr::gn_bmgr_open(
            c_path.as_ptr(),
            P1_BUFFER_SIZE as i32,
            64 * 1024,
            10,
            &mut h1
        ),
        crate::GN_OK
    );
    let bm1 = ffi_bmgr::lookup_cell(h1).expect("manager 1");
    assert!(!bm1.lock().unwrap().is_shared());

    assert_eq!(
        ffi_bmgr::gn_bmgr_open(
            c_path.as_ptr(),
            P1_BUFFER_SIZE as i32,
            64 * 1024,
            10,
            &mut h2
        ),
        crate::GN_OK
    );
    let bm2 = ffi_bmgr::lookup_cell(h2).expect("manager 2");
    assert!(bm1.lock().unwrap().is_shared());
    assert!(bm2.lock().unwrap().is_shared());

    let root = {
        let mut bm = bm1.lock().unwrap();
        let (id, mut plane) = bm.create_buffer().expect("buffer");
        let page = var_leaf(&[(7, b"ab")]);
        plane.copy_from_slice(&page);
        bm.release_buffer(id, &plane, true, false).expect("release");
        id
    };
    let mut engine = engine::Engine {
        bm: Arc::clone(&bm1),
        images: Arc::new(Mutex::new(NodeImageStore::new())),
        scoped_cache: false,
        max_key_dirty: false,
        bmgr: h1,
        root,
        commit_failed: false,
        key_type: crate::db::btree::fieldkey::LONG_KEY_TYPE,
        fixed_length: None,
        schema_version: 7,
        field_types: vec![4],
        view_epoch: 0,
        root_image: None,
        max_key: i64::MIN,
        master: None,
        stored_schema_version: None,
    };

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(
        store_len(&engine),
        0,
        "a shared manager never images a page"
    );
    assert_eq!(bm1.lock().unwrap().lock_count(), 0);

    drop(bm2);
    assert_eq!(ffi_bmgr::gn_bmgr_dispose(h2), crate::GN_OK);
    assert!(
        !bm1.lock().unwrap().is_shared(),
        "the last drop clears the count"
    );

    assert_eq!(read_value(&mut engine, 7), b"ab".to_vec());
    assert_eq!(store_len(&engine), 1, "a single manager images again");

    drop(engine);
    drop(bm1);
    assert_eq!(ffi_bmgr::gn_bmgr_dispose(h1), crate::GN_OK);
    let _ = std::fs::remove_file(&path);
}

/// Regression: a disposed manager must stop counting as an open manager
/// on its source path. A surviving `Arc<Mutex<Bm>>` (the thread-local
/// OpJournal pool keeps the last manager's Arc) must not keep the
/// `PathShare` alive, or reopening the same file after a dispose reports
/// count 2 and NativeTableStorage falls back to the Java table.
#[test]
fn a_disposed_manager_no_longer_counts_as_open() {
    let path = temp_source("disposed_share");
    let c_path = CString::new(path.to_str().expect("path")).expect("cstring");
    let mut h1 = 0u64;
    assert_eq!(
        ffi_bmgr::gn_bmgr_open(
            c_path.as_ptr(),
            P1_BUFFER_SIZE as i32,
            64 * 1024,
            10,
            &mut h1
        ),
        crate::GN_OK
    );
    let bm1 = ffi_bmgr::lookup_cell(h1).expect("manager 1");
    assert_eq!(bm1.lock().unwrap().shared_handle_count(), 1);
    assert!(!bm1.lock().unwrap().is_shared());

    // Simulate the thread-local OpJournal pool: a strong Arc to the
    // manager that outlives the FFI handle and the dispose call.
    let survivor = Arc::clone(&bm1);

    assert_eq!(ffi_bmgr::gn_bmgr_dispose(h1), crate::GN_OK);
    assert!(survivor.lock().unwrap().is_disposed());
    assert_eq!(
        survivor.lock().unwrap().shared_handle_count(),
        0,
        "a disposed manager must release its path registration"
    );

    let mut h2 = 0u64;
    assert_eq!(
        ffi_bmgr::gn_bmgr_open(
            c_path.as_ptr(),
            P1_BUFFER_SIZE as i32,
            64 * 1024,
            10,
            &mut h2
        ),
        crate::GN_OK
    );
    let bm2 = ffi_bmgr::lookup_cell(h2).expect("manager 2");
    assert_eq!(
        bm2.lock().unwrap().shared_handle_count(),
        1,
        "the disposed manager must not keep the path shared"
    );
    assert!(!bm2.lock().unwrap().is_shared());

    assert_eq!(ffi_bmgr::gn_bmgr_dispose(h2), crate::GN_OK);
    drop(survivor);
    let _ = std::fs::remove_file(&path);
}
