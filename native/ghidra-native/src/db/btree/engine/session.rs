use super::*;

/* ==================== L1′ prototype sessions ==================== */
// Same operations as the `*_key`/`*_body` functions above, resolved through a
// session token instead of the table handle registry. Behaviour, error codes
// and buffer-manager validation are identical; only the registry lookup (and
// its mutex) is skipped.

pub(crate) fn session_get_body(session: u64, key: i64) -> Result<Option<Vec<u8>>, i32> {
    with_session_mut(session, |engine| lookup_body(engine, key))
}

pub(crate) fn session_put_body(session: u64, key: i64, body: &[u8]) -> Result<(i32, bool), i32> {
    session_put_body_observed(session, key, body, &mut |_| Ok(()))
}

pub(crate) fn session_put_body_observed(
    session: u64,
    key: i64,
    body: &[u8],
    observer: &mut dyn FnMut(Option<&[u8]>) -> Result<(), i32>,
) -> Result<(i32, bool), i32> {
    with_session_mut(session, |engine| {
        let result = put_body_observed_in(engine, key, body, observer)?;
        // G1: same rule as the handle path above; a session write is still a
        // Java `Table.putNativeRecord`.
        note_key_used(engine, key)?;
        Ok(result)
    })
}

pub(crate) fn session_has_key(session: u64, key: i64) -> Result<bool, i32> {
    with_session_mut(session, |engine| has_key_in(engine, key))
}

pub(crate) fn session_delete_key(session: u64, key: i64) -> Result<(i32, bool), i32> {
    with_session_mut(session, |engine| delete_key_in(engine, key))
}

/// Register a cursor on the session's table. Cursor handles stay in the shared
/// registry: later pages are addressed by cursor, not by table.
pub(crate) fn session_open_cursor(session: u64, bounds: Bounds) -> Result<u64, i32> {
    with_session(session, |session| {
        open_cursor_in(&session.cell, session.table, bounds)
    })
}

pub(crate) fn session_read_at(
    session: u64,
    bounds: Bounds,
    direction: Direction,
    cap: usize,
    max_records: usize,
) -> Result<Page, i32> {
    with_session_mut(session, |engine| {
        cursor::read_at(engine, bounds, direction, cap, max_records)
    })
    .map(|page| page.page)
}

pub(crate) fn not_representable() -> i32 {
    set_err(
        "record body is not inside a shared page image",
        GN_E_ILLEGAL_STATE,
    );
    GN_E_ILLEGAL_STATE
}

/// Locate one record and register a zero-copy view of its body. Returns
/// `(token, offset, length, key)`; `None` means the key range is empty.
///
/// `GN_E_ILLEGAL_STATE` means the record exists but its bytes cannot be viewed
/// in place (an indirect variable record, or a tree read without the image
/// store); the caller falls back to the copying read. The view is validated
/// against `Engine::view_epoch` on every later access, so a write, undo/redo
/// invalidation or close makes it unusable by construction.
pub(crate) fn session_lookup_view(
    session: u64,
    key: i64,
    inclusive: bool,
    direction: Direction,
) -> Result<Option<(u64, u64, u64, i64)>, i32> {
    with_session(session, |session| {
        let mut engine = lock(&session.cell);
        validate_bm(&engine)?;
        ensure_usable(&engine)?;
        let (key, image, offset, length) =
            match cursor::lookup_view(&mut engine, key, inclusive, direction)? {
                cursor::ViewLookup::Missing => return Ok(None),
                cursor::ViewLookup::NotRepresentable => return Err(not_representable()),
                cursor::ViewLookup::View {
                    key,
                    image,
                    offset,
                    length,
                } => (key, image, offset, length),
            };
        let epoch = engine.view_epoch;
        let mut views = lock(&session.views);
        let token = views.next;
        views.next = views.next.wrapping_add(1);
        if views.next == 0 {
            views.next = 1;
        }
        views.entries.insert(
            token,
            ViewEntry {
                image,
                offset,
                length,
                key,
                epoch,
            },
        );
        Ok(Some((token, offset as u64, length as u64, key)))
    })
}

/// Resolve a view to `(address, length, key)` in the page image. `None` means
/// the token is unknown or stale; the Java side treats both as "re-read".
pub(crate) fn session_view(session: u64, view: u64) -> Result<Option<(u64, u64, i64)>, i32> {
    with_session(session, |session| {
        let engine = lock(&session.cell);
        validate_bm(&engine)?;
        ensure_usable(&engine)?;
        let epoch = engine.view_epoch;
        let mut views = lock(&session.views);
        let (address, length, key) = match views.entries.get(&view) {
            Some(entry) if entry.epoch == epoch => (
                entry.image.as_ptr() as usize + entry.offset,
                entry.length,
                entry.key,
            ),
            Some(_) => {
                // Stale: drop the image now instead of waiting for release.
                views.entries.remove(&view);
                return Ok(None);
            }
            None => return Ok(None),
        };
        Ok(Some((address as u64, length as u64, key)))
    })
}

/// Drop one view. Unknown tokens (already stale or released) are ignored.
pub(crate) fn session_view_release(session: u64, view: u64) -> Result<(), i32> {
    with_session(session, |session| {
        lock(&session.views).entries.remove(&view);
        Ok(())
    })
}

/// Invalidate every outstanding view of this session. Used for undo/redo, which
/// move the tree without a write through this engine, and as a belt-and-braces
/// close hook.
pub(crate) fn session_invalidate_views(session: u64) -> Result<(), i32> {
    with_session(session, |session| {
        let mut engine = lock(&session.cell);
        engine.view_epoch = engine.view_epoch.wrapping_add(1);
        lock(&session.views).entries.clear();
        Ok(())
    })
}
