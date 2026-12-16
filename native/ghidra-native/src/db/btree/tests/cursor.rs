use super::*;
use crate::db::btree::cursor::LeafHint;
use crate::db::table::{Bounds, Direction, Page, GN_E_BAD_HANDLE, GN_E_CLOSED};

fn hint(leaf_id: i32, incoming: i32, direction: Direction) -> LeafHint {
    LeafHint {
        leaf_id,
        incoming,
        direction,
    }
}

fn bounds(min_key: i64, max_key: i64, start_key: i64, start_inclusive: bool) -> Bounds {
    Bounds {
        min_key,
        max_key,
        start_key,
        start_inclusive,
    }
}

fn all() -> Bounds {
    bounds(i64::MIN, i64::MAX, i64::MIN, true)
}

fn decode(page: &Page) -> Vec<(i64, Vec<u8>)> {
    assert_eq!(page.required, None);
    let mut entries = Vec::with_capacity(page.count as usize);
    let mut at = 0usize;
    for _ in 0..page.count {
        assert!(at + 12 <= page.bytes.len());
        let key = i64::from_be_bytes(page.bytes[at..at + 8].try_into().unwrap());
        let length = i32::from_be_bytes(page.bytes[at + 8..at + 12].try_into().unwrap());
        assert!(length >= 0);
        let length = length as usize;
        assert!(at + 12 + length <= page.bytes.len());
        entries.push((key, page.bytes[at + 12..at + 12 + length].to_vec()));
        at += 12 + length;
    }
    assert_eq!(at, page.bytes.len());
    entries
}

fn keys(page: &Page) -> Vec<i64> {
    decode(page).into_iter().map(|(key, _)| key).collect()
}

fn assert_empty(page: &Page) {
    assert_eq!(
        (page.bytes.len(), page.count, page.has_more),
        (0usize, 0i32, false)
    );
    assert_eq!(page.required, None);
}

fn assert_no_pins(fixture: &Fixture) {
    assert_eq!(fixture.bm.lock().unwrap().lock_count(), 0);
    assert!(fixture.bm.lock().unwrap().checkpoint().is_ok());
}

fn fixed_tree(fixture: &Fixture, groups: &[&[i64]]) -> (i32, Vec<i32>) {
    assert!(!groups.is_empty());
    let mut leaves = Vec::new();
    for group in groups {
        assert!(!group.is_empty());
        leaves.push(fixture.install(&fixed_leaf_keys(group, -1, -1)));
    }
    for index in 0..leaves.len() {
        let previous = index.checked_sub(1).map_or(-1, |at| leaves[at]);
        let next = if index + 1 < leaves.len() {
            leaves[index + 1]
        } else {
            -1
        };
        fixture.replace(
            leaves[index],
            &fixed_leaf_keys(groups[index], previous, next),
        );
    }
    let root = if leaves.len() == 1 {
        leaves[0]
    } else {
        let children: Vec<_> = groups
            .iter()
            .zip(&leaves)
            .map(|(group, leaf)| (group[0], *leaf))
            .collect();
        fixture.install(&interior_children(&children))
    };
    (root, leaves)
}

#[test]
fn fixed_forward_reverse_and_direction_switch_resume_strictly_after_last_key() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[-8, -4], &[0, 10], &[20, 99]]);
    let table = fixture.open(root);

    let cursor = engine::open_cursor(table, all()).unwrap();
    let page = engine::next_page(cursor, Direction::Forward, 28).unwrap();
    assert_eq!(keys(&page), vec![-8, -4]);
    assert_eq!((page.count, page.has_more, page.required), (2, true, None));
    assert_no_pins(&fixture);

    let page = engine::next_page(cursor, Direction::Reverse, 4096).unwrap();
    assert_eq!(
        keys(&page),
        vec![-8],
        "reverse excludes the last returned -4"
    );
    let page = engine::next_page(cursor, Direction::Forward, 4096).unwrap();
    assert_eq!(
        keys(&page),
        vec![-4, 0, 10, 20, 99],
        "forward excludes the last returned -8"
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();

    let cursor =
        engine::open_cursor(table, bounds(i64::MIN, i64::MAX, i64::MAX, true)).unwrap();
    let page = engine::next_page(cursor, Direction::Reverse, 4096).unwrap();
    assert_eq!(keys(&page), vec![99, 20, 10, 0, -4, -8]);
    assert_eq!(page.has_more, false);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}

#[test]
fn inclusive_exclusive_starts_clamp_bounds_and_handle_i64_overflow() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[i64::MIN, -10], &[0], &[10, i64::MAX]]);
    let table = fixture.open(root);

    for (direction, inclusive, expected) in [
        (Direction::Forward, true, vec![0, 10, i64::MAX]),
        (Direction::Forward, false, vec![10, i64::MAX]),
        (Direction::Reverse, true, vec![0, -10, i64::MIN]),
        (Direction::Reverse, false, vec![-10, i64::MIN]),
    ] {
        let cursor =
            engine::open_cursor(table, bounds(i64::MIN, i64::MAX, 0, inclusive)).unwrap();
        let page = engine::next_page(cursor, direction, 4096).unwrap();
        assert_eq!(keys(&page), expected);
        engine::close_cursor(cursor).unwrap();
    }

    let cursor = engine::open_cursor(table, bounds(-10, 10, i64::MIN, true)).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 4096).unwrap()),
        vec![-10, 0, 10]
    );
    engine::close_cursor(cursor).unwrap();
    let cursor = engine::open_cursor(table, bounds(-10, 10, i64::MAX, true)).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Reverse, 4096).unwrap()),
        vec![10, 0, -10]
    );
    engine::close_cursor(cursor).unwrap();

    let cursor = engine::open_cursor(table, bounds(-10, 10, -20, true)).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 4096).unwrap()),
        vec![-10, 0, 10]
    );
    engine::close_cursor(cursor).unwrap();
    let cursor = engine::open_cursor(table, bounds(-10, 10, 20, true)).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Reverse, 4096).unwrap()),
        vec![10, 0, -10]
    );
    engine::close_cursor(cursor).unwrap();

    let cursor =
        engine::open_cursor(table, bounds(i64::MIN, i64::MAX, i64::MAX, false)).unwrap();
    assert_empty(&engine::next_page(cursor, Direction::Forward, 4096).unwrap());
    engine::close_cursor(cursor).unwrap();
    let cursor =
        engine::open_cursor(table, bounds(i64::MIN, i64::MAX, i64::MIN, false)).unwrap();
    assert_empty(&engine::next_page(cursor, Direction::Reverse, 4096).unwrap());
    engine::close_cursor(cursor).unwrap();
    let cursor = engine::open_cursor(table, bounds(10, -10, 0, true)).unwrap();
    assert_empty(&engine::next_page(cursor, Direction::Forward, 4096).unwrap());
    assert_empty(&engine::next_page(cursor, Direction::Reverse, 4096).unwrap());
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}

#[test]
fn cross_leaf_pages_report_partial_page_and_resume_in_both_directions() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2], &[3, 4], &[5, 6]]);
    let table = fixture.open(root);

    let cursor = engine::open_cursor(table, all()).unwrap();
    for (expected, has_more) in [(vec![1, 2], true), (vec![3, 4], true), (vec![5, 6], false)] {
        let page = engine::next_page(cursor, Direction::Forward, 28).unwrap();
        assert_eq!(keys(&page), expected);
        assert_eq!(
            (page.bytes.len(), page.has_more, page.required),
            (28, has_more, None)
        );
        assert_no_pins(&fixture);
    }
    assert_empty(&engine::next_page(cursor, Direction::Forward, 28).unwrap());
    engine::close_cursor(cursor).unwrap();

    let cursor =
        engine::open_cursor(table, bounds(i64::MIN, i64::MAX, i64::MAX, true)).unwrap();
    for expected in [vec![6, 5], vec![4, 3], vec![2, 1]] {
        let page = engine::next_page(cursor, Direction::Reverse, 28).unwrap();
        assert_eq!(keys(&page), expected);
        assert_no_pins(&fixture);
    }
    assert_empty(&engine::next_page(cursor, Direction::Reverse, 28).unwrap());
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn partial_page_has_more_without_required_and_keeps_the_unwritten_entry() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();

    let page = engine::next_page(cursor, Direction::Forward, 15).unwrap();
    assert_eq!(keys(&page), vec![1]);
    assert_eq!((page.bytes.len(), page.count, page.has_more), (14, 1, true));
    assert_eq!(page.required, None);
    let page = engine::next_page(cursor, Direction::Forward, 14).unwrap();
    assert_eq!(keys(&page), vec![2]);
    assert_eq!(page.has_more, false);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}

#[test]
fn first_entry_overflow_probe_and_retry_leave_position_unchanged() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    engine::put_body(table, 1, &[0x5a; 100]).unwrap();
    engine::put_body(table, 2, b"z").unwrap();
    let cursor = engine::open_cursor(table, all()).unwrap();

    for _ in 0..2 {
        let page = engine::next_page(cursor, Direction::Forward, 50).unwrap();
        assert!(page.bytes.is_empty());
        assert_eq!(
            (page.count, page.has_more, page.required),
            (0, true, Some(112))
        );
        assert_no_pins(&fixture);
    }
    let probe = engine::next_page(cursor, Direction::Forward, 0).unwrap();
    assert_eq!(
        (probe.count, probe.has_more, probe.required),
        (0, true, Some(112))
    );

    let page = engine::next_page(cursor, Direction::Forward, 112).unwrap();
    assert_eq!(decode(&page), vec![(1, vec![0x5a; 100])]);
    assert_eq!((page.bytes.len(), page.has_more), (112, true));
    let probe = engine::next_page(cursor, Direction::Forward, 0).unwrap();
    assert_eq!(
        (probe.count, probe.has_more, probe.required),
        (0, true, Some(13))
    );
    let page = engine::next_page(cursor, Direction::Forward, 13).unwrap();
    assert_eq!(decode(&page), vec![(2, b"z".to_vec())]);
    assert_eq!(page.has_more, false);
    assert_empty(&engine::next_page(cursor, Direction::Forward, 0).unwrap());
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}

#[test]
fn zero_length_fixed_and_variable_bodies_encode_twelve_byte_entries() {
    let fixture = Fixture::new();
    for fixed in [Some(0), None] {
        let table = engine::open_table(fixture.handle, -1, 7, &[4], fixed).unwrap();
        for key in [i64::MIN, i64::MAX] {
            engine::put_body(table, key, &[]).unwrap();
        }
        let cursor = engine::open_cursor(table, all()).unwrap();
        let page = engine::next_page(cursor, Direction::Forward, 12).unwrap();
        assert_eq!(decode(&page), vec![(i64::MIN, Vec::new())]);
        assert_eq!((page.bytes.len(), page.has_more), (12, true));
        let page = engine::next_page(cursor, Direction::Forward, 12).unwrap();
        assert_eq!(decode(&page), vec![(i64::MAX, Vec::new())]);
        assert_eq!(page.has_more, false);
        engine::close_cursor(cursor).unwrap();
        engine::dispose_table(table).unwrap();
        assert_no_pins(&fixture);
    }
}

#[test]
fn variable_bodies_cross_interior_nodes_and_leaf_siblings_without_pins() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    let mut expected = Vec::new();
    let mut root = -1;
    for index in 0..40i64 {
        let key = index * 3 - 60;
        let length = ((index * 67) % 400) as usize;
        let body: Vec<u8> = (0..length)
            .map(|offset| (index as u8).wrapping_mul(31).wrapping_add(offset as u8))
            .collect();
        let (new_root, inserted) = engine::put_body(table, key, &body).unwrap();
        root = new_root;
        assert!(inserted);
        expected.push((key, body));
    }
    let mut cache = OpJournal::new(Arc::clone(&fixture.bm));
    assert!(
        cache.get(root).unwrap().as_interior().is_some(),
        "fixture must have interior descent"
    );
    cache.release_all().unwrap();
    assert_no_pins(&fixture);

    let reopened = fixture.open_variable(root);
    let cursor = engine::open_cursor(reopened, all()).unwrap();
    let mut actual = Vec::new();
    let mut caps = [17usize, 73, 257, 4096].into_iter().cycle();
    for _ in 0..100 {
        let cap = caps.next().unwrap();
        let mut page = engine::next_page(cursor, Direction::Forward, cap).unwrap();
        if let Some(required) = page.required {
            assert_eq!(page.count, 0);
            page = engine::next_page(cursor, Direction::Forward, required as usize).unwrap();
        }
        assert_no_pins(&fixture);
        if page.count == 0 {
            assert_empty(&page);
            break;
        }
        actual.extend(decode(&page));
    }
    assert_eq!(actual, expected);

    let cursor =
        engine::open_cursor(reopened, bounds(i64::MIN, i64::MAX, i64::MAX, true)).unwrap();
    let page = engine::next_page(cursor, Direction::Reverse, usize::MAX).unwrap();
    let mut reverse: Vec<_> = decode(&page);
    reverse.reverse();
    assert_eq!(reverse, expected);
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    engine::dispose_table(reopened).unwrap();
}

#[test]
fn empty_tables_and_empty_ranges_return_empty_pages() {
    let fixture = Fixture::new();
    for fixed in [Some(2), None] {
        let table = engine::open_table(fixture.handle, -1, 7, &[4], fixed).unwrap();
        let cursor = engine::open_cursor(table, all()).unwrap();
        assert_empty(&engine::next_page(cursor, Direction::Forward, 0).unwrap());
        assert_empty(&engine::next_page(cursor, Direction::Reverse, 0).unwrap());
        engine::close_cursor(cursor).unwrap();
        engine::dispose_table(table).unwrap();
    }

    let (root, _) = fixed_tree(&fixture, &[&[1, 2]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, bounds(10, 20, 10, true)).unwrap();
    assert_empty(&engine::next_page(cursor, Direction::Forward, 4096).unwrap());
    assert_empty(&engine::next_page(cursor, Direction::Reverse, 4096).unwrap());
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}

#[test]
fn explicit_close_is_non_idempotent_and_table_close_dispose_link_cursors() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2]]);
    let table = fixture.open(root);
    let first = engine::open_cursor(table, all()).unwrap();
    let second = engine::open_cursor(table, all()).unwrap();
    assert!(
        matches!(engine::next_page(first ^ 1, Direction::Forward, 4096), Err(code) if code == GN_E_BAD_HANDLE)
    );

    assert_eq!(engine::close_cursor(first), Ok(()));
    assert!(
        matches!(engine::next_page(first, Direction::Forward, 4096), Err(code) if code == GN_E_BAD_HANDLE)
    );
    assert!(matches!(engine::close_cursor(first), Err(code) if code == GN_E_BAD_HANDLE));

    assert_eq!(engine::close_table(table), Ok(()));
    assert_eq!(engine::close_table(table), Ok(()));
    assert!(
        matches!(engine::next_page(second, Direction::Forward, 4096), Err(code) if code == GN_E_CLOSED)
    );
    assert_eq!(engine::close_cursor(second), Ok(()));
    assert!(
        matches!(engine::next_page(second, Direction::Forward, 4096), Err(code) if code == GN_E_BAD_HANDLE)
    );
    assert!(matches!(engine::open_cursor(table, all()), Err(code) if code == GN_E_CLOSED));
    assert_eq!(engine::dispose_table(table), Ok(()));
    assert!(
        matches!(engine::next_page(second, Direction::Forward, 4096), Err(code) if code == GN_E_BAD_HANDLE)
    );

    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(engine::dispose_table(table), Ok(()));
    assert!(
        matches!(engine::next_page(cursor, Direction::Forward, 4096), Err(code) if code == GN_E_BAD_HANDLE)
    );
    assert!(matches!(engine::close_cursor(cursor), Err(code) if code == GN_E_BAD_HANDLE));
    assert_no_pins(&fixture);
}

#[test]
fn corrupt_root_after_open_fails_without_pin_leaks() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    fixture.replace(root, &[0; 64]);

    assert!(
        matches!(engine::next_page(cursor, Direction::Forward, 4096), Err(code) if code == GN_E_INTERNAL)
    );
    assert_no_pins(&fixture);
    assert_eq!(engine::close_cursor(cursor), Ok(()));
    engine::dispose_table(table).unwrap();
}

fn assert_invalid_single_leaf_links_rejected(previous: i32, next: i32, direction: Direction) {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2]]);
    let table = fixture.open(root);
    let cursor_bounds = match direction {
        Direction::Forward => all(),
        Direction::Reverse => bounds(i64::MIN, i64::MAX, i64::MAX, true),
    };
    let cursor = engine::open_cursor(table, cursor_bounds).unwrap();
    fixture.replace(root, &fixed_leaf_keys(&[1, 2], previous, next));

    assert_eq!(
        engine::next_page(cursor, direction, 4096).unwrap_err(),
        GN_E_INTERNAL,
        "{direction:?} accepted single-leaf links prev={previous}, next={next}"
    );
    assert_no_pins(&fixture);
    assert_eq!(engine::close_cursor(cursor), Ok(()));
    assert_eq!(engine::dispose_table(table), Ok(()));
    assert_no_pins(&fixture);
}

#[test]
fn single_leaf_root_rejects_invalid_previous_link_forward() {
    assert_invalid_single_leaf_links_rejected(-2, -1, Direction::Forward);
}

#[test]
fn single_leaf_root_rejects_invalid_previous_link_reverse() {
    assert_invalid_single_leaf_links_rejected(-2, -1, Direction::Reverse);
}

#[test]
fn single_leaf_root_rejects_invalid_next_link_forward() {
    assert_invalid_single_leaf_links_rejected(-1, -2, Direction::Forward);
}

#[test]
fn single_leaf_root_rejects_invalid_next_link_reverse() {
    assert_invalid_single_leaf_links_rejected(-1, -2, Direction::Reverse);
}

#[test]
fn corrupt_unvisited_leaf_after_first_page_fails_without_pin_leaks() {
    let fixture = Fixture::new();
    let (root, leaves) = fixed_tree(&fixture, &[&[1], &[2]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 14).unwrap()),
        vec![1]
    );
    fixture.replace(leaves[1], &[0; 64]);

    assert!(
        matches!(engine::next_page(cursor, Direction::Forward, 14), Err(code) if code == GN_E_INTERNAL)
    );
    assert_no_pins(&fixture);
    assert_eq!(engine::close_cursor(cursor), Ok(()));
    engine::dispose_table(table).unwrap();
}

#[test]
fn interior_and_leaf_sibling_cycles_fail_without_pin_leaks() {
    let fixture = Fixture::new();
    let mut root_bytes = interior_golden();
    put_i32(&mut root_bytes, COUNT_OFFSET, 2);
    put_i64(&mut root_bytes, INTERIOR_HEADER, i64::MIN);
    put_i32(&mut root_bytes, INTERIOR_HEADER + KEY_SIZE, 0);
    put_i64(&mut root_bytes, INTERIOR_HEADER + INTERIOR_ENTRY, 1);
    put_i32(
        &mut root_bytes,
        INTERIOR_HEADER + INTERIOR_ENTRY + KEY_SIZE,
        1,
    );
    let root = fixture.install(&root_bytes);
    let mut cycle = root_bytes.clone();
    put_i32(&mut cycle, INTERIOR_HEADER + KEY_SIZE, root);
    fixture.replace(root, &cycle);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert!(
        matches!(engine::next_page(cursor, Direction::Forward, 4096), Err(code) if code == GN_E_INTERNAL)
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();

    let left = fixture.install(&fixed_leaf_keys(&[1], -1, 0));
    fixture.replace(left, &fixed_leaf_keys(&[1], -1, left));
    let right = fixture.install(&fixed_leaf_keys(&[2], left, -1));
    let root = fixture.install(&interior_children(&[(1, left), (2, right)]));
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert!(
        matches!(engine::next_page(cursor, Direction::Forward, 4096), Err(code) if code == GN_E_INTERNAL)
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

// Wave 2: cursor-local sibling hints only carry leaf ids, so a resumed page
// inside the hinted leaf must not need the root at all.
#[test]
fn hint_lets_the_next_page_skip_a_corrupt_root() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2, 3, 4], &[5, 6]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
        vec![1, 2]
    );
    // Root descent would fail on this node; only the cursor-local hint can
    // serve the resumed position inside the still-linked first leaf.
    fixture.replace(root, &[0; 64]);
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
        vec![3, 4],
        "the hint must serve the next page without a root descent"
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

// Wave 2: the fixed-size descent stack must report a depth limit instead of
// silently reusing or overflowing its slots. A chain of 32 interior nodes
// plus a leaf needs 33 path entries.
#[test]
fn descent_beyond_the_fixed_stack_fails_with_a_depth_error() {
    let fixture = Fixture::new();
    let leaf = fixture.install(&fixed_leaf_keys(&[1, 2], -1, -1));
    let mut root = leaf;
    for _ in 0..32 {
        root = fixture.install(&interior_children(&[(0, root), (1, root)]));
    }
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert!(matches!(
        engine::next_page(cursor, Direction::Forward, 4096),
        Err(code) if code == GN_E_INTERNAL
    ));
    let message = unsafe { std::ffi::CStr::from_ptr(crate::gn_last_error()) }
        .to_string_lossy()
        .into_owned();
    assert!(
        message.contains("depth"),
        "unexpected depth-limit error: {message}"
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn hint_hit_is_reported_for_a_page_resumed_inside_the_same_leaf() {
    let fixture = Fixture::new();
    let (root, leaves) = fixed_tree(&fixture, &[&[1, 2, 3, 4], &[5, 6]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 30).unwrap();
    assert_eq!(keys(&page), vec![1, 2]);
    assert!(!used, "the first page descends from the root");
    assert_eq!(
        engine::cursor_hint(cursor),
        Some(hint(leaves[0], -1, Direction::Forward))
    );

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 30).unwrap();
    assert_eq!(keys(&page), vec![3, 4]);
    assert!(used, "the resumed page must start at the hinted leaf");
    assert_eq!(
        engine::cursor_hint(cursor),
        Some(hint(leaves[1], leaves[0], Direction::Forward))
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn invalid_type_range_and_incoming_hints_fall_back_to_the_root() {
    for case in 0..4 {
        let fixture = Fixture::new();
        let (root, leaves) = fixed_tree(&fixture, &[&[1, 2, 3, 4], &[5, 6]]);
        let table = fixture.open(root);
        let cursor = engine::open_cursor(table, all()).unwrap();
        assert_eq!(
            keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
            vec![1, 2]
        );
        let bad = match case {
            0 => hint(1_000_000, -1, Direction::Forward),
            1 => hint(root, -1, Direction::Forward),
            2 => hint(leaves[1], leaves[0], Direction::Forward),
            _ => hint(leaves[0], 424_242, Direction::Forward),
        };
        assert!(engine::set_cursor_hint(cursor, Some(bad)));

        let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 30).unwrap();
        assert_eq!(keys(&page), vec![3, 4], "case {case}");
        assert!(!used, "case {case} must fall back to the root");
        assert_no_pins(&fixture);
        engine::close_cursor(cursor).unwrap();
        engine::dispose_table(table).unwrap();
    }
}

#[test]
fn direction_switch_ignores_the_stored_hint() {
    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2, 3, 4], &[5, 6]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 30).unwrap();
    assert_eq!(keys(&page), vec![1, 2]);
    assert!(!used);
    assert!(engine::cursor_hint(cursor).is_some());

    let (page, used) = engine::next_page_observed(cursor, Direction::Reverse, 4096).unwrap();
    assert_eq!(keys(&page), vec![1]);
    assert!(!used, "a forward hint must not serve a reverse page");
    assert_eq!(engine::cursor_hint(cursor), None);

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 4096).unwrap();
    assert_eq!(keys(&page), vec![2, 3, 4, 5, 6]);
    assert!(!used);
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn first_entry_overflow_keeps_the_leaf_hint_and_the_last_key() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    let (root, _) = engine::put_body(table, 1, &[0x5a; 100]).unwrap();
    engine::put_body(table, 2, b"z").unwrap();
    let cursor = engine::open_cursor(table, all()).unwrap();

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 50).unwrap();
    assert_eq!(
        (page.count, page.has_more, page.required),
        (0, true, Some(112))
    );
    assert!(!used);
    assert_eq!(
        engine::cursor_hint(cursor),
        Some(hint(root, -1, Direction::Forward)),
        "overflow must retain the current leaf"
    );

    // The unchanged last key retries the same entry. The stored hint names
    // this leaf; the retry itself may still need the root because the
    // resume key sits below the leaf minimum.
    let (page, _) = engine::next_page_observed(cursor, Direction::Forward, 112).unwrap();
    assert_eq!(decode(&page), vec![(1, vec![0x5a; 100])]);
    assert_eq!(
        engine::cursor_hint(cursor),
        Some(hint(root, -1, Direction::Forward)),
        "the retry must keep the same leaf hint and last key"
    );

    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 13).unwrap();
    assert!(used);
    assert_eq!(decode(&page), vec![(2, b"z".to_vec())]);
    assert_eq!(engine::cursor_hint(cursor), None);
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn pages_after_inserts_and_deletes_still_return_the_correct_sequence() {
    let fixture = Fixture::new();
    let table = fixture.open_variable(-1);
    for key in 0..300i64 {
        engine::put_body(table, key, &body_for(key)).unwrap();
    }
    let cursor = engine::open_cursor(table, all()).unwrap();
    let mut actual = Vec::new();
    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 14 * 40).unwrap();
    assert!(!used);
    actual.extend(keys(&page));
    assert_eq!(actual, (0..40).collect::<Vec<i64>>());
    assert!(engine::cursor_hint(cursor).is_some());

    // Appends past the tail split the last leaf; the delete happens behind
    // the cursor. The stale hint must not change the returned sequence.
    for key in 300..320i64 {
        engine::put_body(table, key, &body_for(key)).unwrap();
    }
    assert!(engine::delete_key(table, 250).unwrap().1);

    loop {
        let (page, _) =
            engine::next_page_observed(cursor, Direction::Forward, 14 * 40).unwrap();
        if page.count == 0 {
            assert_empty(&page);
            break;
        }
        actual.extend(keys(&page));
    }
    let expected: Vec<i64> = (0..320).filter(|key| *key != 250).collect();
    assert_eq!(actual, expected);
    assert_eq!(engine::cursor_hint(cursor), None);
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
}

#[test]
fn exhaustion_close_and_errors_clear_the_leaf_hint() {
    let fixture = Fixture::new();
    let (root, leaves) = fixed_tree(&fixture, &[&[1, 2], &[3, 4]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
        vec![1, 2]
    );
    assert_eq!(
        engine::cursor_hint(cursor),
        Some(hint(leaves[1], leaves[0], Direction::Forward))
    );
    let (page, used) = engine::next_page_observed(cursor, Direction::Forward, 30).unwrap();
    assert_eq!(keys(&page), vec![3, 4]);
    assert!(used);
    assert_eq!(engine::cursor_hint(cursor), None, "the chain ended");
    assert_empty(&engine::next_page(cursor, Direction::Forward, 30).unwrap());
    assert_eq!(
        engine::cursor_hint(cursor),
        None,
        "exhaustion clears the hint"
    );
    engine::close_cursor(cursor).unwrap();
    assert_eq!(engine::cursor_hint(cursor), None);
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);

    let fixture = Fixture::new();
    let (root, leaves) = fixed_tree(&fixture, &[&[1, 2], &[3, 4]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
        vec![1, 2]
    );
    assert!(engine::cursor_hint(cursor).is_some());
    fixture.replace(leaves[1], &[0; 64]);
    assert!(matches!(
        engine::next_page(cursor, Direction::Forward, 30),
        Err(code) if code == GN_E_INTERNAL
    ));
    assert_eq!(
        engine::cursor_hint(cursor),
        None,
        "an error clears the hint"
    );
    assert_no_pins(&fixture);
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();

    let fixture = Fixture::new();
    let (root, _) = fixed_tree(&fixture, &[&[1, 2], &[3, 4]]);
    let table = fixture.open(root);
    let cursor = engine::open_cursor(table, all()).unwrap();
    assert_eq!(
        keys(&engine::next_page(cursor, Direction::Forward, 30).unwrap()),
        vec![1, 2]
    );
    assert!(engine::cursor_hint(cursor).is_some());
    engine::close_table(table).unwrap();
    assert!(matches!(
        engine::next_page(cursor, Direction::Forward, 30),
        Err(code) if code == GN_E_CLOSED
    ));
    assert_eq!(
        engine::cursor_hint(cursor),
        None,
        "table close clears the hint"
    );
    engine::close_cursor(cursor).unwrap();
    engine::dispose_table(table).unwrap();
    assert_no_pins(&fixture);
}
