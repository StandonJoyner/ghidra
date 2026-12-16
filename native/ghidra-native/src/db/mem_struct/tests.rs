use super::*;

#[test]
fn mutation_layout_is_48_bytes() {
    assert_eq!(std::mem::size_of::<GnMemStructMutation>(), 48);
    assert_eq!(std::mem::size_of::<GnMemStructEvent>(), 32);
    assert_eq!(std::mem::size_of::<GnMemStructOp>(), 32);
    assert_eq!(std::mem::size_of::<GnMemStructResult>(), 48);
}

#[test]
fn overlay_encoder_advances_only_the_canonical_one_to_one_byte_mapping() {
    assert!(is_one_to_one_byte_scheme(0));
    assert!(is_one_to_one_byte_scheme(129));
    assert!(!is_one_to_one_byte_scheme(2));
    assert!(!is_one_to_one_byte_scheme(130));

    // `KIND_BYTE_MAPPED` is in scope via `use super::*`.
    assert_eq!(
        encode_overlay_split_tail(KIND_BYTE_MAPPED, 0, 0x9000, 4),
        Some(OverlayTail {
            scheme: 0,
            encoded_address: 0x9004,
        })
    );
    assert_eq!(
        encode_overlay_split_tail(KIND_BYTE_MAPPED, 129, 0x9000, 4),
        Some(OverlayTail {
            scheme: 0,
            encoded_address: 0x9004,
        })
    );
    assert_eq!(
        encode_overlay_split_tail(KIND_BYTE_MAPPED, 130, 0x9000, 4),
        None
    );
    assert_eq!(
        encode_overlay_split_tail(KIND_BIT_MAPPED, 0, 0x9000, 4),
        None
    );
}

#[test]
fn coverage_requires_a_gap_free_tiling() {
    let row = |length: i64, start_offset: i64| GnMemSubRowV3 {
        parent_id: 1,
        kind: KIND_UNINITIALIZED,
        length,
        start_offset,
        data1: 0,
        data2: 0,
    };
    assert!(check_coverage(1, 8, &[(1, row(8, 0))]).is_ok());
    assert!(check_coverage(1, 8, &[(1, row(4, 0))]).is_err());
    assert!(check_coverage(1, 8, &[(1, row(4, 0)), (2, row(4, 8))]).is_err());
    assert!(check_coverage(1, 8, &[]).is_err());
    assert!(check_coverage(1, 0, &[(1, row(0, 0))]).is_err());
}
