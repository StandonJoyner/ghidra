use super::*;

fn open() -> Bm {
    Bm::open(None, 1024, 64 * 1024, 1).expect("open buffer manager")
}

fn create_raw(bm: &mut Bm, bytes: &[u8]) -> i32 {
    let (id, mut buffer) = bm.create_buffer().expect("create raw buffer");
    buffer[..bytes.len()].copy_from_slice(bytes);
    bm.release_buffer(id, &buffer, true, false)
        .expect("release raw buffer");
    id
}

fn data_node(size: i32, xor: bool, payload: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0u8; DATA_BASE_OFFSET_NONINDEXED as usize + payload.len()];
    bytes[NODE_TYPE_OFFSET as usize] = NODE_TYPE_DATA;
    write_i32(
        &mut bytes,
        DATA_LENGTH_OFFSET as usize,
        encode_data_length(size, xor),
    )
    .expect("encode data length");
    bytes[DATA_BASE_OFFSET_NONINDEXED as usize..].copy_from_slice(payload);
    bytes
}

fn index_node(buffer_size: usize, size: i32, xor: bool, next_id: i32, data_ids: &[i32]) -> Vec<u8> {
    let mut bytes = vec![0u8; buffer_size];
    bytes[NODE_TYPE_OFFSET] = NODE_TYPE_INDEX;
    write_i32(
        &mut bytes,
        DATA_LENGTH_OFFSET,
        encode_data_length(size, xor),
    )
    .expect("index length");
    write_i32(&mut bytes, NEXT_INDEX_ID_OFFSET, next_id).expect("index next");
    for (slot, &id) in data_ids.iter().enumerate() {
        write_i32(&mut bytes, INDEX_BASE_OFFSET + slot * 4, id).expect("index data id");
    }
    bytes
}

#[test]
fn node_header_codecs_preserve_xor_flag_and_index_link() {
    let bytes = [
        NODE_TYPE_INDEX,
        0x80,
        0x00,
        0x00,
        0x05,
        0x00,
        0x00,
        0x00,
        0x07,
    ];
    assert_eq!(
        decode_node_header(&bytes).expect("decode index header"),
        NodeHeader {
            node_type: NODE_TYPE_INDEX,
            data_length: 5,
            use_xor_mask: true,
            next_index_id: Some(7),
        }
    );
    assert_eq!(encode_data_length(5, true), i32::MIN | 5);
    assert_eq!(encode_data_length(i32::MAX, false), i32::MAX);

    let data_header = [NODE_TYPE_DATA, 0x00, 0x00, 0x00, 0x03, 0xaa];
    assert_eq!(
        decode_node_header(&data_header).expect("decode data header"),
        NodeHeader {
            node_type: NODE_TYPE_DATA,
            data_length: 3,
            use_xor_mask: false,
            next_index_id: None,
        }
    );
}

#[test]
fn node_header_codec_rejects_invalid_types_and_short_input() {
    let err = decode_node_header(&[7, 0, 0, 0, 1]).expect_err("invalid node type");
    assert_eq!(err.kind(), BmErrorKind::Io);
    assert_eq!(err.message(), "Invalid Buffer");
    assert!(decode_node_header(&[NODE_TYPE_INDEX, 0, 0, 0]).is_err());
}

#[test]
fn integer_codec_is_big_endian() {
    let mut bytes = [0u8; 6];
    write_i32(&mut bytes, 1, 0x1234_5678).expect("write i32");
    assert_eq!(&bytes, &[0, 0x12, 0x34, 0x56, 0x78, 0]);
    assert_eq!(read_i32(&bytes, 1).expect("read i32"), 0x1234_5678);
    assert!(read_i32(&bytes, 3).is_err());
}

#[test]
fn new_allocates_one_nonindexed_data_node_and_reopens() {
    let mut bm = open();
    let mut chained = ChainedBuffer::new(16, &mut bm).expect("new chained buffer");
    assert_eq!(chained.get_id(), 0);
    assert_eq!(chained.length(), 16);
    assert_eq!(
        chained.get(&mut bm, 0, 16).expect("initial get"),
        vec![0; 16]
    );

    chained.put(&mut bm, 2, &[0x10, 0x20, 0x30]).expect("put");
    chained.put_byte(&mut bm, 15, 0xee).expect("put byte");
    assert_eq!(chained.get_byte(&mut bm, 3).expect("get byte"), 0x20);
    assert_eq!(
        chained.get(&mut bm, 1, 15).expect("get range"),
        [0, 0x10, 0x20, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xee]
    );

    let raw = bm.get_buffer(chained.get_id()).expect("get raw node");
    assert_eq!(raw[0], NODE_TYPE_DATA);
    assert_eq!(
        read_i32(&raw, DATA_LENGTH_OFFSET as usize).expect("length"),
        16
    );
    assert_eq!(
        &raw[DATA_BASE_OFFSET_NONINDEXED as usize..DATA_BASE_OFFSET_NONINDEXED as usize + 16],
        &[0, 0, 0x10, 0x20, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xee]
    );
    bm.release_buffer(chained.get_id(), &raw, false, false)
        .expect("release raw node");

    let mut reopened = ChainedBuffer::open(&mut bm, chained.get_id()).expect("open chained buffer");
    assert_eq!(reopened.length(), 16);
    assert_eq!(
        reopened.get(&mut bm, 0, 16).expect("reopened get"),
        [0, 0, 0x10, 0x20, 0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xee,]
    );
    bm.dispose();
}

#[test]
fn byte_and_range_io_enforce_bounds_without_modifying_data() {
    let mut bm = open();
    let mut chained = ChainedBuffer::new(4, &mut bm).expect("new");
    chained.put(&mut bm, 0, &[1, 2, 3, 4]).expect("put");

    for (offset, len) in [(-1, 1), (4, 1), (3, 2), (i32::MAX, 1)] {
        assert_eq!(
            chained
                .get(&mut bm, offset, len)
                .expect_err("get bounds")
                .kind(),
            BmErrorKind::IllegalArg
        );
        assert_eq!(
            chained
                .put(&mut bm, offset, &[0; 2])
                .expect_err("put bounds")
                .kind(),
            BmErrorKind::IllegalArg
        );
    }
    assert!(chained.get_byte(&mut bm, -1).is_err());
    assert!(chained.put_byte(&mut bm, 4, 0).is_err());
    assert!(chained
        .get(&mut bm, 4, 0)
        .expect("empty get at end")
        .is_empty());
    chained.put(&mut bm, 4, &[]).expect("empty put at end");
    assert_eq!(chained.get(&mut bm, 0, 4).expect("unchanged"), [1, 2, 3, 4]);
    bm.dispose();
}

#[test]
fn xor_nodes_round_trip_and_apply_mask_per_data_node() {
    let mut bm = open();
    let plain = [0x10, 0x20, 0x30, 0x40, 0x50, 0x60];
    let mut stored = plain;
    for (index, byte) in stored.iter_mut().enumerate() {
        *byte ^= XOR_MASK_BYTES[index];
    }
    let id = create_raw(&mut bm, &data_node(6, true, &stored));
    let mut chained = ChainedBuffer::open(&mut bm, id).expect("open xor node");
    assert_eq!(chained.get(&mut bm, 0, 6).expect("decoded get"), plain);

    chained.put_byte(&mut bm, 1, 0xab).expect("xor put byte");
    let raw = bm.get_buffer(id).expect("get xor node");
    assert_eq!(
        raw[DATA_BASE_OFFSET_NONINDEXED as usize + 1],
        0xab ^ XOR_MASK_BYTES[1]
    );
    bm.release_buffer(id, &raw, false, false)
        .expect("release xor node");
    assert_eq!(
        ChainedBuffer::open(&mut bm, id)
            .expect("reopen xor node")
            .get(&mut bm, 0, 6)
            .expect("reopen get"),
        [0x10, 0xab, 0x30, 0x40, 0x50, 0x60]
    );
    bm.dispose();
}

#[test]
fn existing_index_chain_reads_and_writes_across_data_nodes() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 2 + 1;
    let data_ids = [
        create_raw(&mut bm, &data_node(size, true, &[])),
        create_raw(&mut bm, &data_node(size, true, &[])),
        create_raw(&mut bm, &data_node(size, true, &[])),
    ];
    let mut index = vec![0u8; INDEX_BASE_OFFSET as usize + 3 * 4];
    index[0] = NODE_TYPE_INDEX;
    write_i32(
        &mut index,
        DATA_LENGTH_OFFSET as usize,
        encode_data_length(size, true),
    )
    .expect("index length");
    write_i32(&mut index, NEXT_INDEX_ID_OFFSET as usize, -1).expect("index next");
    for (slot, id) in data_ids.into_iter().enumerate() {
        write_i32(&mut index, INDEX_BASE_OFFSET as usize + slot * 4, id).expect("index data id");
    }
    let index_id = create_raw(&mut bm, &index);
    let mut chained = ChainedBuffer::open(&mut bm, index_id).expect("open indexed chain");

    let payload = vec![0x5a; size as usize];
    chained
        .put(&mut bm, 0, &payload)
        .expect("put indexed payload");
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("get indexed payload"),
        payload
    );
    assert_eq!(
        chained.get_byte(&mut bm, data_space).expect("second node"),
        0x5a
    );
    assert_eq!(
        chained.get_byte(&mut bm, size - 1).expect("third node"),
        0x5a
    );

    let second = bm.get_buffer(data_ids[1]).expect("get second node");
    assert_eq!(
        second[DATA_BASE_OFFSET_INDEXED as usize],
        0x5a ^ XOR_MASK_BYTES[0],
        "mask restarts at each data node"
    );
    bm.release_buffer(data_ids[1], &second, false, false)
        .expect("release second node");
    bm.dispose();
}

#[test]
fn create_switches_to_indexed_layout_immediately_above_single_node_capacity() {
    let mut bm = open();
    let single_space = bm.buffer_size() - DATA_BASE_OFFSET_NONINDEXED as i32;
    let mut single = ChainedBuffer::new(single_space, &mut bm).expect("new full single node");
    assert_eq!(single.buffer_count(), 1);
    assert_eq!(bm.allocated_count(), 1);
    let raw = bm.get_buffer(single.get_id()).expect("get single node");
    assert_eq!(raw[0], NODE_TYPE_DATA);
    bm.release_buffer(single.get_id(), &raw, false, false)
        .expect("release single node");
    single.delete(&mut bm).expect("delete single node");

    let mut indexed = ChainedBuffer::new(single_space + 1, &mut bm).expect("new indexed node");
    assert_eq!(indexed.buffer_count(), 2, "one index and one data slot");
    assert_eq!(bm.allocated_count(), 1, "only the index is allocated");
    let raw = bm.get_buffer(indexed.get_id()).expect("get index node");
    assert_eq!(raw[0], NODE_TYPE_INDEX);
    assert_eq!(
        read_i32(&raw, INDEX_BASE_OFFSET).expect("first data id"),
        -1
    );
    bm.release_buffer(indexed.get_id(), &raw, false, false)
        .expect("release index node");
    indexed.delete(&mut bm).expect("delete indexed node");
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn create_builds_eager_index_chain_and_allocates_data_nodes_lazily() {
    let mut bm = open();
    let buffer_size = bm.buffer_size() as usize;
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (buffer_size - INDEX_BASE_OFFSET) / 4;
    let size = data_space * indexes_per_buffer as i32 + 1;
    let mut chained = ChainedBuffer::create(size, &mut bm).expect("create large chained buffer");

    assert_eq!(chained.buffer_count(), indexes_per_buffer as i32 + 3);
    assert_eq!(bm.allocated_count(), 2, "only index nodes are eager");
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("zero get"),
        vec![0; size as usize]
    );
    assert_eq!(
        bm.allocated_count(),
        2,
        "reads must not allocate data nodes"
    );

    let first = bm.get_buffer(chained.get_id()).expect("get first index");
    assert_eq!(first[0], NODE_TYPE_INDEX);
    assert_eq!(read_i32(&first, DATA_LENGTH_OFFSET).expect("size"), size);
    let next_id = read_i32(&first, NEXT_INDEX_ID_OFFSET).expect("next index");
    assert!(next_id >= 0);
    for slot in 0..indexes_per_buffer {
        assert_eq!(
            read_i32(&first, INDEX_BASE_OFFSET + slot * 4).expect("data id"),
            -1
        );
    }
    bm.release_buffer(chained.get_id(), &first, false, false)
        .expect("release first index");
    let second = bm.get_buffer(next_id).expect("get second index");
    assert_eq!(second[0], NODE_TYPE_INDEX);
    assert_eq!(
        read_i32(&second, DATA_LENGTH_OFFSET).expect("unused length"),
        -1
    );
    assert_eq!(
        read_i32(&second, NEXT_INDEX_ID_OFFSET).expect("last next"),
        -1
    );
    assert_eq!(
        read_i32(&second, INDEX_BASE_OFFSET).expect("last data id"),
        -1
    );
    bm.release_buffer(next_id, &second, false, false)
        .expect("release second index");

    chained
        .put_byte(&mut bm, size - 1, 0x5a)
        .expect("allocate final data node");
    assert_eq!(bm.allocated_count(), 3);
    assert_eq!(chained.buffer_count(), indexes_per_buffer as i32 + 3);
    let mut expected = vec![0; size as usize];
    expected[size as usize - 1] = 0x5a;
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("get after put"),
        expected
    );

    let mut reopened = ChainedBuffer::open(&mut bm, chained.get_id()).expect("reopen large chain");
    assert_eq!(
        reopened.get(&mut bm, 0, size).expect("reopened get"),
        expected
    );
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn put_allocates_each_lazy_data_node_crossed_by_the_write() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 2 + 1;
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new large chain");
    assert_eq!(bm.allocated_count(), 1);

    chained
        .put(&mut bm, data_space - 2, &[1, 2, 3, 4, 5])
        .expect("write across lazy nodes");
    assert_eq!(bm.allocated_count(), 3);
    let mut expected = vec![0; size as usize];
    expected[data_space as usize - 2..data_space as usize + 3].copy_from_slice(&[1, 2, 3, 4, 5]);
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("get crossed nodes"),
        expected
    );
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn lazy_xor_nodes_are_zero_filled_and_reset_the_mask_per_node() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 2 + 1;
    let index = index_node(bm.buffer_size() as usize, size, true, -1, &[-1, -1, -1]);
    let index_id = create_raw(&mut bm, &index);
    let mut chained = ChainedBuffer::open(&mut bm, index_id).expect("open xor chain");
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("unallocated xor read"),
        vec![0; size as usize]
    );

    let offset = data_space + 130;
    chained
        .put_byte(&mut bm, offset, 0xab)
        .expect("lazy xor write");
    assert_eq!(bm.allocated_count(), 2);
    let mut expected = vec![0; size as usize];
    expected[offset as usize] = 0xab;
    assert_eq!(
        chained.get(&mut bm, 0, size).expect("decoded xor read"),
        expected
    );

    let index = bm.get_buffer(index_id).expect("get xor index");
    let data_id = read_i32(&index, INDEX_BASE_OFFSET + 4).expect("second data id");
    assert!(data_id >= 0);
    bm.release_buffer(index_id, &index, false, false)
        .expect("release xor index");
    let raw = bm.get_buffer(data_id).expect("get lazy xor data node");
    assert_eq!(raw[0], NODE_TYPE_DATA);
    for (index, &stored) in raw[DATA_BASE_OFFSET_INDEXED..].iter().enumerate() {
        let plain = if index == 130 { 0xab } else { 0 };
        assert_eq!(stored, plain ^ XOR_MASK_BYTES[index % XOR_MASK_BYTES.len()]);
    }
    bm.release_buffer(data_id, &raw, false, false)
        .expect("release lazy xor data node");
    bm.dispose();
}

#[test]
fn delete_releases_all_data_and_index_buffers_and_invalidates_the_chain() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space + 1;
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new chain");
    chained
        .put(&mut bm, 0, &[1, 2, 3])
        .expect("allocate data nodes");
    assert_eq!(bm.allocated_count(), 2);

    chained.delete(&mut bm).expect("delete chain");
    assert_eq!(bm.allocated_count(), 0);
    assert_eq!(bm.free_count(), 2);
    assert_eq!(bm.lock_count(), 0);
    assert_eq!(chained.get_id(), -1);
    assert_eq!(chained.length(), 0);
    assert_eq!(chained.buffer_count(), 0);
    assert!(chained.get(&mut bm, 0, 1).is_err());
    assert!(chained.put(&mut bm, 0, &[1]).is_err());
    assert_eq!(
        chained.delete(&mut bm).expect_err("second delete").kind(),
        BmErrorKind::IllegalState
    );

    let mut single = ChainedBuffer::new(4, &mut bm).expect("new single node");
    single.delete(&mut bm).expect("delete single node");
    assert_eq!(bm.allocated_count(), 0);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn delete_releases_every_index_node_and_reused_buffers_are_zero_initialized() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (bm.buffer_size() as usize - INDEX_BASE_OFFSET) / 4;
    let size = data_space * indexes_per_buffer as i32 + 1;
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new multi-index chain");
    chained
        .put(&mut bm, 0, &[0xaa; 3])
        .expect("allocate first data node");
    chained
        .put_byte(&mut bm, size - 1, 0xbb)
        .expect("allocate last data node");
    assert_eq!(bm.allocated_count(), 4);

    chained.delete(&mut bm).expect("delete multi-index chain");
    assert_eq!(bm.allocated_count(), 0);
    assert_eq!(bm.free_count(), 4);
    assert_eq!(bm.lock_count(), 0);

    let mut reused = ChainedBuffer::new(size, &mut bm).expect("reuse freed index nodes");
    assert_eq!(bm.allocated_count(), 2);
    assert_eq!(
        reused
            .get(&mut bm, 0, size)
            .expect("reused chain starts zeroed"),
        vec![0; size as usize]
    );
    reused
        .put_byte(&mut bm, 0, 0xcc)
        .expect("write reused data node");
    assert_eq!(reused.get_byte(&mut bm, 0).expect("read reused data"), 0xcc);
    assert_eq!(reused.get_byte(&mut bm, 1).expect("read reused zero"), 0);
    reused.delete(&mut bm).expect("delete reused chain");
    assert_eq!(bm.allocated_count(), 0);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn delete_uses_buffer_manager_undo_and_redo_semantics() {
    let mut bm = open();
    let mut chained = ChainedBuffer::new(4, &mut bm).expect("new chain");
    let id = chained.get_id();
    bm.checkpoint().expect("checkpoint before delete");
    chained.delete(&mut bm).expect("delete chain");
    assert_eq!(bm.allocated_count(), 0);

    assert!(bm.undo(true).expect("undo delete"));
    assert_eq!(bm.allocated_count(), 1);
    let restored = ChainedBuffer::open(&mut bm, id).expect("open restored chain");
    assert_eq!(restored.length(), 4);
    assert!(bm.redo().expect("redo delete"));
    assert_eq!(bm.allocated_count(), 0);
    bm.dispose();
}

#[test]
fn failed_index_release_does_not_double_release_the_current_buffer() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (bm.buffer_size() as usize - INDEX_BASE_OFFSET) / 4;
    let size = data_space * indexes_per_buffer as i32 + 1;
    bm.fail_next_dirty_release_after_io();

    let error = ChainedBuffer::new(size, &mut bm).expect_err("injected index release failure");
    assert_eq!(error.kind(), BmErrorKind::Closed, "{error:?}");
    assert_eq!(
        bm.allocated_count(),
        1,
        "only the index node flushed before the injected failure remains"
    );
    assert_eq!(bm.free_count(), 1, "unpersisted next index must be freed");
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn failed_next_index_allocation_preserves_the_error_and_cleans_up_with_one_cache_slot() {
    let mut bm = Bm::open(None, 64 * 1024, 64 * 1024, 1).expect("open one-slot buffer manager");
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (bm.buffer_size() as usize - INDEX_BASE_OFFSET) / 4;
    let size = data_space * indexes_per_buffer as i32 + 1;

    let error = ChainedBuffer::new(size, &mut bm).expect_err("second index exceeds one-slot cache");
    assert_eq!(error.kind(), BmErrorKind::Io, "{error:?}");
    assert_eq!(error.message(), "Out of cache buffer space");
    assert_eq!(bm.lock_count(), 0);
    assert!(!bm.is_corrupted());

    let mut chained = ChainedBuffer::new(4, &mut bm).expect("reuse manager after failed create");
    chained
        .put_byte(&mut bm, 0, 0x5a)
        .expect("write after failed create");
    assert_eq!(
        chained
            .get_byte(&mut bm, 0)
            .expect("read after failed create"),
        0x5a
    );
    assert_eq!(bm.lock_count(), 0);
    assert!(!bm.is_corrupted());
    bm.dispose();
}

#[test]
fn open_with_cancel_cancels_inside_multi_index_chain_and_releases_pin() {
    let mut bm = open();
    let buffer_size = bm.buffer_size() as usize;
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (buffer_size - INDEX_BASE_OFFSET) / 4;
    let size = data_space * (indexes_per_buffer as i32 + 1) + 1;

    // The successor is a data node, so opening without cancellation fails while
    // that successor is pinned. Cancellation at the second index-buffer check
    // must take precedence over the corruption error.
    let second_id = create_raw(&mut bm, &data_node(1, false, &[]));
    let first_id = create_raw(
        &mut bm,
        &index_node(
            buffer_size,
            size,
            false,
            second_id,
            &vec![-1; indexes_per_buffer],
        ),
    );
    let checks = std::cell::Cell::new(0);
    let error = ChainedBuffer::open_with_cancel(&mut bm, first_id, &|| {
        checks.set(checks.get() + 1);
        checks.get() == 3
    })
    .expect_err("cancellation inside the index chain");
    assert_eq!(error.kind(), BmErrorKind::Cancelled, "{error:?}");
    assert_eq!(checks.get(), 3);
    assert_eq!(bm.lock_count(), 0);
    assert!(!bm.is_corrupted());

    // The existing non-cancellable entry point still reports the corruption.
    let error = ChainedBuffer::open(&mut bm, first_id).expect_err("corrupt successor");
    assert_eq!(error.kind(), BmErrorKind::Io, "{error:?}");
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn open_rejects_corrupt_lengths_index_links_and_data_ids() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;

    for bytes in [
        data_node(0, false, &[]),
        data_node(data_space + 1, false, &[]),
        index_node(bm.buffer_size() as usize, 0, false, -1, &[]),
        index_node(bm.buffer_size() as usize, data_space + 1, false, -1, &[-2]),
    ] {
        let id = create_raw(&mut bm, &bytes);
        assert!(ChainedBuffer::open(&mut bm, id).is_err());
        assert_eq!(bm.lock_count(), 0);
        bm.delete_buffer(id).expect("delete corrupt node");
    }

    let indexes_per_buffer = (bm.buffer_size() as usize - INDEX_BASE_OFFSET) / 4;
    let index_count = indexes_per_buffer + 2;
    let size = data_space * (index_count as i32 - 1) + 1;
    let buffer_size = bm.buffer_size() as usize;
    let first_id = create_raw(
        &mut bm,
        &index_node(buffer_size, size, false, -1, &vec![-1; indexes_per_buffer]),
    );
    assert!(
        ChainedBuffer::open(&mut bm, first_id).is_err(),
        "missing next index"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.delete_buffer(first_id)
        .expect("delete missing-next index");

    let second_id = create_raw(&mut bm, &index_node(buffer_size, 0, false, -1, &[-1]));
    let first_id = create_raw(
        &mut bm,
        &index_node(
            buffer_size,
            size,
            false,
            second_id,
            &vec![-1; indexes_per_buffer],
        ),
    );
    assert!(
        ChainedBuffer::open(&mut bm, first_id).is_err(),
        "invalid later index length"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn open_rejects_cyclic_links_duplicate_data_ids_and_non_index_successors() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let indexes_per_buffer = (bm.buffer_size() as usize - INDEX_BASE_OFFSET) / 4;
    let buffer_size = bm.buffer_size() as usize;
    let multi_index_size = data_space * (indexes_per_buffer as i32 + 1) + 1;
    let cycle_id = create_raw(
        &mut bm,
        &index_node(
            buffer_size,
            multi_index_size,
            false,
            -1,
            &vec![-1; indexes_per_buffer],
        ),
    );
    let mut cycle = bm.get_buffer(cycle_id).expect("get cycle index");
    write_i32(&mut cycle, NEXT_INDEX_ID_OFFSET, cycle_id).expect("write cycle link");
    bm.release_buffer(cycle_id, &cycle, true, false)
        .expect("release cycle index");
    assert!(
        ChainedBuffer::open(&mut bm, cycle_id).is_err(),
        "index cycle"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.delete_buffer(cycle_id).expect("delete cycle index");

    let data_id = create_raw(&mut bm, &data_node(1, false, &[]));
    let duplicate_id = create_raw(
        &mut bm,
        &index_node(buffer_size, data_space + 1, false, -1, &[data_id, data_id]),
    );
    assert!(
        ChainedBuffer::open(&mut bm, duplicate_id).is_err(),
        "duplicate data id"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.delete_buffer(duplicate_id)
        .expect("delete duplicate index");
    bm.delete_buffer(data_id)
        .expect("delete duplicate data node");

    let alias_id = create_raw(
        &mut bm,
        &index_node(buffer_size, data_space + 1, false, -1, &[0, -1]),
    );
    let mut alias = bm.get_buffer(alias_id).expect("get aliased index");
    write_i32(&mut alias, INDEX_BASE_OFFSET, alias_id).expect("write aliased data id");
    bm.release_buffer(alias_id, &alias, true, false)
        .expect("release aliased index");
    assert!(
        ChainedBuffer::open(&mut bm, alias_id).is_err(),
        "data id aliases an index buffer"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.delete_buffer(alias_id).expect("delete aliased index");

    let successor_id = create_raw(&mut bm, &data_node(1, false, &[]));
    let wrong_successor_id = create_raw(
        &mut bm,
        &index_node(
            buffer_size,
            multi_index_size,
            false,
            successor_id,
            &vec![-1; indexes_per_buffer],
        ),
    );
    assert!(
        ChainedBuffer::open(&mut bm, wrong_successor_id).is_err(),
        "data node in index chain"
    );
    assert_eq!(bm.lock_count(), 0);
    bm.delete_buffer(wrong_successor_id)
        .expect("delete wrong-successor index");
    bm.delete_buffer(successor_id)
        .expect("delete data successor");
    bm.dispose();
}

#[test]
fn open_rejects_out_of_range_data_ids() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let buffer_size = bm.buffer_size() as usize;
    let index_id = create_raw(
        &mut bm,
        &index_node(buffer_size, data_space + 1, false, -1, &[i32::MAX, -1]),
    );

    let error = ChainedBuffer::open(&mut bm, index_id).expect_err("out-of-range data id");
    assert_eq!(error.message(), "Invalid Buffer");
    assert_eq!(bm.lock_count(), 0);
    assert!(!bm.is_corrupted());
    bm.dispose();
}

#[test]
fn open_treats_freed_data_id_as_unallocated() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let buffer_size = bm.buffer_size() as usize;
    let index_id = create_raw(
        &mut bm,
        &index_node(buffer_size, data_space + 1, false, -1, &[1, -1]),
    );
    let data_id = create_raw(&mut bm, &data_node(1, false, &[]));
    assert_eq!(data_id, 1);
    bm.delete_buffer(data_id)
        .expect("free referenced data node");

    // The Java engine keeps a released id in a slot it no longer uses (ChainedBuffer.grow only
    // writes the slots it allocates) and reads zeros from it, so the chain must open with that
    // slot unallocated instead of being reported as corrupt.
    let mut chained =
        ChainedBuffer::open(&mut bm, index_id).expect("freed slot is unallocated, not corrupt");
    assert_eq!(chained.data_buffer_id_table, vec![-1, -1]);
    assert_eq!(chained.size, data_space + 1);
    assert_eq!(chained.get(&mut bm, 0, 8).expect("read"), vec![0; 8]);
    // `get_into` writes into the caller's memory, so an unallocated node has to be overwritten
    // with zeros instead of being skipped: whatever the caller had there is not the chain.
    let mut into = vec![0xAAu8; 8];
    chained.get_into(&mut bm, 0, &mut into).expect("read into");
    assert_eq!(into, vec![0; 8]);
    assert_eq!(bm.lock_count(), 0);

    // The first write to that slot allocates a node and records it in the index node.
    chained
        .put(&mut bm, 2, &[0x10, 0x20, 0x30])
        .expect("write allocates the node");
    let allocated = chained.data_buffer_id_table[0];
    assert!(allocated >= 0, "slot 0 holds an allocated node");
    assert_eq!(chained.get_byte(&mut bm, 3).expect("read back"), 0x20);
    let raw = bm.get_buffer(index_id).expect("index node");
    assert_eq!(
        read_i32(&raw, INDEX_BASE_OFFSET as usize).expect("slot 0"),
        allocated
    );
    bm.release_buffer(index_id, &raw, false, false)
        .expect("release index node");
    assert!(!bm.is_corrupted());
    bm.dispose();
}

#[test]
fn open_rejects_invalid_node_and_releases_the_buffer() {
    let mut bm = open();
    let id = create_raw(&mut bm, &[7, 0, 0, 0, 1]);
    let err = ChainedBuffer::open(&mut bm, id).expect_err("invalid node");
    assert_eq!(err.kind(), BmErrorKind::Io);
    assert_eq!(err.message(), "Invalid Buffer");
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn new_rejects_zero_and_negative_sizes_without_allocating_buffers() {
    let mut bm = open();
    let err = ChainedBuffer::new(0, &mut bm).expect_err("zero size");
    assert_eq!(err.kind(), BmErrorKind::IllegalArg);
    assert_eq!(err.message(), "Zero length buffer not permitted");

    let err = ChainedBuffer::new(-1, &mut bm).expect_err("negative size");
    assert_eq!(err.kind(), BmErrorKind::IllegalArg);
    assert_eq!(bm.allocated_count(), 0);
    bm.dispose();
}

/* -------------------- C1 M2 structural operations -------------------- */

fn pattern_bytes(len: usize, modulo: u32) -> Vec<u8> {
    (0..len as u32).map(|i| (i % modulo) as u8).collect()
}

#[test]
fn set_size_grows_a_single_node_into_an_indexed_chain() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let payload = pattern_bytes(200, 251);
    let mut chained = ChainedBuffer::new(200, &mut bm).expect("new single node");
    chained.put(&mut bm, 0, &payload).expect("fill");

    let new_size = data_space * 2 + 7;
    chained.set_size(&mut bm, new_size, true).expect("grow");

    assert_eq!(chained.length(), new_size);
    let shape = chained.shape();
    assert_eq!(shape.size, new_size);
    assert_eq!(shape.data_space, data_space);
    assert_eq!(shape.data_base_offset, DATA_BASE_OFFSET_INDEXED as i32);
    assert_eq!(shape.data_count, 3);
    assert_eq!(shape.index_count, 1);
    assert_eq!(
        chained.get(&mut bm, 0, 200).expect("preserved bytes"),
        payload
    );
    let tail = chained
        .get(&mut bm, 200, new_size - 200)
        .expect("zero filled tail");
    assert!(tail.iter().all(|byte| *byte == 0), "grown area reads zero");
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn set_size_shrinks_an_indexed_chain_back_to_a_single_node() {
    let mut bm = open();
    let single_space = bm.buffer_size() - DATA_BASE_OFFSET_NONINDEXED as i32;
    let size = single_space * 2 + 3;
    let payload = pattern_bytes(size as usize, 253);
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new indexed chain");
    chained.put(&mut bm, 0, &payload).expect("fill");
    let first_id = chained.get_id();
    let data_ids = chained.data_table().to_vec();

    chained.set_size(&mut bm, 300, true).expect("shrink");

    assert_eq!(chained.length(), 300);
    assert_eq!(chained.buffer_count(), 1, "back to a single node");
    assert_eq!(chained.shape().index_count, 0);
    assert_eq!(chained.get_id(), first_id);
    assert_eq!(
        chained.get(&mut bm, 0, 300).expect("preserved prefix"),
        &payload[..300]
    );
    let err = chained.get(&mut bm, 300, 1).expect_err("past the new end");
    assert_eq!(err.message(), "ChainedBuffer offset out of bounds");
    for id in data_ids {
        assert!(!bm.is_allocated(id), "tail node {} must be freed", id);
    }
    assert_eq!(bm.allocated_count(), 1);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn set_size_shrinks_an_indexed_chain_by_freeing_whole_tail_nodes() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 3 + 5;
    let payload = pattern_bytes(size as usize, 241);
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new indexed chain");
    chained.put(&mut bm, 0, &payload).expect("fill");
    let data_ids = chained.data_table().to_vec();
    assert_eq!(data_ids.len(), 4);

    let new_size = data_space * 2 + 1;
    chained.set_size(&mut bm, new_size, true).expect("shrink");

    assert_eq!(chained.length(), new_size);
    assert_eq!(chained.shape().data_count, 3);
    assert_eq!(chained.shape().index_count, 1);
    assert_eq!(
        chained.get(&mut bm, 0, new_size).expect("preserved prefix"),
        &payload[..new_size as usize]
    );
    assert!(!bm.is_allocated(data_ids[3]), "the tail node is freed");
    assert!(bm.is_allocated(data_ids[0]));
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn split_copies_the_tail_into_a_new_chain_and_shrinks_the_source() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 3 + 11;
    let payload = pattern_bytes(size as usize, 239);
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new indexed chain");
    chained.put(&mut bm, 0, &payload).expect("fill");

    let offset = data_space + 17; // inside the second node
    let mut tail = chained.split(&mut bm, offset).expect("split");

    assert_eq!(chained.length(), offset);
    assert_eq!(tail.length(), size - offset);
    assert_eq!(
        chained.get(&mut bm, 0, offset).expect("source prefix"),
        &payload[..offset as usize]
    );
    assert_eq!(
        tail.get(&mut bm, 0, size - offset).expect("tail content"),
        &payload[offset as usize..]
    );
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn split_at_a_node_boundary_frees_the_node_it_leaves_behind() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 3 + 11;
    let payload = pattern_bytes(size as usize, 233);
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new indexed chain");
    chained.put(&mut bm, 0, &payload).expect("fill");
    let data_ids = chained.data_table().to_vec();

    let offset = data_space * 2; // node 2 lies entirely behind the split point
    let mut tail = chained.split(&mut bm, offset).expect("split");

    assert_eq!(chained.length(), offset);
    assert_eq!(
        chained.get(&mut bm, 0, offset).expect("source content"),
        &payload[..offset as usize]
    );
    assert_eq!(
        tail.get(&mut bm, 0, size - offset).expect("tail content"),
        &payload[offset as usize..]
    );
    // The node is freed and the slot is cleared; the buffer id itself may be
    // reused by the tail chain, because a freed id goes back on the free index
    // list (this is exactly why Java leaves stale ids in the index slots).
    assert_eq!(chained.shape().data_count, 2);
    assert_eq!(chained.data_table().len(), 2);
    assert!(!chained.data_table().contains(&data_ids[2]));
    assert!(!chained.data_table().contains(&data_ids[3]));
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn split_an_obfuscated_chain_keeps_the_mask() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 2 + 3;
    let payload = pattern_bytes(size as usize, 229);
    let mut chained = ChainedBuffer::create_with_xor(size, &mut bm, true).expect("new xor chain");
    chained.put(&mut bm, 0, &payload).expect("fill");

    let offset = data_space + 5;
    let mut tail = chained.split(&mut bm, offset).expect("split");

    assert_eq!(
        tail.get(&mut bm, 0, size - offset).expect("tail content"),
        &payload[offset as usize..]
    );
    assert_eq!(
        chained.get(&mut bm, 0, offset).expect("source content"),
        &payload[..offset as usize]
    );
    assert!(chained.shape().index_count >= 1);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn append_moves_a_second_chain_onto_the_first_and_invalidates_it() {
    let mut bm = open();
    let head_payload = pattern_bytes(120, 211);
    let tail_payload = pattern_bytes(300, 197);
    let mut head = ChainedBuffer::new(120, &mut bm).expect("head chain");
    let mut tail = ChainedBuffer::new(300, &mut bm).expect("tail chain");
    head.put(&mut bm, 0, &head_payload).expect("fill head");
    tail.put(&mut bm, 0, &tail_payload).expect("fill tail");
    let tail_ids = tail.data_table().to_vec();
    let tail_first = tail.get_id();

    head.append(&mut bm, &mut tail).expect("append");

    assert_eq!(head.length(), 420);
    let combined = head.get(&mut bm, 0, 420).expect("combined content");
    assert_eq!(&combined[..120], &head_payload[..]);
    assert_eq!(&combined[120..], &tail_payload[..]);

    assert_eq!(tail.length(), 0);
    assert_eq!(tail.get_id(), -1);
    assert!(tail.data_table().is_empty());
    assert!(tail.index_table().is_empty());
    for id in tail_ids.into_iter().filter(|id| *id >= 0) {
        assert!(!bm.is_allocated(id), "source node {} must be freed", id);
    }
    assert!(!bm.is_allocated(tail_first));
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn append_into_an_indexed_chain_extends_both_tables() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let head_size = data_space * 2 + 4;
    let head_payload = pattern_bytes(head_size as usize, 191);
    let tail_payload = pattern_bytes(data_space as usize, 181);
    let mut head = ChainedBuffer::new(head_size, &mut bm).expect("head chain");
    let mut tail = ChainedBuffer::new(data_space, &mut bm).expect("tail chain");
    head.put(&mut bm, 0, &head_payload).expect("fill head");
    tail.put(&mut bm, 0, &tail_payload).expect("fill tail");

    head.append(&mut bm, &mut tail).expect("append");

    let total = head_size + data_space;
    assert_eq!(head.length(), total);
    assert_eq!(head.shape().data_count, 4);
    let combined = head.get(&mut bm, 0, total).expect("combined content");
    assert_eq!(&combined[..head_size as usize], &head_payload[..]);
    assert_eq!(&combined[head_size as usize..], &tail_payload[..]);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn a_write_across_an_unallocated_region_allocates_only_what_it_covers() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let size = data_space * 3;
    let mut chained = ChainedBuffer::new(size, &mut bm).expect("new indexed chain");
    assert_eq!(bm.allocated_count(), 1, "only the index node exists");

    // The far write leaves node 1 untouched, so the read of the gap must show
    // zeros and the node must stay unallocated.
    chained
        .put(&mut bm, data_space * 2 + 5, &[9, 8, 7])
        .expect("far write");
    assert_eq!(bm.allocated_count(), 2);
    let got = chained.get(&mut bm, 0, size).expect("read over the gap");
    assert_eq!(
        &got[data_space as usize * 2 + 5..data_space as usize * 2 + 8],
        &[9, 8, 7]
    );
    assert!(got[data_space as usize..data_space as usize * 2]
        .iter()
        .all(|byte| *byte == 0));

    // A run that starts inside node 0 and crosses node 1 allocates it.
    let fill = vec![0x5au8; data_space as usize + 3];
    chained
        .put(&mut bm, data_space - 2, &fill)
        .expect("write across the gap");
    // Nodes 1 (new) and 2 (already there) now exist next to the index page.
    assert_eq!(bm.allocated_count(), 4);
    let got = chained
        .get(&mut bm, data_space - 2, fill.len() as i32)
        .expect("read back");
    assert_eq!(got, fill);
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}

#[test]
fn a_run_that_starts_on_a_node_boundary_allocates_only_the_nodes_it_covers() {
    let mut bm = open();
    let data_space = bm.buffer_size() - DATA_BASE_OFFSET_INDEXED as i32;
    let mut chained = ChainedBuffer::new(data_space * 3, &mut bm).expect("new indexed chain");
    let fill = vec![0x5au8; 5];

    chained
        .put(&mut bm, data_space * 2, &fill)
        .expect("write from a node boundary");

    // The index page plus the single data node for slot 2.
    assert_eq!(bm.allocated_count(), 2);
    assert_eq!(chained.data_table()[2] >= 0, true);
    assert_eq!(chained.data_table()[0], -1);
    assert_eq!(chained.data_table()[1], -1);
    assert_eq!(
        chained.get(&mut bm, data_space * 2, 5).expect("read back"),
        fill
    );
    assert_eq!(bm.lock_count(), 0);
    bm.dispose();
}
