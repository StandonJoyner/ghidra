/// P5: a window read fetches pages per leaf, never per record.
use super::*;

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
        fixed_length: Some(2),
        schema_version: 7,
        field_types: vec![3, 0],
        view_epoch: 0,
        root_image: None,
        max_key: i64::MIN,
        master: None,
        stored_schema_version: None,
    }
}

fn bounds() -> crate::db::table::Bounds {
    crate::db::table::Bounds {
        min_key: i64::MIN,
        max_key: i64::MAX,
        start_key: i64::MIN,
        start_inclusive: true,
    }
}

/// One fixed leaf holding `keys`, no interior node: `root` is the leaf.
fn single_leaf(fixture: &Fixture, keys: &[i64]) -> i32 {
    fixture.install(&fixed_leaf_keys(keys, -1, -1))
}

/// Two linked leaves below one interior root; returns the root id.
fn two_leaves(fixture: &Fixture) -> i32 {
    let left_keys: Vec<i64> = (0..40).collect();
    let right_keys: Vec<i64> = (40..80).collect();
    let right = fixture.install(&fixed_leaf_keys(&right_keys, -1, -1));
    let left = fixture.install(&fixed_leaf_keys(&left_keys, -1, right));
    fixture.replace(right, &fixed_leaf_keys(&right_keys, left, -1));
    fixture.install(&interior_children(&[(0, left), (40, right)]))
}

fn read_window(
    engine: &mut engine::Engine,
    root: i32,
    start: i64,
    direction: crate::db::table::Direction,
    max_records: usize,
) -> (i32, usize) {
    engine::with_node_cache(engine, true, |cache| {
        let page = super::super::cursor::read_page(
            cache,
            root,
            Some(2),
            bounds(),
            start,
            direction,
            4096,
            None,
            max_records,
        )?;
        Ok((page.page.count, cache.touched().len()))
    })
    .expect("window read")
}

#[test]
fn one_leaf_window_touches_one_page_regardless_of_record_count() {
    let fixture = Fixture::new();
    let keys: Vec<i64> = (0..80).collect();
    let root = single_leaf(&fixture, &keys);
    let mut engine = standalone_engine(&fixture, root);

    let (count_one, touched_one) = read_window(
        &mut engine,
        root,
        0,
        crate::db::table::Direction::Forward,
        1,
    );
    let (count_64, touched_64) = read_window(
        &mut engine,
        root,
        0,
        crate::db::table::Direction::Forward,
        64,
    );
    assert_eq!(count_one, 1);
    assert_eq!(count_64, 64);
    assert_eq!(touched_one, 1, "one leaf, one get");
    assert_eq!(
        touched_64, touched_one,
        "the page cache covers the whole window: 64 records cost the same one get"
    );
}

#[test]
fn cross_leaf_window_touches_pages_per_leaf_not_per_record() {
    let fixture = Fixture::new();
    let root = two_leaves(&fixture);
    let mut engine = standalone_engine(&fixture, root);

    let (count_small, touched_small) = read_window(
        &mut engine,
        root,
        0,
        crate::db::table::Direction::Forward,
        8,
    );
    let (count_large, touched_large) = read_window(
        &mut engine,
        root,
        0,
        crate::db::table::Direction::Forward,
        64,
    );
    assert_eq!(count_small, 8);
    assert_eq!(count_large, 64);
    assert_eq!(touched_small, 2, "root + first leaf");
    assert_eq!(
        touched_large, 3,
        "root + both leaves: one more page, not 56 more gets"
    );
    assert!((touched_large as i32) < count_large);
}

#[test]
fn reverse_window_walks_leaves_backwards() {
    let fixture = Fixture::new();
    let root = two_leaves(&fixture);
    let mut engine = standalone_engine(&fixture, root);

    let (count, touched) = read_window(
        &mut engine,
        root,
        79,
        crate::db::table::Direction::Reverse,
        64,
    );
    assert_eq!(count, 64);
    assert_eq!(touched, 3, "root + last leaf + previous leaf");
}

fn page_keys(page: &crate::db::table::Page) -> Vec<i64> {
    let mut keys = Vec::new();
    let mut at = 0usize;
    while at + 12 <= page.bytes.len() {
        let key = i64::from_be_bytes(page.bytes[at..at + 8].try_into().unwrap());
        let length = i32::from_be_bytes(page.bytes[at + 8..at + 12].try_into().unwrap());
        keys.push(key);
        at += 12 + length as usize;
    }
    assert_eq!(keys.len(), page.count as usize);
    keys
}

#[test]
fn one_shot_read_and_window_continuation_return_each_record_once() {
    let fixture = Fixture::new();
    let table = fixture.open(-1);
    for key in 0..200i64 {
        assert!(engine::put_body(table, key, &body_for(key)).expect("put").1);
    }

    let one = engine::read_at(
        table,
        bounds(),
        crate::db::table::Direction::Forward,
        4096,
        1,
    )
    .expect("one-shot read");
    assert_eq!(one.count, 1);
    assert_eq!(page_keys(&one), vec![0]);

    let cursor = engine::open_cursor(table, bounds()).expect("cursor");
    let first =
        engine::next_page_limited(cursor, crate::db::table::Direction::Forward, 4096, 64)
            .expect("first window");
    let second =
        engine::next_page_limited(cursor, crate::db::table::Direction::Forward, 4096, 64)
            .expect("second window");
    engine::close_cursor(cursor).expect("close");

    let first_keys = page_keys(&first);
    let second_keys = page_keys(&second);
    assert_eq!(first_keys.len(), 64);
    assert_eq!(second_keys.len(), 64);
    assert_eq!(first_keys.last().copied().unwrap() + 1, second_keys[0]);
    assert!(second.has_more);

    engine::dispose_table(table).expect("dispose");
}
