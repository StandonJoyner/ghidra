use super::*;

// ---- zero-copy page views -------------------------------------------

#[test]
fn buffer_view_writes_straight_into_the_cache_plane() {
let mut bm = open(10);
let (id, ptr, len) = bm.create_buffer_view().expect("create view");
assert_eq!(len, bm.buffer_size() as usize);
assert_eq!(bm.lock_count(), 1);
// No copy anywhere between the caller and the cache plane: the bytes the
// slice writes are the bytes the manager will later hand back.
unsafe {
    let page = std::slice::from_raw_parts_mut(ptr, len);
    page[0] = 0x5a;
    page[len - 1] = 0xa5;
    page[len / 2] = 0x11;
}
bm.unpin_buffer_view(id, None, true, false)
    .expect("unpin dirty");
assert_eq!(bm.lock_count(), 0);
assert!(bm.allocated_count() >= 1);
bm.checkpoint().expect("checkpoint");

let got = bm.get_buffer(id).expect("get");
assert_eq!(got[0], 0x5a);
assert_eq!(got[got.len() / 2], 0x11);
assert_eq!(got[got.len() - 1], 0xa5);
bm.release_buffer(id, &got, false, false)
    .expect("clean release");
}

#[test]
fn materialised_view_copies_back_exactly_once() {
let mut bm = open(10);
let (id, ptr, len) = bm.create_buffer_view().expect("create view");
let mut copy = vec![0u8; len];
copy.copy_from_slice(unsafe { std::slice::from_raw_parts(ptr, len) });
copy[0] = 0x77;
copy[len - 1] = 0x88;
bm.unpin_buffer_view(id, Some(&copy), true, false)
    .expect("unpin dirty");
assert_eq!(bm.lock_count(), 0);
bm.checkpoint().expect("checkpoint");

let got = bm.get_buffer(id).expect("get");
assert_eq!(got, copy);
bm.release_buffer(id, &got, false, false)
    .expect("clean release");
}

#[test]
fn pinned_view_keeps_its_plane_out_of_the_writable_cache() {
let mut bm = open(10);
let (id, ptr, len) = bm.create_buffer_view().expect("create view");
// A second allocation must not hand the pinned plane out again while the
// caller still holds the view: the bytes at `ptr` stay ours.
let (other, other_ptr, other_len) = bm.create_buffer_view().expect("second view");
assert_ne!(ptr, other_ptr, "two live views must not share a plane");
unsafe {
    let page = std::slice::from_raw_parts_mut(ptr, len);
    page[0] = 0x42;
    let other_page = std::slice::from_raw_parts_mut(other_ptr, other_len);
    other_page[0] = 0x24;
}
assert_eq!(bm.lock_count(), 2);
bm.unpin_buffer_view(other, None, true, false)
    .expect("unpin other");
bm.unpin_buffer_view(id, None, true, false).expect("unpin");
assert_eq!(bm.lock_count(), 0);
bm.checkpoint().expect("checkpoint");
assert_eq!(bm.get_buffer(id).expect("get id")[0], 0x42);
assert_eq!(bm.get_buffer(other).expect("get other")[0], 0x24);
assert!(bm.checkpoint().is_err() || bm.lock_count() == 2);
bm.unpin_all();
}

#[test]
fn view_of_existing_buffer_matches_the_copied_read() {
let mut bm = open(10);
let (id, mut buf) = bm.create_buffer().expect("create");
buf[0] = 0x01;
buf[5] = 0x06;
bm.release_buffer(id, &buf, true, false).expect("release");
bm.checkpoint().expect("checkpoint");

let copied = bm.get_buffer(id).expect("get copy");
bm.release_buffer(id, &copied, false, false)
    .expect("clean release");

let (ptr, len, empty) = bm.pin_buffer_view(id).expect("pin view");
assert!(!empty);
let seen = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
bm.unpin_buffer_view(id, None, false, false)
    .expect("unpin clean");
assert_eq!(seen, copied);
assert_eq!(bm.lock_count(), 0);
}

#[test]
fn view_of_missing_buffer_is_rejected() {
let mut bm = open(10);
let error = bm.pin_buffer_view(7).unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalArg);
assert_eq!(error.message(), "Buffer index out of range");
assert_eq!(bm.lock_count(), 0);
}

#[test]
fn released_view_is_rejected_before_any_state_change() {
let mut bm = open(10);
let (existing, mut buf) = bm.create_buffer().expect("create");
buf[0] = 0x11;
bm.release_buffer(existing, &buf, true, false)
    .expect("release");
bm.checkpoint().expect("checkpoint");

let (_, view_len, empty) = bm.pin_buffer_view(existing).expect("pin view");
assert_eq!(view_len, bm.buffer_size() as usize);
assert!(!empty);
let (fresh, _, _) = bm.create_buffer_view().expect("create view");
assert_eq!(bm.lock_count(), 2);
let node = bm
    .table_get(existing)
    .and_then(|head| bm.nodes[head].next_version)
    .expect("live node of the pinned page");
assert!(bm.nodes[node].locked);

let page = vec![0xaa; bm.buffer_size() as usize];
for dirty in [true, false] {
    for id in [existing, fresh] {
        // The three release paths a `DataBuffer` can reach: `releaseBuffer`
        // (both dirty flags), `releaseCleanBuffer` and `releaseDirtyBuffer`.
        let error = bm.release_buffer(id, &page, dirty, false).unwrap_err();
        assert_eq!(error.kind(), BmErrorKind::IllegalState);
        assert_eq!(error.message(), "Invalid buffer state");
        let error = bm.release_clean_buffer(id, &page, false).unwrap_err();
        assert_eq!(error.kind(), BmErrorKind::IllegalState);
        assert_eq!(error.message(), "Invalid buffer state");
        let error = bm.release_dirty_buffer(id, &page, false).unwrap_err();
        assert_eq!(error.kind(), BmErrorKind::IllegalState);
        assert_eq!(error.message(), "Invalid buffer state");
        // Refused before any state change: the lock count, the view entry
        // and the node's lock all survive, and the manager stays usable.
        assert_eq!(bm.lock_count(), 2, "id {} dirty {}", id, dirty);
        assert!(bm.views.contains_key(&id), "view {} must survive", id);
        assert!(bm.nodes[node].locked, "node {} must stay locked", node);
        assert!(!bm.is_corrupted(), "a wrong caller is not a damaged ledger");
    }
}

assert_eq!(bm.views.len(), 2);
bm.unpin_buffer_view(fresh, None, true, false)
    .expect("unpin fresh");
bm.unpin_buffer_view(existing, None, false, false)
    .expect("unpin existing");
assert_eq!(bm.lock_count(), 0);
assert!(bm.views.is_empty());
bm.dispose();
}

#[test]
fn dispose_with_a_live_view_is_reported_and_cleared() {
let mut bm = open(10);
let (id, _, _) = bm.create_buffer_view().expect("create view");
let cache_path = bm.cache_file_path().to_path_buf();
assert!(!cache_path.as_os_str().is_empty());

let error = bm.try_dispose().unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), format!("Buffer in use: {}", id));
// The teardown still ran — the cache file is gone and no view can point
// into a released page afterwards — and the manager is torn down once.
assert!(bm.views.is_empty());
assert_eq!(bm.lock_count(), 0);
assert!(bm.is_disposed());
assert!(!cache_path.exists(), "the cache file is released");
assert!(
    !bm.is_corrupted(),
    "an unreturned view is a caller bug, not a damaged ledger"
);
assert!(bm.try_dispose().is_ok(), "dispose stays idempotent");
assert_eq!(bm.lock_count(), 0);
}

#[test]
fn wrong_sized_view_unpin_keeps_the_view_retryable() {
let mut bm = open(10);
let (id, ptr, len) = bm.create_buffer_view().expect("create view");
unsafe {
    std::slice::from_raw_parts_mut(ptr, len)[0] = 0x9c;
}

let short = vec![0u8; len - 1];
let pooled_before = bm.pooled_planes.len();
let error = bm
    .unpin_buffer_view(id, Some(&short), true, false)
    .unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalArg);
assert_eq!(error.message(), "Bad buffer size");
// The refused call moved nothing: the page is still the caller's view, the
// lock count is untouched and the manager is not poisoned, so the caller
// can simply retry — on the same id, in the same view shape.
assert!(!bm.is_corrupted());
assert_eq!(bm.lock_count(), 1);
assert!(bm.views.contains_key(&id));
assert_eq!(
    bm.pooled_planes.len(),
    pooled_before,
    "no plane to the pool"
);

let full = vec![0x9c; len];
bm.unpin_buffer_view(id, Some(&full), true, false)
    .expect("retry with the right shape");
assert_eq!(bm.lock_count(), 0);
assert!(bm.views.is_empty());
bm.checkpoint().expect("checkpoint");
assert_eq!(bm.get_buffer(id).expect("get")[0], 0x9c);
}

#[test]
fn deleting_a_viewed_buffer_is_rejected_before_any_state_change() {
let mut bm = open(10);
let (id, mut buf) = bm.create_buffer().expect("create");
buf[0] = 0x5a;
bm.release_buffer(id, &buf, true, false).expect("release");
bm.checkpoint().expect("checkpoint");

let (_, view_len, empty) = bm.pin_buffer_view(id).expect("pin view");
assert_eq!(view_len, bm.buffer_size() as usize);
assert!(!empty);
let node = bm
    .table_get(id)
    .and_then(|head| bm.nodes[head].next_version)
    .expect("live node of the viewed page");

let error = bm.delete_buffer(id).unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), "Invalid buffer state");
// `deleteBuffer` runs inside the corruption wrapper; the guard sits ahead
// of `get_buffer` and outside that wrapper, so a viewed page is refused
// here instead of failing as `Io("Locked buffer")` and poisoning the
// manager. Nothing moved: lock, view entry and node stay as they were.
assert_eq!(bm.lock_count(), 1);
assert!(bm.views.contains_key(&id));
assert!(bm.nodes[node].locked);
assert!(!bm.is_corrupted());

let page = vec![0x5a; bm.buffer_size() as usize];
bm.unpin_buffer_view(id, Some(&page), true, false)
    .expect("unpin view");
assert_eq!(bm.lock_count(), 0);
// With the view returned the ordinary delete path is unchanged: the page
// is fetched, dropped and its id handed back to the free stack.
bm.delete_buffer(id).expect("delete the returned page");
assert_eq!(bm.lock_count(), 0);
assert_eq!(bm.index_provider.free_indexes(), vec![id]);

// A page locked by a *pin* is not a view, so the guard does not catch it
// and the ordinary path is unchanged: `getBuffer` drops the pin first and
// the delete goes through, without corruption.
let (pinned, buf) = bm.create_buffer().expect("create pinned");
bm.release_buffer(pinned, &buf, true, false)
    .expect("release");
bm.checkpoint().expect("checkpoint");
bm.set_pin_limit(4).expect("pin limit");
assert!(bm.pin_buffer_cached(pinned));
assert_eq!(bm.lock_count(), 1);
bm.delete_buffer(pinned).expect("delete a pinned page");
assert_eq!(bm.lock_count(), 0);
assert_eq!(bm.pinned_count(), 0);
assert!(!bm.is_corrupted());
bm.dispose();
}

#[test]
fn rejected_buffer_view_allocation_does_not_eat_its_index() {
let mut bm = open(10);
let (id, _, _) = bm.create_buffer_view().expect("create view");
// The free list can hand back an id that is still viewed — a recovery map
// may list it (`set_free_index_list`) — and reusing that id is refused, so
// the rejection must not consume the index it looked at.
bm.index_provider.free_index(id);
let count = bm.index_provider.index_count();
let error = bm.create_buffer_view().unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), format!("Buffer in use: {}", id));
assert_eq!(bm.index_provider.index_count(), count);
assert_eq!(bm.index_provider.free_indexes(), vec![id]);

bm.unpin_buffer_view(id, None, true, false)
    .expect("unpin view");
let (reused, _, _) = bm.create_buffer_view().expect("reuse the freed id");
assert_eq!(reused, id);
bm.unpin_buffer_view(reused, None, true, false)
    .expect("unpin reused");
bm.dispose();
}

#[test]
fn view_pin_never_swallows_a_transaction_pin() {
let mut bm = open(10);
bm.set_pin_limit(4).expect("pin limit");
let (id, buf) = bm.create_buffer().expect("create");
bm.release_buffer(id, &buf, true, false).expect("release");
bm.checkpoint().expect("checkpoint");

assert!(bm.pin_buffer_cached(id), "the read path pins the page");
assert_eq!(bm.pinned_count(), 1);
let error = bm.pin_buffer_view(id).unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), format!("Buffer pinned: {}", id));
// The transaction pin is still there — a view must not take the page over
// by dropping somebody else's pin — and no view was handed out.
assert_eq!(bm.pinned_count(), 1);
assert_eq!(bm.lock_count(), 1);
assert!(bm.views.is_empty());
assert!(!bm.is_corrupted());
bm.unpin_all();
assert_eq!(bm.lock_count(), 0);
assert_eq!(bm.pinned_count(), 0);
}

#[test]
fn recycled_pinned_buffer_id_is_reusable_as_a_view() {
let mut bm = open(10);
bm.set_pin_limit(4).expect("pin limit");
let (id, mut buf) = bm.create_buffer().expect("create");
buf[0] = 0x42;
bm.release_buffer(id, &buf, true, false).expect("release");
bm.checkpoint().expect("checkpoint");
assert!(bm.pin_buffer_cached(id), "the read path pins the page");
assert_eq!(bm.pinned_count(), 1);
assert_eq!(bm.lock_count(), 1);

// Replay of the analysis failure: the table engine pinned a btree page
// (`engine.rs` `pin_buffer_cached`), its id went back on the free stack,
// and the next `createBuffer` — what `Table.putRecord` asks for — reused
// it. Refusing that reuse is what Java turned into
// `IOException: Invalid buffer state` inside `ApplyDataArchiveAnalyzer`.
bm.index_provider.free_index(id);
let (reused, ptr, len) = bm.create_buffer_view().expect("reuse a pinned id");
assert_eq!(reused, id);
assert_eq!(len, bm.buffer_size() as usize);
assert_eq!(bm.pinned_count(), 0, "the pin gives way to the reuse");
assert_eq!(bm.lock_count(), 1, "only the new view holds the page");
assert!(bm.views.contains_key(&reused));
assert!(!bm.is_corrupted());
unsafe {
    std::slice::from_raw_parts_mut(ptr, len)[0] = 0x7e;
}
assert_eq!(unsafe { *ptr }, 0x7e, "the view pointer is writable");

bm.unpin_buffer_view(reused, None, true, false)
    .expect("unpin the recycled view");
assert_eq!(bm.lock_count(), 0);
assert!(bm.views.is_empty());
bm.dispose();
}

#[test]
fn recycled_view_id_is_still_refused_while_the_view_is_open() {
let mut bm = open(10);
let (id, _, _) = bm.create_buffer_view().expect("create view");
// The free stack can offer an id that is open as a view (a recovery map
// lists it). Reuse must still be refused — handing out a second owner of
// one plane is the case the check is for — and refusing must not consume
// the index.
bm.index_provider.free_index(id);
let error = bm.create_buffer_view().unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), format!("Buffer in use: {}", id));
assert_eq!(bm.index_provider.free_indexes(), vec![id]);
assert_eq!(bm.views.len(), 1);
assert!(bm.views.contains_key(&id));
assert_eq!(bm.lock_count(), 1);
assert!(!bm.is_corrupted());

bm.unpin_buffer_view(id, None, true, false).expect("unpin");
assert_eq!(bm.lock_count(), 0);
bm.dispose();
}

/// The state behind `IOException: Invalid buffer state` out of
/// `gn_bmgr_create_buffer_view` (`ApplyDataArchiveAnalyzer` ->
/// `CallingConventionDBAdapterV0.getCallingConventionId` ->
/// `FixedKeyNode.<init>`).
///
/// A deleted page puts its id back on the free stack while its node keeps the
/// last plane in the memory cache. Reads of other pages then push that plane
/// out (`getCacheBuffer` unloads it into the disk cache and takes the bytes:
/// BufferMgr.java:631-636), which leaves the node in the *normal* state of a
/// clean page — `buffer == None`, `locked == false`, `diskCacheIndex >= 0`.
/// The next `createBuffer` recycles that id and the view path refused the
/// reuse, although `createBuffer` (JavaBufferMgr.java:1021-1036) and
/// `Bm::create_buffer` both take a plain `getCacheBuffer()` plane in exactly
/// that case.
#[test]
fn recycled_id_whose_plane_was_evicted_is_still_allocatable_as_a_view() {
let mut bm = open(10);
let size = bm.buffer_size() as usize;
let (id, mut plane) = bm.create_buffer().expect("create");
plane[0] = 0x11;
bm.release_buffer(id, &plane, true, true)
    .expect("delete the page");
assert_eq!(bm.index_provider.free_indexes(), vec![id]);
let node = bm
    .table_get(id)
    .and_then(|head| bm.nodes[head].next_version)
    .expect("the deleted page keeps its node");

// Exactly the two steps of the eviction walk in `get_cache_buffer`.
bm.unload_cached_node(node)
    .expect("flush to the disk cache");
let evicted = bm.take_from_cache(node).expect("plane leaves the cache");
bm.return_free_buffer(evicted);
assert!(bm.nodes[node].buffer.is_none());
assert!(!bm.nodes[node].locked);
assert!(bm.nodes[node].disk_cache_index >= 0, "bytes are on disk");
assert_eq!(bm.lock_count(), 0);
assert!(!bm.is_corrupted());

let (reused, ptr, len) = bm
    .create_buffer_view()
    .expect("a plane-less clean node is recyclable, not corrupt");
assert_eq!(reused, id, "the peeked id is the one handed out");
assert_eq!(len, size);
assert_eq!(bm.lock_count(), 1);
assert!(bm.views.contains_key(&reused));
assert_eq!(bm.index_provider.free_indexes(), Vec::<i32>::new());
assert!(!bm.is_corrupted());
unsafe {
    std::slice::from_raw_parts_mut(ptr, len)[0] = 0x3c;
}

// The recycled page becomes an ordinary dirty page: the new plane is the
// page, and the stale image of the deleted page (`disk_cache_index` is
// not cleared by the recycle — Java `removeFromCache` does not clear
// `diskCacheIndex` either) must not come back through `loadCachedNode`.
bm.unpin_buffer_view(reused, None, true, false)
    .expect("unpin the recycled view");
assert_eq!(bm.lock_count(), 0);
assert!(bm.views.is_empty());
let stale = bm.nodes[node].disk_cache_index;
assert!(stale >= 0, "the deleted page image is still on disk");
bm.unload_cached_node(node)
    .expect("the dirty recycle overwrites that image");
let pushed_out = bm.take_from_cache(node).expect("evict again");
bm.return_free_buffer(pushed_out);
assert!(bm.nodes[node].buffer.is_none());
let reloaded = bm.get_buffer(reused).expect("reload from the disk cache");
assert_eq!(
    reloaded[0], 0x3c,
    "the recycled bytes, not the deleted page"
);
assert_eq!(reloaded.len(), size);
bm.release_buffer(reused, &reloaded, false, false)
    .expect("clean release");
assert_eq!(bm.lock_count(), 0);
bm.dispose();
}

/// The other half of the guard in `create_buffer_view` is real and stays: a
/// page whose plane is still handed out (locked) must not get a second owner.
/// Here the id was freed twice — the page is out with a caller while its id
/// sits on the free stack — and handing it to a view would give one node two
/// owners, whose release would then trip `views.contains_key` in
/// `release_clean_buffer`/`release_dirty_buffer` and poison the manager.
#[test]
fn recycled_id_whose_page_is_still_locked_is_refused_as_a_view() {
let mut bm = open(10);
let (id, plane) = bm.create_buffer().expect("create");
bm.release_buffer(id, &plane, true, false)
    .expect("release the page dirty");
// A second write path takes the page out (which locks the node) and the
// id goes back on the free stack underneath it — the state a leaked or
// double-freed index leaves behind.
let held = bm.get_buffer(id).expect("take the page out");
bm.index_provider.free_index(id);

let error = bm.create_buffer_view().unwrap_err();
assert_eq!(error.kind(), BmErrorKind::IllegalState);
assert_eq!(error.message(), "Invalid buffer state");
// Refused before any state change: the index is not consumed, the page
// is still locked and no view exists.
assert_eq!(bm.index_provider.free_indexes(), vec![id]);
assert_eq!(bm.lock_count(), 1);
assert!(bm.views.is_empty());
assert!(!bm.is_corrupted());

bm.release_buffer(id, &held, false, false)
    .expect("release the page");
assert_eq!(bm.lock_count(), 0);
bm.dispose();
}
