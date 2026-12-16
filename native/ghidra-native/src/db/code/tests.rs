use super::*;

fn be_i32(v: i32) -> [u8; 4] {
    v.to_be_bytes()
}

fn be_i64(v: i64) -> [u8; 8] {
    v.to_be_bytes()
}

#[test]
fn instruction_decodes_exact_five_bytes() {
    let mut b = Vec::new();
    b.extend_from_slice(&be_i32(42));
    b.push(0xA5);
    assert_eq!(decode_instruction(&b), Ok((42, 0xA5)));
}

#[test]
fn instruction_rejects_truncated_and_trailing() {
    assert!(decode_instruction(&[0, 0, 0]).is_err());
    let mut b = Vec::new();
    b.extend_from_slice(&be_i32(1));
    b.push(0);
    b.push(0); // trailing
    assert!(decode_instruction(&b).is_err());
}

#[test]
fn data_decodes_exact_eight_bytes() {
    assert_eq!(
        decode_data(&be_i64(0x0102_0304_0506_0708)),
        Ok(0x0102_0304_0506_0708)
    );
    assert!(decode_data(&be_i64(1)[..7]).is_err());
    let mut b = be_i64(1).to_vec();
    b.push(0);
    assert!(decode_data(&b).is_err());
}

/// Decode a lowercase hex string; used to pin tests to real Java output.
fn hex(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

// Captured from the existing Java `db.DBRecord.write` (RowBodyGolden),
// not inferred from source. EOL=null, PRE="", POST="中", PLATE="a",
// REPEATABLE=null.
const COMMENT_BODY: &str = "ffffffff0000000000000003e4b8ad0000000161ffffffff";
// Bytes={DE,AD}, Address=0x1000, InDelaySlot=true.
const PROTO_BODY: &str = "00000002dead000000000000100001";
// Bytes=null, Address=0, InDelaySlot=false.
const PROTO_NULL_BODY: &str = "ffffffff000000000000000000";
const CONTEXT_TEXT_BODY: &str = "00000003616263";
const CONTEXT_NULL_BODY: &str = "ffffffff";
const CONTEXT_EMPTY_BODY: &str = "00000000";
const CONTEXT_UTF8_BODY: &str = "00000003e4b8ad";

#[test]
fn comment_decodes_real_java_bytes() {
    let b = hex(COMMENT_BODY);
    let f = decode_comment(&b).unwrap();
    assert_eq!(f.eol, None);
    assert_eq!(f.pre, Some(&[][..]));
    assert_eq!(f.post, Some("\u{4e2d}".as_bytes()));
    assert_eq!(f.plate, Some(&b"a"[..]));
    assert_eq!(f.repeatable, None);
}

#[test]
fn comment_rejects_truncated_real_bytes() {
    let b = hex(COMMENT_BODY);
    assert!(decode_comment(&b[..b.len() - 1]).is_err());
}

#[test]
fn prototype_decodes_real_java_bytes() {
    let b = hex(PROTO_BODY);
    assert_eq!(
        decode_prototype(&b),
        Ok((Some(&[0xDE, 0xAD][..]), 0x1000, true))
    );
    assert_eq!(
        decode_prototype(&hex(PROTO_NULL_BODY)),
        Ok((None, 0, false))
    );
    assert!(decode_prototype(&b[..b.len() - 1]).is_err());
}

#[test]
fn history_round_trips_three_states() {
    // (data, expected decode) triples: null / empty / normal text.
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (None, None),
        (Some(&[][..]), Some(&[][..])),
        (Some(&b"plate text"[..]), Some(&b"plate text"[..])),
    ];
    for (data, want) in cases {
        let body = HistoryBody {
            address: 0x1000,
            comment_type: 3,
            pos1: -1,
            pos2: 7,
            data,
            user: Some(b"qiang"),
            date: 0x0102_0304_0506_0708,
        };
        let need = history_body_len(&body).unwrap();
        let mut buf = vec![0u8; need];
        let n = encode_history(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_history(&buf).unwrap();
        assert_eq!(f.address, 0x1000);
        assert_eq!(f.comment_type, 3);
        assert_eq!(f.pos1, -1);
        assert_eq!(f.pos2, 7);
        assert_eq!(f.data, want);
        assert_eq!(f.user, Some(&b"qiang"[..]));
        assert_eq!(f.date, 0x0102_0304_0506_0708);
    }
}

#[test]
fn history_rejects_truncated_and_trailing() {
    let body = HistoryBody {
        address: 1,
        comment_type: 0,
        pos1: 0,
        pos2: 0,
        data: Some(b"x"),
        user: None,
        date: 2,
    };
    let need = history_body_len(&body).unwrap();
    let mut buf = vec![0u8; need];
    encode_history(&body, &mut buf).unwrap();
    assert!(decode_history(&buf[..buf.len() - 1]).is_err());
    let mut trailing = buf.clone();
    trailing.push(0);
    assert!(decode_history(&trailing).is_err());
}

#[test]
fn history_user_null_round_trip() {
    let body = HistoryBody {
        address: 0,
        comment_type: 5,
        pos1: 0,
        pos2: 0,
        data: None,
        user: None,
        date: 0,
    };
    let need = history_body_len(&body).unwrap();
    let mut buf = vec![0u8; need];
    let n = encode_history(&body, &mut buf).unwrap();
    assert_eq!(n, need);
    let f = decode_history(&buf).unwrap();
    assert_eq!(f.data, None);
    assert_eq!(f.user, None);
}

#[test]
fn context_decodes_real_java_bytes() {
    assert_eq!(
        decode_context(&hex(CONTEXT_TEXT_BODY)),
        Ok(Some(&b"abc"[..]))
    );
    assert_eq!(decode_context(&hex(CONTEXT_NULL_BODY)), Ok(None));
    assert_eq!(decode_context(&hex(CONTEXT_EMPTY_BODY)), Ok(Some(&[][..])));
    assert_eq!(
        decode_context(&hex(CONTEXT_UTF8_BODY)),
        Ok(Some("\u{4e2d}".as_bytes()))
    );
}

#[test]
fn page_entries_parse_two_records() {
    let mut page = Vec::new();
    page.extend_from_slice(&10i64.to_be_bytes());
    page.extend_from_slice(&5i32.to_be_bytes());
    page.extend_from_slice(&[1, 2, 3, 4, 5]);
    page.extend_from_slice(&20i64.to_be_bytes());
    page.extend_from_slice(&8i32.to_be_bytes());
    page.extend_from_slice(&[9u8; 8]);
    let e = decode_page_entries(&page, 2).unwrap();
    assert_eq!((e[0].key, e[0].body), (10, &[1, 2, 3, 4, 5][..]));
    assert_eq!((e[1].key, e[1].body.len()), (20, 8));
    assert!(decode_page_entries(&page, 3).is_err());
}

// LS-2 code-M3: encoders. The expected bytes are what Java
// `db.DBRecord.write` produces for the same schema (big-endian ints,
// STRING = i32 len with -1 for null, BOOLEAN = one byte), captured via
// the `:DB` golden bodies already used by the decoders above.
const INST_BODY: &str = "0000002a40";
const INST_BODY_NEG: &str = "ffffffff80";
const DATA_BODY: &str = "0000000000001234";
const DATA_BODY_NEG: &str = "ffffffffffffffff";

#[test]
fn instruction_encodes_exact_java_bytes() {
    let mut out = [0u8; 5];
    assert_eq!(encode_instruction(42, 0x40, &mut out), Ok(5));
    assert_eq!(out.to_vec(), hex(INST_BODY));
    assert_eq!(encode_instruction(-1, 0x80, &mut out), Ok(5));
    assert_eq!(out.to_vec(), hex(INST_BODY_NEG));
    let mut small = [0u8; 4];
    assert!(encode_instruction(1, 0, &mut small).is_err());
}

#[test]
fn data_encodes_exact_java_bytes() {
    let mut out = [0u8; 8];
    assert_eq!(encode_data(0x1234, &mut out), Ok(8));
    assert_eq!(out.to_vec(), hex(DATA_BODY));
    assert_eq!(encode_data(-1, &mut out), Ok(8));
    assert_eq!(out.to_vec(), hex(DATA_BODY_NEG));
    let mut small = [0u8; 7];
    assert!(encode_data(1, &mut small).is_err());
}

#[test]
fn comment_encodes_the_decoded_golden_back() {
    let src = CommentBody {
        eol: None,
        pre: Some(&[]),
        post: Some("\u{4e2d}".as_bytes()),
        plate: Some(&b"a"[..]),
        repeatable: None,
    };
    let mut out = vec![0u8; comment_body_len(&src).unwrap()];
    assert_eq!(encode_comment(&src, &mut out), Ok(out.len()));
    assert_eq!(out, hex(COMMENT_BODY));
}

#[test]
fn comment_encoding_rejects_a_short_buffer() {
    let src = CommentBody {
        eol: Some(b"x"),
        pre: None,
        post: None,
        plate: None,
        repeatable: None,
    };
    let mut out = vec![0u8; comment_body_len(&src).unwrap() - 1];
    assert!(encode_comment(&src, &mut out).is_err());
}

// LS-2 code-M3-4: `Prototypes` / `ContextTable` encoders, pinned to the
// same Java-captured bodies the decoders above use.
#[test]
fn prototype_encodes_real_java_bytes() {
    let mut out = [0u8; 15];
    assert_eq!(
        encode_prototype(Some(&[0xDE, 0xAD]), 0x1000, true, &mut out),
        Ok(15)
    );
    assert_eq!(out.to_vec(), hex(PROTO_BODY));
    assert_eq!(encode_prototype(None, 0, false, &mut out), Ok(13));
    assert_eq!(out[..13].to_vec(), hex(PROTO_NULL_BODY));
    let mut small = [0u8; 14];
    assert!(encode_prototype(Some(&[0xDE, 0xAD]), 0, false, &mut small).is_err());
}

#[test]
fn context_encodes_real_java_bytes() {
    let mut out = [0u8; 7];
    assert_eq!(encode_context(Some(b"abc"), &mut out), Ok(7));
    assert_eq!(out.to_vec(), hex(CONTEXT_TEXT_BODY));
    assert_eq!(encode_context(None, &mut out), Ok(4));
    assert_eq!(out[..4].to_vec(), hex(CONTEXT_NULL_BODY));
    assert_eq!(encode_context(Some(&[]), &mut out), Ok(4));
    assert_eq!(out[..4].to_vec(), hex(CONTEXT_EMPTY_BODY));
    assert_eq!(encode_context(Some("\u{4e2d}".as_bytes()), &mut out), Ok(7));
    assert_eq!(out.to_vec(), hex(CONTEXT_UTF8_BODY));
    let mut small = [0u8; 6];
    assert!(encode_context(Some(b"abc"), &mut small).is_err());
}

// LS-2 code-M3-6 (DA126): pure merge ordering, tie ranks, bounds
// clipping and stateless resume. The FFI page function probes the
// same streams by seek; `merge_starts` is the materialized reference
// both are pinned against.
#[test]
fn merge_orders_by_key_then_rank() {
    let inst = [(100, 7, 0x40), (130, 8, 0)];
    let data = [(100, 55), (120, 56)];
    let mem = [(100, 5), (110, 1), (130, 2)];
    let rows = merge_starts(&inst, &data, &mem, 100, 130, 0, MERGE_RESUME_START);
    let got: Vec<(i64, u8, i64)> = rows.iter().map(|r| (r.key, r.rank, r.ref_id)).collect();
    assert_eq!(
        got,
        [
            (100, MERGE_RANK_INST, 7),
            (100, MERGE_RANK_DATA, 55),
            (100, MERGE_RANK_MEMORY, 5),
            (110, MERGE_RANK_MEMORY, 1),
            (120, MERGE_RANK_DATA, 56),
            (130, MERGE_RANK_INST, 8),
            (130, MERGE_RANK_MEMORY, 2),
        ]
    );
    assert_eq!(rows[0].flags, 0x40);
}

#[test]
fn merge_clips_to_bounds() {
    let inst = [(90, 1, 0), (100, 2, 0), (140, 3, 0)];
    let data = [(95, 9)];
    let mem = [(99, 1), (101, 1)];
    let rows = merge_starts(&inst, &data, &mem, 100, 130, 0, MERGE_RESUME_START);
    let got: Vec<(i64, u8)> = rows.iter().map(|r| (r.key, r.rank)).collect();
    assert_eq!(got, [(100, MERGE_RANK_INST), (101, MERGE_RANK_MEMORY)]);
}

#[test]
fn merge_resume_pages_concatenate_to_the_full_sequence() {
    let inst = [(100, 7, 0), (130, 8, 0)];
    let data = [(100, 55), (120, 56)];
    let mem = [(100, 5), (110, 1)];
    let full = merge_starts(&inst, &data, &mem, 0, 200, 0, MERGE_RESUME_START);
    // Resume after the (100, DATA) row: inst@100 must stay skipped,
    // memory@100 must still surface.
    let rest = merge_starts(&inst, &data, &mem, 0, 200, 100, MERGE_RANK_DATA);
    assert_eq!(rest, full[2..]);
    // Resume after everything: empty.
    let last = full.last().unwrap();
    assert!(merge_starts(&inst, &data, &mem, 0, 200, last.key, last.rank).is_empty());
    // Empty streams merge to nothing.
    assert!(merge_starts(&[], &[], &[], 0, 200, 0, MERGE_RESUME_START).is_empty());
}

// R5-1: only -1 is null; any other negative length prefix is malformed,
// and a length disagrees with the remaining bytes. A -5 prefix must not
// silently decode as null (previously every negative was null).
#[test]
fn blob_rejects_negative_lengths_below_minus_one() {
    let mut neg5 = (-5i32).to_be_bytes().to_vec();
    assert!(decode_context(&neg5).is_err(), "-5 must not decode as null");
    assert!(decode_comment(&neg5).is_err());
    let mut neg2 = (-2i32).to_be_bytes().to_vec();
    assert!(decode_context(&neg2).is_err());
    assert!(decode_prototype(&neg2).is_err());
    // A known-bad body: length 5 but only 1 byte follows.
    let mut short = 5i32.to_be_bytes().to_vec();
    short.push(b'x');
    assert!(decode_context(&short).is_err());
    // -1 still null, 0 still empty (guard against over-tightening).
    assert_eq!(decode_context(&[0xff, 0xff, 0xff, 0xff]), Ok(None));
    assert_eq!(decode_context(&[0, 0, 0, 0]), Ok(Some(&[][..])));
    neg5.clear();
}

// R5-2: encode-side failures are distinguishable from decode-side
// malformed input so the FFI can map encode -> -9 and decode -> -1.
#[test]
fn encode_out_too_small_is_distinct_from_malformed() {
    let mut small = [0u8; 4];
    let err = encode_instruction(1, 0, &mut small).unwrap_err();
    assert_eq!(err, ProjectError::MalformedOut("instruction.out"));
    let mut small8 = [0u8; 7];
    assert_eq!(
        encode_data(1, &mut small8).unwrap_err(),
        ProjectError::MalformedOut("data.out")
    );
    assert_eq!(
        encode_comment(
            &CommentBody {
                eol: Some(b"x"),
                pre: None,
                post: None,
                plate: None,
                repeatable: None
            },
            &mut [0u8; 1],
        )
        .unwrap_err(),
        ProjectError::MalformedOut("comment.out")
    );
    assert_eq!(
        encode_prototype(Some(&[0xDE]), 0, false, &mut [0u8; 1]).unwrap_err(),
        ProjectError::MalformedOut("prototype.out")
    );
    assert_eq!(
        encode_context(Some(b"abc"), &mut [0u8; 1]).unwrap_err(),
        ProjectError::MalformedOut("context.out")
    );
    assert_eq!(
        encode_history(
            &HistoryBody {
                address: 0,
                comment_type: 0,
                pos1: 0,
                pos2: 0,
                data: Some(b"x"),
                user: None,
                date: 0,
            },
            &mut [0u8; 1],
        )
        .unwrap_err(),
        ProjectError::MalformedOut("history.out")
    );
}

// LS-5a M2 second leg: Composite (13 col) / Component (7 col) bodies.
// Expected bytes are hand-built from the Java schema field widths
// (big-endian ints, STRING = i32 len with -1 for null, BOOLEAN = one
// byte): the 61/28 fixed parts are the sums of those widths.
#[test]
fn composite_round_trips_three_states() {
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (Some(b"Point"), Some(b"a 2-D point")),
        (None, None),
        (Some(&[][..]), Some(&[][..])),
    ];
    for (name, comment) in cases {
        let body = CompositeBody {
            name,
            comment,
            is_union: true,
            category_id: 0x0102_0304_0506_0708,
            length: -12,
            alignment: 8,
            num_components: 3,
            source_archive_id: -1,
            source_data_type_id: 42,
            source_sync_time: 0x1122_3344_5566_7788u64 as i64,
            last_change_time: -99,
            pack: 2,
            min_align: 4,
        };
        let need = composite_body_len(&body).unwrap();
        let fixed = 4 + 4 + 1 + 8 + 4 + 4 + 4 + 8 + 8 + 8 + 8 + 4 + 4;
        let blobs = name.map_or(0, |b| b.len()) + comment.map_or(0, |b| b.len());
        assert_eq!(need, fixed + blobs);
        let mut buf = vec![0u8; need];
        let n = encode_composite(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_composite(&buf).unwrap();
        assert_eq!(f.name, name);
        assert_eq!(f.comment, comment);
        assert!(f.is_union);
        assert_eq!(f.category_id, 0x0102_0304_0506_0708);
        assert_eq!(f.length, -12);
        assert_eq!(f.alignment, 8);
        assert_eq!(f.num_components, 3);
        assert_eq!(f.source_archive_id, -1);
        assert_eq!(f.source_data_type_id, 42);
        assert_eq!(f.source_sync_time, 0x1122_3344_5566_7788u64 as i64);
        assert_eq!(f.last_change_time, -99);
        assert_eq!(f.pack, 2);
        assert_eq!(f.min_align, 4);
        // Truncated and trailing variants are rejected, not panicked.
        assert!(decode_composite(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_composite(&trailing).is_err());
    }
}

#[test]
fn composite_boolean_is_lenient_nonzero() {
    // Java writes 0/1; any nonzero byte decodes as true (same rule as
    // decode_prototype). Re-encoding canonicalizes back to 1.
    let body = CompositeBody {
        name: None,
        comment: Some(b"x"),
        is_union: true,
        category_id: 0,
        length: 0,
        alignment: 0,
        num_components: 0,
        source_archive_id: 0,
        source_data_type_id: 0,
        source_sync_time: 0,
        last_change_time: 0,
        pack: 0,
        min_align: 0,
    };
    let need = composite_body_len(&body).unwrap();
    let mut buf = vec![0u8; need];
    encode_composite(&body, &mut buf).unwrap();
    // Name prefix (4B) + comment prefix (4B) + comment byte @8, Is Union @9.
    buf[9] = 0x80;
    let f = decode_composite(&buf).unwrap();
    assert!(f.is_union);
}

#[test]
fn composite_rejects_bad_length_prefix() {
    // -2 (below the -1 null sentinel) is malformed, never null.
    let mut bad = (-2i32).to_be_bytes().to_vec();
    bad.extend_from_slice(&[0u8; 57]);
    assert!(decode_composite(&bad).is_err());
}

#[test]
fn component_round_trips_three_states() {
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (Some(b"field0"), Some(b"comment")),
        (None, None),
        (Some(&[][..]), Some(&[][..])),
    ];
    for (field_name, comment) in cases {
        let body = ComponentBody {
            parent: -7,
            offset: 16,
            data_type_id: 0x0102_0304_0506_0708,
            field_name,
            comment,
            size: -3,
            ordinal: 5,
        };
        let need = component_body_len(&body).unwrap();
        let fixed = 8 + 4 + 8 + 4 + 4 + 4 + 4;
        let blobs = field_name.map_or(0, |b| b.len()) + comment.map_or(0, |b| b.len());
        assert_eq!(need, fixed + blobs);
        let mut buf = vec![0u8; need];
        let n = encode_component(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_component(&buf).unwrap();
        assert_eq!(f.parent, -7);
        assert_eq!(f.offset, 16);
        assert_eq!(f.data_type_id, 0x0102_0304_0506_0708);
        assert_eq!(f.field_name, field_name);
        assert_eq!(f.comment, comment);
        assert_eq!(f.size, -3);
        assert_eq!(f.ordinal, 5);
        assert!(decode_component(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_component(&trailing).is_err());
    }
}

#[test]
fn component_rejects_bad_length_prefix() {
    let mut bad = be_i64(1).to_vec();
    bad.extend_from_slice(&be_i32(0));
    bad.extend_from_slice(&be_i64(2));
    bad.extend_from_slice(&(-2i32).to_be_bytes());
    assert!(decode_component(&bad).is_err());
}

// LS-5b M2 leaf tables: Typedef (8 col) / Pointer (3 col) / Array
// (4 col) / Enum (8 col) / EnumValue (4 col) / Builtin (3 col). Fixed
// parts are the sums of the Java schema field widths (big-endian ints,
// STRING = i32 len with -1 for null, SHORT = 2 bytes, BYTE = 1 byte):
// typedef 8+2+4+8*5 = 54, pointer 8+8+1 = 17, array 8+4+4+8 = 24,
// enum 4+4+8+1+8*4 = 49, enum_value 4+8+8+4 = 24, builtin 4+4+8 = 16.
#[test]
fn leaf_typedef_round_trips_three_states() {
    let cases: [Option<&[u8]>; 3] = [Some(b"my_type"), None, Some(&[][..])];
    for name in cases {
        let body = LeafTypedefBody {
            data_type_id: 0x0102_0304_0506_0708,
            flags: -1234,
            name,
            category_id: -9,
            source_archive_id: 1,
            universal_data_type_id: 42,
            source_sync_time: 0x1122_3344_5566_7788u64 as i64,
            last_change_time: -99,
        };
        let need = leaf_typedef_body_len(&body).unwrap();
        let fixed = 8 + 2 + 4 + 8 + 8 + 8 + 8 + 8;
        assert_eq!(need, fixed + name.map_or(0, |b| b.len()));
        let mut buf = vec![0u8; need];
        let n = encode_leaf_typedef(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_leaf_typedef(&buf).unwrap();
        assert_eq!(f.data_type_id, 0x0102_0304_0506_0708);
        assert_eq!(f.flags, -1234);
        assert_eq!(f.name, name);
        assert_eq!(f.category_id, -9);
        assert_eq!(f.source_archive_id, 1);
        assert_eq!(f.universal_data_type_id, 42);
        assert_eq!(f.source_sync_time, 0x1122_3344_5566_7788u64 as i64);
        assert_eq!(f.last_change_time, -99);
        assert!(decode_leaf_typedef(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_leaf_typedef(&trailing).is_err());
        assert_eq!(
            encode_leaf_typedef(&body, &mut vec![0u8; need - 1]).unwrap_err(),
            ProjectError::MalformedOut("leaf_typedef.out")
        );
    }
}

#[test]
fn leaf_typedef_rejects_bad_length_prefix() {
    // -2 (below the -1 null sentinel) is malformed, never null.
    let mut bad = be_i64(1).to_vec();
    bad.extend_from_slice(&(-5i16).to_be_bytes());
    bad.extend_from_slice(&(-2i32).to_be_bytes());
    assert!(decode_leaf_typedef(&bad).is_err());
}

#[test]
fn leaf_pointer_round_trips() {
    let body = LeafPointerBody {
        data_type_id: 0x0102_0304_0506_0708,
        category_id: -2,
        length: 0xFE,
    };
    assert_eq!(leaf_pointer_body_len(&body).unwrap(), 17);
    let mut buf = vec![0u8; 17];
    let n = encode_leaf_pointer(&body, &mut buf).unwrap();
    assert_eq!(n, 17);
    // Hand-built expectation: two i64be longs and one byte.
    let mut expect = be_i64(0x0102_0304_0506_0708).to_vec();
    expect.extend_from_slice(&be_i64(-2));
    expect.push(0xFE);
    assert_eq!(buf, expect);
    let f = decode_leaf_pointer(&buf).unwrap();
    assert_eq!(f.data_type_id, 0x0102_0304_0506_0708);
    assert_eq!(f.category_id, -2);
    assert_eq!(f.length, 0xFE);
    assert!(decode_leaf_pointer(&buf[..16]).is_err());
    let mut trailing = buf.clone();
    trailing.push(0);
    assert!(decode_leaf_pointer(&trailing).is_err());
    assert_eq!(
        encode_leaf_pointer(&body, &mut vec![0u8; 16]).unwrap_err(),
        ProjectError::MalformedOut("leaf_pointer.out")
    );
}

#[test]
fn leaf_array_round_trips() {
    let body = LeafArrayBody {
        data_type_id: -7,
        dimension: 16,
        length: -3,
        category_id: 0x0102_0304_0506_0708,
    };
    assert_eq!(leaf_array_body_len(&body).unwrap(), 24);
    let mut buf = vec![0u8; 24];
    let n = encode_leaf_array(&body, &mut buf).unwrap();
    assert_eq!(n, 24);
    let mut expect = be_i64(-7).to_vec();
    expect.extend_from_slice(&be_i32(16));
    expect.extend_from_slice(&be_i32(-3));
    expect.extend_from_slice(&be_i64(0x0102_0304_0506_0708));
    assert_eq!(buf, expect);
    let f = decode_leaf_array(&buf).unwrap();
    assert_eq!(f.data_type_id, -7);
    assert_eq!(f.dimension, 16);
    assert_eq!(f.length, -3);
    assert_eq!(f.category_id, 0x0102_0304_0506_0708);
    assert!(decode_leaf_array(&buf[..23]).is_err());
    let mut trailing = buf.clone();
    trailing.push(0);
    assert!(decode_leaf_array(&trailing).is_err());
    assert_eq!(
        encode_leaf_array(&body, &mut vec![0u8; 23]).unwrap_err(),
        ProjectError::MalformedOut("leaf_array.out")
    );
}

#[test]
fn leaf_enum_round_trips_three_states() {
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (Some(b"COLOR"), Some(b"a color enum")),
        (None, None),
        (Some(&[][..]), Some(&[][..])),
    ];
    for (name, comment) in cases {
        let body = LeafEnumBody {
            name,
            comment,
            category_id: 0x0102_0304_0506_0708,
            size: 0xFE,
            source_archive_id: -1,
            source_data_type_id: 42,
            source_sync_time: 0x1122_3344_5566_7788u64 as i64,
            last_change_time: -99,
        };
        let need = leaf_enum_body_len(&body).unwrap();
        let fixed = 4 + 4 + 8 + 1 + 8 + 8 + 8 + 8;
        let blobs = name.map_or(0, |b| b.len()) + comment.map_or(0, |b| b.len());
        assert_eq!(need, fixed + blobs);
        let mut buf = vec![0u8; need];
        let n = encode_leaf_enum(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_leaf_enum(&buf).unwrap();
        assert_eq!(f.name, name);
        assert_eq!(f.comment, comment);
        assert_eq!(f.category_id, 0x0102_0304_0506_0708);
        assert_eq!(f.size, 0xFE);
        assert_eq!(f.source_archive_id, -1);
        assert_eq!(f.source_data_type_id, 42);
        assert_eq!(f.source_sync_time, 0x1122_3344_5566_7788u64 as i64);
        assert_eq!(f.last_change_time, -99);
        assert!(decode_leaf_enum(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_leaf_enum(&trailing).is_err());
    }
}

#[test]
fn leaf_enum_rejects_bad_length_prefix() {
    let mut bad = (-2i32).to_be_bytes().to_vec();
    bad.extend_from_slice(&[0u8; 45]);
    assert!(decode_leaf_enum(&bad).is_err());
}

#[test]
fn leaf_enum_value_round_trips_three_states() {
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (Some(b"RED"), Some(b"the red value")),
        (None, None),
        (Some(&[][..]), Some(&[][..])),
    ];
    for (name, comment) in cases {
        let body = LeafEnumValueBody {
            name,
            value: -42,
            enum_id: 0x0102_0304_0506_0708,
            comment,
        };
        let need = leaf_enum_value_body_len(&body).unwrap();
        let fixed = 4 + 8 + 8 + 4;
        let blobs = name.map_or(0, |b| b.len()) + comment.map_or(0, |b| b.len());
        assert_eq!(need, fixed + blobs);
        let mut buf = vec![0u8; need];
        let n = encode_leaf_enum_value(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_leaf_enum_value(&buf).unwrap();
        assert_eq!(f.name, name);
        assert_eq!(f.value, -42);
        assert_eq!(f.enum_id, 0x0102_0304_0506_0708);
        assert_eq!(f.comment, comment);
        assert!(decode_leaf_enum_value(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_leaf_enum_value(&trailing).is_err());
    }
}

#[test]
fn leaf_enum_value_rejects_bad_length_prefix() {
    let mut bad = (-2i32).to_be_bytes().to_vec();
    bad.extend_from_slice(&[0u8; 20]);
    assert!(decode_leaf_enum_value(&bad).is_err());
}

#[test]
fn leaf_builtin_round_trips_three_states() {
    let cases: [(Option<&[u8]>, Option<&[u8]>); 3] = [
        (
            Some(b"undefined"),
            Some(b"ghidra.program.model.data.Undefined"),
        ),
        (None, None),
        (Some(&[][..]), Some(&[][..])),
    ];
    for (name, class_name) in cases {
        let body = LeafBuiltinBody {
            name,
            class_name,
            category_id: 0x0102_0304_0506_0708,
        };
        let need = leaf_builtin_body_len(&body).unwrap();
        let fixed = 4 + 4 + 8;
        let blobs = name.map_or(0, |b| b.len()) + class_name.map_or(0, |b| b.len());
        assert_eq!(need, fixed + blobs);
        let mut buf = vec![0u8; need];
        let n = encode_leaf_builtin(&body, &mut buf).unwrap();
        assert_eq!(n, need);
        let f = decode_leaf_builtin(&buf).unwrap();
        assert_eq!(f.name, name);
        assert_eq!(f.class_name, class_name);
        assert_eq!(f.category_id, 0x0102_0304_0506_0708);
        assert!(decode_leaf_builtin(&buf[..buf.len() - 1]).is_err());
        let mut trailing = buf.clone();
        trailing.push(0);
        assert!(decode_leaf_builtin(&trailing).is_err());
    }
}

#[test]
fn leaf_builtin_rejects_bad_length_prefix() {
    let mut bad = (-2i32).to_be_bytes().to_vec();
    bad.extend_from_slice(&[0u8; 12]);
    assert!(decode_leaf_builtin(&bad).is_err());
}

#[test]
fn pick_next_applies_the_resume_rule() {
    let cands = [(Some(100), 0), (Some(100), 1), (Some(90), 2)];
    // From start: smallest (key, rank) wins.
    assert_eq!(
        pick_merge_next(&cands, 0, MERGE_RESUME_START),
        Some((90, 2, 2))
    );
    // After (100, INST): the data row on the same key is next.
    assert_eq!(pick_merge_next(&cands, 100, 0), Some((100, 1, 1)));
    // After (100, DATA): nothing at 100 is eligible any more.
    assert_eq!(pick_merge_next(&cands, 100, 1), None);
    // Exhausted streams never win.
    let none = [(None, 0), (None, 1), (None, 2)];
    assert_eq!(pick_merge_next(&none, 0, MERGE_RESUME_START), None);
}
