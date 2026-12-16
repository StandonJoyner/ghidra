use super::*;

/// Bind the kernel-side sources used to derive the two mirrors that the Java
/// shell used to push: the V3 sub-block table root, the FileBytes table root,
/// an address-map snapshot and its rank/space-id mapping. Additive C2h export;
/// it changes neither the existing exports nor the ABI version.
///
/// `addr_blob_len == 0` leaves the address map unbound (FileBytes derivation
/// does not need it). `special_ids` is the seven fixed Java space ids in the
/// order VARIABLE, REGISTER, STACK, EXTERNAL, HASH, NO_ADDRESS, EXT_FROM;
/// a negative id means "no such space".
#[no_mangle]
pub extern "C" fn gn_mem_bind_sources(
    bm: u64,
    subs_root: i32,
    file_bytes_root: i32,
    addr_blob: *const u8,
    addr_blob_len: i32,
    space_ids: *const i32,
    space_ids_len: i32,
    special_ids: *const i32,
    special_ids_len: i32,
) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        if subs_root < -1 || file_bytes_root < -1 {
            return illegal_arg("invalid source table root");
        }
        if addr_blob_len < 0 {
            return illegal_arg("negative address map snapshot length");
        }
        let address_map = if addr_blob_len == 0 {
            None
        } else {
            if addr_blob.is_null() {
                return illegal_arg("null address map snapshot");
            }
            // Safety: non-null and `addr_blob_len` readable bytes.
            let blob = unsafe { slice::from_raw_parts(addr_blob, addr_blob_len as usize) };
            match address_map::Store::from_blob(blob) {
                Ok(store) => Some(store),
                Err(reason) => return illegal_arg(&reason),
            }
        };
        let space_ids = match read_i32_args(space_ids, space_ids_len, "space-id") {
            Ok(ids) => ids,
            Err(code) => return code,
        };
        let special = match read_i32_args(special_ids, special_ids_len, "special space-id") {
            Ok(ids) if ids.len() == 7 => ids,
            Ok(_) => return illegal_arg("special space-id array must have 7 entries"),
            Err(code) => return code,
        };
        let mut special_array = [0i32; 7];
        special_array.copy_from_slice(&special);
        let mut registry = stores();
        let store = registry.entry(bm).or_default();
        store.sources = Some(MemSources {
            subs_root,
            file_bytes_root,
            address_map,
            space_ids,
            special_ids: special_array,
        });
        GN_OK
    })
}

/// Shared body of [`gn_mem_attach`] and [`gn_mem_reload`]: validate, take the
/// chains the image needs, then replace the image for `block_id`.
///
/// The image and its chains are prepared **before** the registry is touched, so a
/// refused layout leaves the previous image — if any — in place; that is what
/// makes `reload` safe to call after every structural change. The references for
/// the new image are taken *before* the old ones are released, so a reload that
/// keeps a chain cannot drop it to zero owners in between (the two sets may
/// overlap; each acquire is +1 and each release -1).
pub(crate) fn put_image(bm: u64, block_id: i32, subs: *const GnMemSub, count: i32) -> i32 {
    if let Err(code) = check_handle(bm) {
        return code;
    }
    let image = match decode_image(subs, count) {
        Ok(image) => image,
        Err(code) => return code,
    };
    let spans = image.sub_blocks();
    let used_file_bytes_originals: BTreeSet<i32> = spans
        .iter()
        .filter(|span| matches!(span.kind, SubKind::FileBytes | SubKind::FileBytesLive))
        .map(|span| span.chain_id)
        .collect();
    let has_file_bytes = !used_file_bytes_originals.is_empty();
    let has_mapped = spans
        .iter()
        .any(|span| matches!(span.kind, SubKind::BitMapped | SubKind::ByteMapped));
    let (owned, unavailable_ids) = match open_chains(bm, &image_chain_ids(&image)) {
        Ok(sets) => sets,
        Err(code) => return code,
    };
    let (previous, image_epoch) = {
        let mut registry = stores();
        let store = registry.entry(bm).or_default();
        let previous = store.owned.remove(&block_id).unwrap_or_default();
        store.unavailable.remove(&block_id);
        if !unavailable_ids.is_empty() {
            store.unavailable.insert(block_id, unavailable_ids);
        }
        if !owned.is_empty() {
            store.owned.insert(block_id, owned);
        }
        store.images.insert(block_id, image);
        // The replaced image invalidates any previously pushed projection
        // facts for this block (DA123): Java re-pushes them after a
        // successful attach/reload, and until it does the block is simply
        // absent from `gn_mem_initialized_iter`.
        store.block_addr.remove(&block_id);
        store.span_keys.remove(&block_id);
        // A record set described the *old* layout; it dies with the image (the
        // layered ids it named are in `previous`, released below).
        store.file_bytes_chains.remove(&block_id);
        // C5a: the mapped registration described the old layout too; it dies
        // with the image and the shell re-pushes it (same generation rule).
        store.mapped.remove(&block_id);
        store.next_image_epoch = store.next_image_epoch.wrapping_add(1);
        let image_epoch = store.next_image_epoch;
        store.image_epoch.insert(block_id, image_epoch);
        store.generation = store.generation.wrapping_add(1);
        (previous, image_epoch)
    };
    // Outside the registry lock: `release_chains` takes the manager.
    release_chains(bm, &previous);
    // C2h: with sources bound, derive the FileBytes layer records and mapped
    // sub-block semantics from the persisted V3/FileBytes rows at image commit
    // time. Unbound keeps the pre-C2h behaviour exactly (the old shell pushes
    // are still accepted over the ABI).
    if has_file_bytes || has_mapped {
        derive_committed_image(
            bm,
            block_id,
            image_epoch,
            has_file_bytes,
            has_mapped,
            &used_file_bytes_originals,
        );
    }
    GN_OK
}

/* ------------------------------------------------------------------ *
 * Lifecycle
 * ------------------------------------------------------------------ */

/// Attach (or replace) the sub-block image of `block_id`.
///
/// `subs[0..count]` is the block's complete sub-block list in any order; it is
/// sorted and validated by [`BlockImage::new`], so a hole, an overlap, a
/// non-positive length or a first offset other than 0 is `-2` and changes
/// nothing. Re-attaching a block id that is already attached replaces its image,
/// so the Java side does not have to distinguish "first attach" from "reload".
///
/// It also takes the chains the image names (R14): one owner reference per
/// distinct chain id, `Buffer` and `FileBytes` alike, opening the chain if the
/// manager has no live handle for it. A chain that cannot be opened does not fail
/// the attach; it is recorded as unavailable and a later read that needs it is
/// `-13` (R15).
#[no_mangle]
pub extern "C" fn gn_mem_attach(bm: u64, block_id: i32, subs: *const GnMemSub, count: i32) -> i32 {
    ffi_body!({ put_image(bm, block_id, subs, count) })
}

/// Rebuild the image of `block_id` after a structural change (`split`, `join`,
/// `convert`, `initialize`): same contract as [`gn_mem_attach`], whose whole
/// image it replaces.
///
/// M1 deliberately rebuilds instead of patching the existing image (plan §D3):
/// the pushed layout is the authority, and a full rebuild cannot drift.
#[no_mangle]
pub extern "C" fn gn_mem_reload(bm: u64, block_id: i32, subs: *const GnMemSub, count: i32) -> i32 {
    ffi_body!({ put_image(bm, block_id, subs, count) })
}

/// Drop the image of `block_id` (Java `MemoryBlockDB` disposal).
///
/// Idempotent: detaching a block id that was never attached, or detaching it
/// twice, is a success — the Java object tree is torn down in arbitrary order
/// and a missing image already means "reads fall back". Only an invalid handle
/// is `-1`.
///
/// Also gives back the owner references this block's image took on its chains
/// (R14): a chain the Java side still owns stays open at its own count, and one
/// mem opened itself is closed here, so a detached block leaves no handle behind.
#[no_mangle]
pub extern "C" fn gn_mem_detach(bm: u64, block_id: i32) -> i32 {
    ffi_body!({
        if let Err(code) = check_handle(bm) {
            return code;
        }
        let released = {
            let mut registry = stores();
            match registry.get_mut(&bm) {
                Some(store) => {
                    let had_image = store.images.remove(&block_id).is_some();
                    store.block_addr.remove(&block_id);
                    store.span_keys.remove(&block_id);
                    store.file_bytes_chains.remove(&block_id);
                    store.mapped.remove(&block_id);
                    store.image_epoch.remove(&block_id);
                    if had_image {
                        store.generation = store.generation.wrapping_add(1);
                    }
                    store.unavailable.remove(&block_id);
                    store.owned.remove(&block_id).unwrap_or_default()
                }
                None => BTreeSet::new(),
            }
        };
        // Outside the registry lock: `release_chains` takes the manager.
        release_chains(bm, &released);
        GN_OK
    })
}
