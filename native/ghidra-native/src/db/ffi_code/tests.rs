use super::*;
use crate::db::ffi_bmgr::gn_bmgr_open;
use crate::db::ffi_table::{gn_table_open, gn_table_put};

/// The Java side allocates a fixed buffer and reads named offsets; pin
/// the repr(C) layout so a field reorder fails here, not in Java.
// LS-5a M2 datatype fields, natural-alignment pinned:
//   GnDtCategoryFields: name_off i32@0, name_len i32@4, parent i64@8, size 16.
//   GnDtArchiveFields: domain_off i32@0, domain_len@4, name_off@8,
//     name_len@12, type_b u8@16, pad0@17..23, last_sync i64@24, dirty u8@32,
//     pad1@33..39, size 40.
//   LS-5a M2 second leg (pinned separately below):
//   GnDtCompositeFields: name_off i32@0, name_len@4, comment_off@8,
//     comment_len@12, is_union u8@16, pad0@17..23, category_id i64@24,
//     length@32, alignment@36, num_components@40, pad1@44..47,
//     source_archive_id i64@48, source_data_type_id@56, source_sync_time@64,
//     last_change_time@72, pack@80, min_align@84, size 88.
//   GnDtComponentFields: parent i64@0, offset i32@8, pad0@12..15,
//     data_type_id i64@16, field_name_off@24, field_name_len@28,
//     comment_off@32, comment_len@36, component_size@40, ordinal@44,
//     size 48.
#[test]
fn dt_fields_layout_is_pinned() {
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<GnDtCategoryFields>(), 16);
    assert_eq!(offset_of!(GnDtCategoryFields, name_off), 0);
    assert_eq!(offset_of!(GnDtCategoryFields, name_len), 4);
    assert_eq!(offset_of!(GnDtCategoryFields, parent), 8);
    assert_eq!(size_of::<GnDtArchiveFields>(), 40);
    assert_eq!(offset_of!(GnDtArchiveFields, domain_off), 0);
    assert_eq!(offset_of!(GnDtArchiveFields, domain_len), 4);
    assert_eq!(offset_of!(GnDtArchiveFields, name_off), 8);
    assert_eq!(offset_of!(GnDtArchiveFields, name_len), 12);
    assert_eq!(offset_of!(GnDtArchiveFields, type_b), 16);
    assert_eq!(offset_of!(GnDtArchiveFields, pad0), 17);
    assert_eq!(offset_of!(GnDtArchiveFields, last_sync), 24);
    assert_eq!(offset_of!(GnDtArchiveFields, dirty), 32);
    assert_eq!(offset_of!(GnDtArchiveFields, pad1), 33);
}

#[test]
fn dt_composite_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtCompositeFields>(), 88);
    assert_eq!(align_of::<GnDtCompositeFields>(), 8);
    assert_eq!(offset_of!(GnDtCompositeFields, name_off), 0);
    assert_eq!(offset_of!(GnDtCompositeFields, name_len), 4);
    assert_eq!(offset_of!(GnDtCompositeFields, comment_off), 8);
    assert_eq!(offset_of!(GnDtCompositeFields, comment_len), 12);
    assert_eq!(offset_of!(GnDtCompositeFields, is_union), 16);
    assert_eq!(offset_of!(GnDtCompositeFields, pad0), 17);
    assert_eq!(offset_of!(GnDtCompositeFields, category_id), 24);
    assert_eq!(offset_of!(GnDtCompositeFields, length), 32);
    assert_eq!(offset_of!(GnDtCompositeFields, alignment), 36);
    assert_eq!(offset_of!(GnDtCompositeFields, num_components), 40);
    assert_eq!(offset_of!(GnDtCompositeFields, pad1), 44);
    assert_eq!(offset_of!(GnDtCompositeFields, source_archive_id), 48);
    assert_eq!(offset_of!(GnDtCompositeFields, source_data_type_id), 56);
    assert_eq!(offset_of!(GnDtCompositeFields, source_sync_time), 64);
    assert_eq!(offset_of!(GnDtCompositeFields, last_change_time), 72);
    assert_eq!(offset_of!(GnDtCompositeFields, pack), 80);
    assert_eq!(offset_of!(GnDtCompositeFields, min_align), 84);
}

#[test]
fn dt_component_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtComponentFields>(), 48);
    assert_eq!(align_of::<GnDtComponentFields>(), 8);
    assert_eq!(offset_of!(GnDtComponentFields, parent), 0);
    assert_eq!(offset_of!(GnDtComponentFields, offset), 8);
    assert_eq!(offset_of!(GnDtComponentFields, pad0), 12);
    assert_eq!(offset_of!(GnDtComponentFields, data_type_id), 16);
    assert_eq!(offset_of!(GnDtComponentFields, field_name_off), 24);
    assert_eq!(offset_of!(GnDtComponentFields, field_name_len), 28);
    assert_eq!(offset_of!(GnDtComponentFields, comment_off), 32);
    assert_eq!(offset_of!(GnDtComponentFields, comment_len), 36);
    assert_eq!(offset_of!(GnDtComponentFields, component_size), 40);
    assert_eq!(offset_of!(GnDtComponentFields, ordinal), 44);
}

// LS-5b M2 leaf layouts (measured with offset_of on the repr(C) structs
// above; see each struct's doc comment for the annotated map):
//   GnDtLeafTypedefFields: data_type_id i64@0, flags i16@8, pad0@10..11,
//     name_off@12, name_len@16, category_id@24, source_archive_id@32,
//     universal_data_type_id@40, source_sync_time@48,
//     last_change_time@56, size 64.
//   GnDtLeafPointerFields: data_type_id@0, category_id@8, length@16,
//     pad0@17..23, size 24.
//   GnDtLeafArrayFields: data_type_id@0, dimension@8, length@12,
//     pad0@16..23, category_id@24, size 32.
//   GnDtLeafEnumFields: name pair@0/4, comment pair@8/12,
//     category_id@16, size@24, pad0@25..31, source_archive_id@32,
//     source_data_type_id@40, source_sync_time@48,
//     last_change_time@56, size 64.
//   GnDtLeafEnumValueFields: name pair@0/4, value@8, enum_id@16,
//     comment pair@24/28, pad0@32..39, size 40.
//   GnDtLeafBuiltinFields: name pair@0/4, class_name pair@8/12,
//     category_id@16, size 24.
#[test]
fn dt_leaf_typedef_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafTypedefFields>(), 64);
    assert_eq!(align_of::<GnDtLeafTypedefFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, data_type_id), 0);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, flags), 8);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, pad0), 10);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, name_off), 12);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, name_len), 16);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, category_id), 24);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, source_archive_id), 32);
    assert_eq!(
        offset_of!(GnDtLeafTypedefFields, universal_data_type_id),
        40
    );
    assert_eq!(offset_of!(GnDtLeafTypedefFields, source_sync_time), 48);
    assert_eq!(offset_of!(GnDtLeafTypedefFields, last_change_time), 56);
}

#[test]
fn dt_leaf_pointer_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafPointerFields>(), 24);
    assert_eq!(align_of::<GnDtLeafPointerFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafPointerFields, data_type_id), 0);
    assert_eq!(offset_of!(GnDtLeafPointerFields, category_id), 8);
    assert_eq!(offset_of!(GnDtLeafPointerFields, length), 16);
    assert_eq!(offset_of!(GnDtLeafPointerFields, pad0), 17);
}

#[test]
fn dt_leaf_array_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafArrayFields>(), 32);
    assert_eq!(align_of::<GnDtLeafArrayFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafArrayFields, data_type_id), 0);
    assert_eq!(offset_of!(GnDtLeafArrayFields, dimension), 8);
    assert_eq!(offset_of!(GnDtLeafArrayFields, length), 12);
    assert_eq!(offset_of!(GnDtLeafArrayFields, pad0), 16);
    assert_eq!(offset_of!(GnDtLeafArrayFields, category_id), 24);
}

#[test]
fn dt_leaf_enum_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafEnumFields>(), 64);
    assert_eq!(align_of::<GnDtLeafEnumFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafEnumFields, name_off), 0);
    assert_eq!(offset_of!(GnDtLeafEnumFields, name_len), 4);
    assert_eq!(offset_of!(GnDtLeafEnumFields, comment_off), 8);
    assert_eq!(offset_of!(GnDtLeafEnumFields, comment_len), 12);
    assert_eq!(offset_of!(GnDtLeafEnumFields, category_id), 16);
    assert_eq!(offset_of!(GnDtLeafEnumFields, size), 24);
    assert_eq!(offset_of!(GnDtLeafEnumFields, pad0), 25);
    assert_eq!(offset_of!(GnDtLeafEnumFields, source_archive_id), 32);
    assert_eq!(offset_of!(GnDtLeafEnumFields, source_data_type_id), 40);
    assert_eq!(offset_of!(GnDtLeafEnumFields, source_sync_time), 48);
    assert_eq!(offset_of!(GnDtLeafEnumFields, last_change_time), 56);
}

#[test]
fn dt_leaf_enum_value_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafEnumValueFields>(), 40);
    assert_eq!(align_of::<GnDtLeafEnumValueFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, name_off), 0);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, name_len), 4);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, value), 8);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, enum_id), 16);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, comment_off), 24);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, comment_len), 28);
    assert_eq!(offset_of!(GnDtLeafEnumValueFields, pad0), 32);
}

#[test]
fn dt_leaf_builtin_fields_layout_is_pinned() {
    use std::mem::{align_of, offset_of, size_of};
    assert_eq!(size_of::<GnDtLeafBuiltinFields>(), 24);
    assert_eq!(align_of::<GnDtLeafBuiltinFields>(), 8);
    assert_eq!(offset_of!(GnDtLeafBuiltinFields, name_off), 0);
    assert_eq!(offset_of!(GnDtLeafBuiltinFields, name_len), 4);
    assert_eq!(offset_of!(GnDtLeafBuiltinFields, class_name_off), 8);
    assert_eq!(offset_of!(GnDtLeafBuiltinFields, class_name_len), 12);
    assert_eq!(offset_of!(GnDtLeafBuiltinFields, category_id), 16);
}

#[test]
fn history_fields_layout_is_pinned() {
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<GnCodeHistoryFields>(), 48);
    assert_eq!(offset_of!(GnCodeHistoryFields, address), 0);
    assert_eq!(offset_of!(GnCodeHistoryFields, comment_type), 8);
    assert_eq!(offset_of!(GnCodeHistoryFields, pos1), 12);
    assert_eq!(offset_of!(GnCodeHistoryFields, pos2), 16);
    assert_eq!(offset_of!(GnCodeHistoryFields, data_off), 20);
    assert_eq!(offset_of!(GnCodeHistoryFields, data_len), 24);
    assert_eq!(offset_of!(GnCodeHistoryFields, user_off), 28);
    assert_eq!(offset_of!(GnCodeHistoryFields, user_len), 32);
    assert_eq!(offset_of!(GnCodeHistoryFields, date), 40);
}

// R3: every other repr(C) struct gets the same size/offset pin.
// Hand-computed from the struct definitions (natural alignment):
//   GnCodeInst: key i64@0, proto_id i32@8, flags u8@12, found u8@13,
//               pad[2]@14, size 16 (align 8).
//   GnCodeData: key i64@0, datatype_id i64@8, found u8@16, pad[7]@17,
//               size 24.
//   GnCodeComment: key i64@0, found i32@8, pairs i32@12,16,20,24,28,32,
//               36,40,44,48, size 56.
//   GnCodeProto: proto_id i64@0, address i64@8, bytes_off i32@16,
//               bytes_len i32@20, in_delay_slot u8@24, found u8@25,
//               pad[4]@26..29, size 32 (align 8 pads tail).
//   GnCodeContext: key i64@0, off i32@8, len i32@12, found i32@16,
//               size 24 (4 tail pad).
//   GnCodeCommentFields: 10 x i32 @0,4,8,...,36, size 40.
//   GnCodeProtoFields: bytes_off i32@0, bytes_len i32@4, address i64@8,
//               in_delay_slot u8@16, pad[7]@17..23, size 24.
//   GnCodeContextFields: off i32@0, len i32@4, pad i32@8, size 12.
//   GnCodeUnitRow: key i64@0, ref_id i64@8, kind u8@16, flags u8@17,
//               _pad[6]@18..23, size 24.
#[test]
fn repr_c_layouts_are_pinned() {
    use std::mem::{offset_of, size_of};
    assert_eq!(size_of::<GnCodeInst>(), 16);
    assert_eq!(offset_of!(GnCodeInst, key), 0);
    assert_eq!(offset_of!(GnCodeInst, proto_id), 8);
    assert_eq!(offset_of!(GnCodeInst, flags), 12);
    assert_eq!(offset_of!(GnCodeInst, found), 13);
    assert_eq!(offset_of!(GnCodeInst, pad), 14);

    assert_eq!(size_of::<GnCodeData>(), 24);
    assert_eq!(offset_of!(GnCodeData, key), 0);
    assert_eq!(offset_of!(GnCodeData, datatype_id), 8);
    assert_eq!(offset_of!(GnCodeData, found), 16);
    assert_eq!(offset_of!(GnCodeData, pad), 17);

    assert_eq!(size_of::<GnCodeComment>(), 56);
    assert_eq!(offset_of!(GnCodeComment, key), 0);
    assert_eq!(offset_of!(GnCodeComment, found), 8);
    assert_eq!(offset_of!(GnCodeComment, eol_off), 12);
    assert_eq!(offset_of!(GnCodeComment, eol_len), 16);
    assert_eq!(offset_of!(GnCodeComment, pre_off), 20);
    assert_eq!(offset_of!(GnCodeComment, pre_len), 24);
    assert_eq!(offset_of!(GnCodeComment, post_off), 28);
    assert_eq!(offset_of!(GnCodeComment, post_len), 32);
    assert_eq!(offset_of!(GnCodeComment, plate_off), 36);
    assert_eq!(offset_of!(GnCodeComment, plate_len), 40);
    assert_eq!(offset_of!(GnCodeComment, repeat_off), 44);
    assert_eq!(offset_of!(GnCodeComment, repeat_len), 48);

    assert_eq!(size_of::<GnCodeProto>(), 32);
    assert_eq!(offset_of!(GnCodeProto, proto_id), 0);
    assert_eq!(offset_of!(GnCodeProto, address), 8);
    assert_eq!(offset_of!(GnCodeProto, bytes_off), 16);
    assert_eq!(offset_of!(GnCodeProto, bytes_len), 20);
    assert_eq!(offset_of!(GnCodeProto, in_delay_slot), 24);
    assert_eq!(offset_of!(GnCodeProto, found), 25);
    assert_eq!(offset_of!(GnCodeProto, pad), 26);

    assert_eq!(size_of::<GnCodeContext>(), 24);
    assert_eq!(offset_of!(GnCodeContext, key), 0);
    assert_eq!(offset_of!(GnCodeContext, off), 8);
    assert_eq!(offset_of!(GnCodeContext, len), 12);
    assert_eq!(offset_of!(GnCodeContext, found), 16);

    assert_eq!(size_of::<GnCodeCommentFields>(), 40);
    assert_eq!(offset_of!(GnCodeCommentFields, eol_off), 0);
    assert_eq!(offset_of!(GnCodeCommentFields, eol_len), 4);
    assert_eq!(offset_of!(GnCodeCommentFields, pre_off), 8);
    assert_eq!(offset_of!(GnCodeCommentFields, pre_len), 12);
    assert_eq!(offset_of!(GnCodeCommentFields, post_off), 16);
    assert_eq!(offset_of!(GnCodeCommentFields, post_len), 20);
    assert_eq!(offset_of!(GnCodeCommentFields, plate_off), 24);
    assert_eq!(offset_of!(GnCodeCommentFields, plate_len), 28);
    assert_eq!(offset_of!(GnCodeCommentFields, repeat_off), 32);
    assert_eq!(offset_of!(GnCodeCommentFields, repeat_len), 36);

    assert_eq!(size_of::<GnCodeProtoFields>(), 24);
    assert_eq!(offset_of!(GnCodeProtoFields, bytes_off), 0);
    assert_eq!(offset_of!(GnCodeProtoFields, bytes_len), 4);
    assert_eq!(offset_of!(GnCodeProtoFields, address), 8);
    assert_eq!(offset_of!(GnCodeProtoFields, in_delay_slot), 16);
    assert_eq!(offset_of!(GnCodeProtoFields, pad), 17);

    assert_eq!(size_of::<GnCodeContextFields>(), 12);
    assert_eq!(offset_of!(GnCodeContextFields, off), 0);
    assert_eq!(offset_of!(GnCodeContextFields, len), 4);
    assert_eq!(offset_of!(GnCodeContextFields, pad), 8);

    assert_eq!(size_of::<GnCodeUnitRow>(), 24);
    assert_eq!(offset_of!(GnCodeUnitRow, key), 0);
    assert_eq!(offset_of!(GnCodeUnitRow, ref_id), 8);
    assert_eq!(offset_of!(GnCodeUnitRow, kind), 16);
    assert_eq!(offset_of!(GnCodeUnitRow, flags), 17);
    assert_eq!(offset_of!(GnCodeUnitRow, _pad), 18);
}

// R1: the pure encoder must distinguish n from n + 2^24 (slot wrap),
// keep the family byte, and split slot/gen exactly as documented.
#[test]
fn cursor_id_encoding_distinguishes_wrap_and_splits() {
    let a = encode_cursor_id(1);
    let b = encode_cursor_id(1 + (1u64 << 24));
    assert_ne!(
        a, b,
        "n and n+2^24 must encode differently (generation differs)"
    );
    assert_eq!(a >> 56, CODE_FAMILY);
    assert_eq!(b >> 56, CODE_FAMILY);
    assert_eq!((a >> 32) & 0x00FF_FFFF, 1, "slot of n=1");
    assert_eq!(a & 0x00FF_FFFF, 0, "gen of n=1");
    assert_eq!((b >> 32) & 0x00FF_FFFF, 1, "slot of n=1+2^24");
    assert_eq!(b & 0x00FF_FFFF, 1, "gen of n=1+2^24");
    let c = encode_cursor_id((5u64 << 24) | 7);
    assert_eq!((c >> 32) & 0x00FF_FFFF, 7);
    assert_eq!(c & 0x00FF_FFFF, 5);
    // Two live opens never alias (sanity through the atomic counter).
    assert_ne!(cursor_id(), cursor_id());
    assert!(is_code_cursor(encode_cursor_id(9)));
}

// R1/R5-4: a closed cursor handle stays dead (-100 on reuse).
#[test]
fn stale_cursor_handle_after_close_is_bad_handle() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=10);
    let ranges = [10i64, 10];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let stale = cur;
    assert_eq!(unsafe { gn_code_cursor_close(stale) }, 0);
    let mut raw = [0u8; 64];
    let (mut used, mut count, mut more) = (0i32, 4i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_cursor_page(
                stale,
                raw.as_mut_ptr(),
                64,
                &mut used,
                &mut count,
                &mut more,
            )
        },
        -100
    );
    let mut arr = [empty_inst(0); 1];
    let (mut n, mut m2) = (1i32, 0u8);
    assert_eq!(
        unsafe { gn_code_inst_iter_next(stale, arr.as_mut_ptr(), 1, &mut n, &mut m2) },
        -100
    );
}

// R4: an absurd range_count must be refused before any deref/allocation.
#[test]
fn open_rejects_huge_range_count_without_reading() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    let ranges = [10i64, 20];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), i32::MAX, &mut cur) },
        -4,
        "i32::MAX ranges must be refused by the ceiling, got rc above"
    );
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), (1 << 20) + 1, &mut cur) },
        -4
    );
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), -1, &mut cur) },
        -4
    );
}

// R5-1 (FFI side): blob lengths below -1 are illegal, -1 stays null.
#[test]
fn blob_arg_rejects_lengths_below_minus_one() {
    let byte = b'x';
    assert_eq!(blob_arg(&byte, -5, "test").unwrap_err(), -4);
    assert_eq!(blob_arg(&byte, -2, "test").unwrap_err(), -4);
    assert_eq!(blob_arg(&byte, -1, "test").unwrap(), None);
    assert_eq!(blob_arg(&byte, 0, "test").unwrap(), Some(&[][..]));
}

// R5-6: lengths that do not fit i32 must be refused, never truncated.
#[test]
fn i32_len_guard_refuses_overflow() {
    assert_eq!(check_i32_len(0).unwrap(), 0);
    assert_eq!(check_i32_len(42).unwrap(), 42);
    assert_eq!(check_i32_len(i32::MAX as usize).unwrap(), i32::MAX);
    assert_eq!(check_i32_len(i32::MAX as usize + 1).unwrap_err(), -4);
    assert_eq!(check_i32_len(usize::MAX).unwrap_err(), -4);
}

// R5-7: merge rejection paths each answer their documented code.
#[test]
fn merge_rejection_paths_answer_illegal_arg() {
    let bm = open_bmgr();
    let inst = open_table(bm, &[2, 0]);
    let data = open_table(bm, &[3]);
    let mut rows = [GnCodeUnitRow {
        key: 0,
        ref_id: 0,
        kind: 0,
        flags: 0,
        _pad: [0; 6],
    }; 2];
    let (mut count, mut more, mut nk, mut nr) = (0i32, 0u8, 0i64, 0u8);
    // cap == 0 and cap < 0.
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                rows.as_mut_ptr(),
                0,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                rows.as_mut_ptr(),
                -3,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    // out null.
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                std::ptr::null_mut(),
                2,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    // misaligned out (address +1).
    let misaligned = unsafe { (rows.as_mut_ptr() as *mut u8).add(1) } as *mut GnCodeUnitRow;
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                misaligned,
                2,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    // lo > hi.
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                101,
                100,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                rows.as_mut_ptr(),
                2,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    // resume_rank outside {0,1,2,255}.
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                3,
                u64::MAX,
                rows.as_mut_ptr(),
                2,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
    assert_eq!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                100,
                0,
                254,
                u64::MAX,
                rows.as_mut_ptr(),
                2,
                &mut count,
                &mut more,
                &mut nk,
                &mut nr,
            )
        },
        -4
    );
}

// R2: a generation mismatch answers the dedicated -10, in all three
// shapes: stale pinned gen, and a pinned gen against an empty (bm=0)
// projection whose generation is 0.
#[test]
fn merge_stale_generation_answers_minus_ten() {
    use crate::db::ffi_mem::{
        gn_mem_attach, gn_mem_initialized_generation, gn_mem_set_block_addr,
        gn_mem_set_span_keys, GnMemSpanKey, GnMemSub,
    };
    let bm = open_bmgr();
    let inst = open_table(bm, &[2, 0]);
    let data = open_table(bm, &[3]);
    let subs = [GnMemSub {
        kind: 2,
        chain_id: -1,
        byte_len: 64,
        block_offset: 0,
        chain_base: 0,
    }];
    assert_eq!(unsafe { gn_mem_attach(bm, 1, subs.as_ptr(), 1) }, 0);
    assert_eq!(unsafe { gn_mem_set_block_addr(bm, 1, 0, 0, 5) }, 0);
    let keys = [GnMemSpanKey {
        key_lo: 100,
        key_hi: 164,
    }];
    assert_eq!(unsafe { gn_mem_set_span_keys(bm, 1, keys.as_ptr(), 1) }, 0);
    let mut gen = 0u64;
    assert_eq!(unsafe { gn_mem_initialized_generation(bm, &mut gen) }, 0);
    let mut rows = [GnCodeUnitRow {
        key: 0,
        ref_id: 0,
        kind: 0,
        flags: 0,
        _pad: [0; 6],
    }; 2];
    let (mut count, mut more, mut nk, mut nr) = (0i32, 0u8, 0i64, 0u8);
    let rc = unsafe {
        gn_code_unit_merge_page(
            inst,
            data,
            bm,
            0,
            200,
            0,
            code::MERGE_RESUME_START,
            gen + 999,
            rows.as_mut_ptr(),
            2,
            &mut count,
            &mut more,
            &mut nk,
            &mut nr,
        )
    };
    assert_eq!(
        rc, -10,
        "stale generation must answer GN_E_STALE_SNAPSHOT (-10)"
    );
    assert_eq!(rc, GN_E_STALE_SNAPSHOT);
    assert!(last_error().contains("generation"), "{}", last_error());
    // bm == 0 pins generation 0: a nonzero expectation is stale too.
    let rc0 = unsafe {
        gn_code_unit_merge_page(
            inst,
            data,
            0,
            0,
            200,
            0,
            code::MERGE_RESUME_START,
            7,
            rows.as_mut_ptr(),
            2,
            &mut count,
            &mut more,
            &mut nk,
            &mut nr,
        )
    };
    assert_eq!(rc0, -10);
    // u64::MAX still skips the check.
    let rc_ok = unsafe {
        gn_code_unit_merge_page(
            inst,
            data,
            0,
            0,
            200,
            0,
            code::MERGE_RESUME_START,
            u64::MAX,
            rows.as_mut_ptr(),
            2,
            &mut count,
            &mut more,
            &mut nk,
            &mut nr,
        )
    };
    assert_eq!(rc_ok, 0);
}

// R5-2 (FFI side): encode calls map MalformedOut to -9, decode calls keep
// malformed bodies at -1, so Java can tell "grow buffer" from "bad body".
#[test]
fn encode_out_too_small_answers_minus_nine_decode_malformed_minus_one() {
    let mut out = [0u8; 4];
    let mut used = 0i32;
    assert_eq!(
        unsafe { gn_code_inst_encode(42, 0x40, out.as_mut_ptr(), 4, &mut used) },
        -9
    );
    assert_eq!(
        unsafe { gn_code_data_encode(42, out.as_mut_ptr(), 4, &mut used) },
        -9
    );
    let mut body4 = [0u8; 4];
    assert_eq!(
        unsafe {
            gn_code_comment_encode(
                [b'x'].as_ptr(),
                1,
                std::ptr::null(),
                -1,
                std::ptr::null(),
                -1,
                std::ptr::null(),
                -1,
                std::ptr::null(),
                -1,
                body4.as_mut_ptr(),
                4,
                &mut used,
            )
        },
        -9
    );
    assert_eq!(
        unsafe {
            gn_code_proto_encode(
                [0xDEu8].as_ptr(),
                1,
                0x1000,
                0,
                body4.as_mut_ptr(),
                4,
                &mut used,
            )
        },
        -9
    );
    assert_eq!(
        unsafe { gn_code_context_encode(b"abc".as_ptr(), 3, body4.as_mut_ptr(), 2, &mut used) },
        -9
    );
    assert_eq!(
        unsafe {
            gn_code_history_encode(
                1,
                0,
                0,
                0,
                [b'x'].as_ptr(),
                1,
                std::ptr::null(),
                -1,
                2,
                body4.as_mut_ptr(),
                4,
                &mut used,
            )
        },
        -9
    );
    // Decode of a truncated body stays -1 (not -9).
    let mut proto = 0i32;
    let mut flags = 0u8;
    let tiny = [0u8; 3];
    assert_eq!(
        unsafe { gn_code_inst_decode(tiny.as_ptr(), 3, &mut proto, &mut flags) },
        -1
    );
}

// R5-4: if the engine fails to open mid-iteration the cursor is removed,
// so the next call answers -100 instead of an empty successful page.
#[test]
fn cursor_page_engine_open_failure_removes_cursor() {
    use crate::db::ffi_table::gn_table_dispose;
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=20);
    let ranges = [10i64, 20];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    // Kill the table underneath the lazy engine open; the first page
    // must fail and the cursor must be gone afterwards.
    assert_eq!(gn_table_dispose(t), 0);
    let mut raw = [0u8; 64];
    let (mut used, mut count, mut more) = (0i32, 4i32, 0u8);
    let rc = unsafe {
        gn_code_cursor_page(cur, raw.as_mut_ptr(), 64, &mut used, &mut count, &mut more)
    };
    assert_ne!(
        rc, 0,
        "page over a disposed table must fail, not return an empty page"
    );
    // Note: the engine answers the disposed table itself with -100, so
    // the first rc may already be -100; the invariant under test is
    // that it is never an empty successful page, and stays -100.
    // The first call zeroed *out_count (in-capacity slot); restore it so
    // the second call is a well-formed request and can only fail on the
    // missing cursor.
    count = 4;
    assert_eq!(
        unsafe {
            gn_code_cursor_page(cur, raw.as_mut_ptr(), 64, &mut used, &mut count, &mut more)
        },
        -100,
        "cursor must be removed after an engine-open failure"
    );
}

fn open_bmgr() -> u64 {
    let mut h = 0u64;
    assert_eq!(
        gn_bmgr_open(std::ptr::null(), 1024, 64 * 1024, 10, &mut h),
        0
    );
    h
}

fn open_table(bm: u64, fields: &[u8]) -> u64 {
    let mut h = 0u64;
    assert_eq!(
        gn_table_open(bm, -1, 3, 0, fields.as_ptr(), fields.len() as i32, &mut h),
        0
    );
    h
}

fn put(t: u64, k: i64, body: &[u8]) {
    let (mut root, mut ins) = (-1i32, 0u8);
    assert_eq!(
        gn_table_put(t, k, body.as_ptr(), body.len() as i32, &mut root, &mut ins),
        0
    );
}

fn last_error() -> String {
    unsafe {
        std::ffi::CStr::from_ptr(crate::gn_last_error())
            .to_string_lossy()
            .into_owned()
    }
}

fn empty_inst(key: i64) -> GnCodeInst {
    GnCodeInst {
        key,
        proto_id: 0,
        flags: 0,
        found: 0,
        pad: [0; 2],
    }
}

fn empty_data(key: i64) -> GnCodeData {
    GnCodeData {
        key,
        datatype_id: 0,
        found: 0,
        pad: [0; 7],
    }
}

fn empty_comment(key: i64) -> GnCodeComment {
    GnCodeComment {
        key,
        found: 0,
        eol_off: 0,
        eol_len: 0,
        pre_off: 0,
        pre_len: 0,
        post_off: 0,
        post_len: 0,
        plate_off: 0,
        plate_len: 0,
        repeat_off: 0,
        repeat_len: 0,
    }
}

#[test]
fn inst_get_missing_found_zero() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]); // INT, BYTE
    let mut out = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(t, 100, &mut out) }, 0);
    assert_eq!((out.found, out.proto_id, out.flags), (0, 0, 0));
}

#[test]
fn inst_get_decodes_row() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    let mut body = 42i32.to_be_bytes().to_vec();
    body.push(0xA5);
    put(t, 100, &body);
    let mut out = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(t, 100, &mut out) }, 0);
    assert_eq!(
        (out.key, out.found, out.proto_id, out.flags),
        (100, 1, 42, 0xA5)
    );
}

#[test]
fn inst_boundary_direction_and_inclusive() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    for k in [10i64, 20, 30] {
        let mut b = (k as i32).to_be_bytes().to_vec();
        b.push(0);
        put(t, k, &b);
    }
    let mut o = empty_inst(0);
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 25, 1, 0, &mut o) },
        0
    );
    assert_eq!((o.key, o.found), (30, 1));
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 30, 0, 0, &mut o) },
        0
    );
    assert_eq!(o.found, 0);
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, i64::MIN, i64::MAX, 25, 1, 1, &mut o) },
        0
    );
    assert_eq!((o.key, o.found), (20, 1));
    assert_eq!(
        unsafe { gn_code_inst_boundary(t, 10, 20, 100, 1, 1, &mut o) },
        0
    );
    assert_eq!(o.key, 20);
}

/// DA126: the stateless merge page walks inst/data/projection streams
/// in (key, rank) order, resumes strictly after the last emitted row,
/// refuses a stale projection generation, and degrades to the two
/// table streams when `bm` is 0.
#[test]
fn unit_merge_page_merges_tables_and_projection() {
    use crate::db::ffi_mem::{
        gn_mem_attach, gn_mem_initialized_generation, gn_mem_set_block_addr,
        gn_mem_set_span_keys, GnMemSpanKey, GnMemSub,
    };
    let bm = open_bmgr();
    let inst = open_table(bm, &[2, 0]);
    let data = open_table(bm, &[3]);
    for (key, proto, flags) in [(100i64, 7i32, 0x40u8), (130, 8, 0)] {
        let mut body = proto.to_be_bytes().to_vec();
        body.push(flags);
        put(inst, key, &body);
    }
    put(data, 100, &55i64.to_be_bytes());
    put(data, 120, &56i64.to_be_bytes());
    // One Buffer span (served) + one Uninitialized span (skipped),
    // keys 100..164 and 164..180, perm 5 (read+execute).
    let subs = [
        GnMemSub {
            kind: 2,
            chain_id: -1,
            byte_len: 64,
            block_offset: 0,
            chain_base: 0,
        },
        GnMemSub {
            kind: 3,
            chain_id: -1,
            byte_len: 16,
            block_offset: 64,
            chain_base: 0,
        },
    ];
    assert_eq!(unsafe { gn_mem_attach(bm, 1, subs.as_ptr(), 2) }, 0);
    assert_eq!(unsafe { gn_mem_set_block_addr(bm, 1, 0, 0, 5) }, 0);
    let keys = [
        GnMemSpanKey {
            key_lo: 100,
            key_hi: 164,
        },
        GnMemSpanKey {
            key_lo: 164,
            key_hi: 180,
        },
    ];
    assert_eq!(unsafe { gn_mem_set_span_keys(bm, 1, keys.as_ptr(), 2) }, 0);
    let mut gen = 0u64;
    assert_eq!(unsafe { gn_mem_initialized_generation(bm, &mut gen) }, 0);

    let page = |bm: u64,
                resume_key: i64,
                resume_rank: u8,
                expected: u64,
                cap: i32|
     -> (i32, Vec<(i64, u8, i64, u8)>, u8, i64, u8) {
        let mut out = [GnCodeUnitRow {
            key: 0,
            ref_id: 0,
            kind: 0,
            flags: 0,
            _pad: [0; 6],
        }; 8];
        let (mut count, mut more, mut next_key, mut next_rank) = (0i32, 0u8, 0i64, 0u8);
        let rc = unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                0,
                200,
                resume_key,
                resume_rank,
                expected,
                out.as_mut_ptr(),
                cap,
                &mut count,
                &mut more,
                &mut next_key,
                &mut next_rank,
            )
        };
        let rows = out[..count.max(0) as usize]
            .iter()
            .map(|r| (r.key, r.kind, r.ref_id, r.flags))
            .collect();
        (rc, rows, more, next_key, next_rank)
    };

    let (rc, rows, more, nk, nr) = page(bm, 0, code::MERGE_RESUME_START, gen, 3);
    assert_eq!(rc, 0);
    assert_eq!(
        rows,
        [(100, 0, 7, 0x40), (100, 1, 55, 0), (100, 2, 5, 0)],
        "tie at 100 orders inst < data < memory"
    );
    assert_eq!((more, nk, nr), (1, 100, 2));

    let (rc, rows, more, _, _) = page(bm, nk, nr, gen, 8);
    assert_eq!(rc, 0);
    assert_eq!(rows, [(120, 1, 56, 0), (130, 0, 8, 0)]);
    assert_eq!(more, 0);

    // A stale generation refuses rather than serving a torn merge.
    let (rc, _, _, _, _) = page(bm, 0, code::MERGE_RESUME_START, gen + 999, 8);
    assert_ne!(rc, 0, "generation mismatch must refuse");

    // bm == 0: table streams only, no memory rows.
    let (rc, rows, more, _, _) = page(0, 0, code::MERGE_RESUME_START, u64::MAX, 8);
    assert_eq!(rc, 0);
    assert_eq!(
        rows,
        [
            (100, 0, 7, 0x40),
            (100, 1, 55, 0),
            (120, 1, 56, 0),
            (130, 0, 8, 0)
        ]
    );
    assert_eq!(more, 0);

    // Reversed bounds are illegal, not an empty page.
    let mut row = GnCodeUnitRow {
        key: 0,
        ref_id: 0,
        kind: 0,
        flags: 0,
        _pad: [0; 6],
    };
    let (mut c, mut m, mut k, mut r) = (0i32, 0u8, 0i64, 0u8);
    assert_ne!(
        unsafe {
            gn_code_unit_merge_page(
                inst,
                data,
                bm,
                200,
                0,
                0,
                code::MERGE_RESUME_START,
                u64::MAX,
                &mut row,
                1,
                &mut c,
                &mut m,
                &mut k,
                &mut r,
            )
        },
        0
    );
}

#[test]
fn data_get_and_malformed_body_reports_reason() {
    let bm = open_bmgr();
    let t = open_table(bm, &[3]); // LONG
    put(t, 5, &77i64.to_be_bytes());
    let mut o = empty_data(0);
    assert_eq!(unsafe { gn_code_data_get(t, 5, &mut o) }, 0);
    assert_eq!((o.found, o.datatype_id), (1, 77));

    // A variable-length schema lets the test store a corrupt 4-byte body
    // that the write path would otherwise reject; the decoder still fails.
    let bad = open_table(bm, &[4]); // STRING
    put(bad, 6, &[0u8; 4]);
    assert_eq!(unsafe { gn_code_data_get(bad, 6, &mut o) }, -1);
    let message = last_error();
    assert!(message.contains("Data"), "{message}");
    assert!(message.contains("key 6"), "{message}");
}

#[test]
fn comment_get_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]); // five STRING
                                              // Captured from db.DBRecord.write: null, "", "中", "a", null.
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let mut meta = empty_comment(0);
    let mut bytes = [0u8; 64];
    let (mut used, mut required) = (0i32, 0i32);
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                bytes.as_mut_ptr(),
                64,
                &mut used,
                &mut required,
            )
        },
        0
    );
    assert_eq!(meta.found, 1);
    assert_eq!((meta.eol_len, meta.pre_len, meta.post_len), (-1, 0, 3));
    assert_eq!((meta.plate_len, meta.repeat_len), (1, -1));
    assert_eq!(
        &bytes[meta.post_off as usize..(meta.post_off + 3) as usize],
        "中".as_bytes()
    );
    assert_eq!(
        &bytes[meta.plate_off as usize..(meta.plate_off + 1) as usize],
        b"a"
    );
    assert_eq!(used, 4);
}

#[test]
fn comment_get_small_buffer_reports_required() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let mut meta = empty_comment(0);
    let mut bytes = [0u8; 1];
    let (mut used, mut required) = (0i32, 0i32);
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                bytes.as_mut_ptr(),
                1,
                &mut used,
                &mut required,
            )
        },
        -9
    );
    assert_eq!((meta.found, used, required), (0, 0, 4));

    let mut big = [0u8; 4];
    assert_eq!(
        unsafe {
            gn_code_comment_get(
                t,
                1,
                &mut meta,
                big.as_mut_ptr(),
                4,
                &mut used,
                &mut required,
            )
        },
        0
    );
    assert_eq!((meta.found, used), (1, 4));
}

#[test]
fn bad_handle_and_null_out() {
    let mut o = empty_inst(0);
    assert_eq!(unsafe { gn_code_inst_get(0, 1, &mut o) }, -100);
    assert_eq!(unsafe { gn_code_inst_get(1, 1, std::ptr::null_mut()) }, -4);
}

fn empty_proto(key: i64) -> GnCodeProto {
    GnCodeProto {
        proto_id: key,
        address: 0,
        bytes_off: 0,
        bytes_len: 0,
        in_delay_slot: 0,
        found: 0,
        pad: [0; 4],
    }
}

fn empty_context(key: i64) -> GnCodeContext {
    GnCodeContext {
        key,
        off: 0,
        len: 0,
        found: 0,
    }
}

fn put_inst_range(t: u64, keys: std::ops::RangeInclusive<i64>) {
    for k in keys {
        let mut b = (k as i32).to_be_bytes().to_vec();
        b.push(0);
        put(t, k, &b);
    }
}

fn drain_inst(cur: u64, page: i32) -> Vec<i64> {
    let mut seen = Vec::new();
    loop {
        let mut arr = [empty_inst(0); 8];
        let (mut n, mut more) = (page, 0u8);
        assert_eq!(
            unsafe { gn_code_inst_iter_next(cur, arr.as_mut_ptr(), page, &mut n, &mut more) },
            0
        );
        for entry in arr.iter().take(n as usize) {
            seen.push(entry.key);
        }
        if more == 0 {
            break;
        }
    }
    seen
}

#[test]
fn inst_iter_multi_range_no_dup_miss() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=40);
    let ranges = [10i64, 20, 21, 30, 31, 40];
    let mut cur = 0u64;
    let rc = unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 3, &mut cur) };
    assert_eq!(rc, 0, "open failed: {}", last_error());
    assert_eq!(drain_inst(cur, 4), (10..=40).collect::<Vec<_>>());
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
}

#[test]
fn inst_iter_disjoint_ranges() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=30);
    let ranges = [10i64, 12, 20, 22];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 2, &mut cur) },
        0
    );
    assert_eq!(drain_inst(cur, 2), vec![10, 11, 12, 20, 21, 22]);
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
}

#[test]
fn inst_iter_close_is_idempotent_and_bad_family_rejected() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=10);
    let ranges = [10i64, 10];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);
    assert_eq!(unsafe { gn_code_inst_iter_close(cur) }, 0);

    let mut arr = [empty_inst(0); 1];
    let (mut n, mut more) = (1i32, 0u8);
    assert_eq!(
        unsafe { gn_code_inst_iter_next(cur, arr.as_mut_ptr(), 1, &mut n, &mut more) },
        -100
    );
    assert_eq!(unsafe { gn_code_cursor_close((0x01u64 << 56) | 1) }, -100);
}

#[test]
fn generic_cursor_page_returns_raw_envelope() {
    let bm = open_bmgr();
    let t = open_table(bm, &[2, 0]);
    put_inst_range(t, 10..=10);
    let ranges = [10i64, 10];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_inst_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut raw = [0u8; 64];
    let mut used = 0i32;
    let mut count = 4i32;
    let mut more = 0u8;
    assert_eq!(
        unsafe {
            gn_code_cursor_page(cur, raw.as_mut_ptr(), 64, &mut used, &mut count, &mut more)
        },
        0
    );
    assert_eq!((count, more), (1, 0));
    assert_eq!(i64::from_be_bytes(raw[0..8].try_into().unwrap()), 10);
    assert_eq!(i32::from_be_bytes(raw[8..12].try_into().unwrap()), 5);
    assert_eq!(used, 17);
    assert_eq!(unsafe { gn_code_cursor_close(cur) }, 0);
}

#[test]
fn comment_iter_carries_bytes_and_null() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let ranges = [1i64, 1];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_comment_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = [empty_comment(0); 4];
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (4i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                4,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!(
        (meta[0].eol_len, meta[0].pre_len, meta[0].post_len),
        (-1, 0, 3)
    );
    assert_eq!((meta[0].plate_len, meta[0].repeat_len), (1, -1));
    assert_eq!(
        &bytes[meta[0].post_off as usize..(meta[0].post_off + 3) as usize],
        "中".as_bytes()
    );
    assert_eq!(used, 4);

    n = 1;
    let (mut d_used, mut d_required, mut d_more) = (0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                4,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut d_used,
                &mut d_required,
                &mut d_more,
            )
        },
        0
    );
    assert_eq!((n, d_more), (0, 0));
    assert_eq!(unsafe { gn_code_comment_iter_close(cur) }, 0);
}

#[test]
fn comment_iter_buffer_too_small_does_not_advance() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4, 4, 4, 4, 4]);
    let body = [
        0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0xe4, 0xb8,
        0xad, 0x00, 0x00, 0x00, 0x01, 0x61, 0xff, 0xff, 0xff, 0xff,
    ];
    put(t, 1, &body);

    let ranges = [1i64, 1];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_comment_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = [empty_comment(0); 1];
    let mut small = [0u8; 1];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                small.as_mut_ptr(),
                1,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        -9
    );
    assert_eq!((n, used, required, more), (0, 0, 4, 1));

    n = 1;
    let mut big = [0u8; 4];
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                big.as_mut_ptr(),
                4,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, used), (1, 4));

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_comment_iter_next(
                cur,
                meta.as_mut_ptr(),
                1,
                big.as_mut_ptr(),
                4,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_comment_iter_close(cur) }, 0);
}

#[test]
fn proto_iter_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[5, 3, 6]); // BINARY, LONG, BOOLEAN
                                        // Captured from db.DBRecord.write: {DE,AD}, 0x1000, true.
    put(
        t,
        7,
        &[0, 0, 0, 2, 0xde, 0xad, 0, 0, 0, 0, 0, 0, 0x10, 0, 1],
    );

    let ranges = [7i64, 7];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_proto_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = empty_proto(0);
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_proto_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!((meta.proto_id, meta.address, meta.found), (7, 0x1000, 1));
    assert_eq!(meta.in_delay_slot, 1);
    assert_eq!(&bytes[..2], &[0xde, 0xad]);

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_proto_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_proto_iter_close(cur) }, 0);
}

#[test]
fn context_iter_decodes_real_java_bytes() {
    let bm = open_bmgr();
    let t = open_table(bm, &[4]);
    put(t, 3, &[0, 0, 0, 3, b'a', b'b', b'c']);

    let ranges = [3i64, 3];
    let mut cur = 0u64;
    assert_eq!(
        unsafe { gn_code_context_iter_open(t, ranges.as_ptr(), 1, &mut cur) },
        0
    );
    let mut meta = empty_context(0);
    let mut bytes = [0u8; 64];
    let (mut n, mut used, mut required, mut more) = (1i32, 0i32, 0i32, 0u8);
    assert_eq!(
        unsafe {
            gn_code_context_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!(n, 1);
    assert_eq!((meta.key, meta.len, meta.found), (3, 3, 1));
    assert_eq!(&bytes[meta.off as usize..(meta.off + 3) as usize], b"abc");

    n = 1;
    assert_eq!(
        unsafe {
            gn_code_context_iter_next(
                cur,
                &mut meta,
                1,
                bytes.as_mut_ptr(),
                64,
                &mut n,
                &mut used,
                &mut required,
                &mut more,
            )
        },
        0
    );
    assert_eq!((n, more), (0, 0));
    assert_eq!(unsafe { gn_code_context_iter_close(cur) }, 0);
}
