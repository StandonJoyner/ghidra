use super::*;
use std::cmp::Ordering;

fn long(value: i64) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

fn index_key(indexed: i64, primary: i64) -> Vec<u8> {
    let mut key = long(indexed);
    key.extend(long(primary));
    key
}

/// DA103 D8: the primary-key suffix of an `IndexField(Long, Long)` key orders
/// numerically too, so a negative record id sorts below a positive one.
#[test]
fn index_key_orders_both_components_signed() {
    let order = KeyOrder::for_key_type(0x33);
    assert_eq!(
        compare_keys(&index_key(5, -2), &index_key(5, 1), order),
        Ordering::Less
    );
    assert_eq!(
        compare_keys(&index_key(-9, 0), &index_key(5, 0), order),
        Ordering::Less
    );
    assert_eq!(
        compare_keys(&index_key(5, -2), &index_key(5, -2), order),
        Ordering::Equal
    );
}

/// `IndexField(Boolean, Long)` keys are one unsigned flag byte followed by a
/// signed record id: the flag must not be sign-flipped and the id must be.
#[test]
fn boolean_index_key_orders_flag_unsigned_and_id_signed() {
    let order = KeyOrder::for_key_type(0x36);
    let flag = |value: u8, primary: i64| {
        let mut key = vec![value];
        key.extend(long(primary));
        key
    };
    assert_eq!(
        compare_keys(&flag(0, 7), &flag(1, -7), order),
        Ordering::Less
    );
    assert_eq!(
        compare_keys(&flag(1, -3), &flag(0, 4), order),
        Ordering::Greater
    );
    assert_eq!(
        compare_keys(&flag(1, -7), &flag(1, 0), order),
        Ordering::Less
    );
}

/// A `LongField` key is a single signed component.
#[test]
fn long_key_orders_signed() {
    let order = KeyOrder::for_key_type(0x03);
    assert_eq!(compare_keys(&long(-1), &long(0), order), Ordering::Less);
    assert_eq!(
        compare_keys(&long(i64::MIN), &long(i64::MAX), order),
        Ordering::Less
    );
}

/// Families without integer components keep plain byte order.
#[test]
fn string_key_orders_unsigned() {
    let order = KeyOrder::for_key_type(0x04);
    assert_eq!(compare_keys(b"abc", b"abd", order), Ordering::Less);
    assert_eq!(compare_keys(b"ab", b"abc", order), Ordering::Less);
}
