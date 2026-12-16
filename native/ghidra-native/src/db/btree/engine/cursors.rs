use super::*;

pub(crate) fn open_cursor(table: u64, bounds: Bounds) -> Result<u64, i32> {
    let cell = table_cell(table)?;
    open_cursor_in(&cell, table, bounds)
}

pub(crate) fn open_cursor_in(cell: &Arc<Mutex<Engine>>, table: u64, bounds: Bounds) -> Result<u64, i32> {
    let engine = lock(cell);
    validate_bm(&engine)?;
    ensure_usable(&engine)?;

    // Registration and table close share the registry lock. Holding the table
    // cell here also prevents a concurrent mutation from publishing a new root
    // between validation and cursor creation.
    let mut handles = lock(&HANDLES);
    match handles.tables.get(&table) {
        Some(slot) if slot.closed => return Err(closed()),
        Some(_) => {}
        None => return Err(bad_handle()),
    }
    let handle = new_handle(&mut handles);
    handles.cursors.insert(
        handle,
        CursorSlot {
            table,
            generation: generation(handle),
            epoch: engine.view_epoch,
            state: Arc::new(Mutex::new(CursorState {
                table,
                closed: false,
                bounds,
                last_key: None,
                leaf_hint: None,
            })),
        },
    );
    Ok(handle)
}

/// Open a cursor with a direction-agnostic anchored first window. The cursor is
/// registered exactly like [`open_cursor`]; its `last_key` is the window's last
/// key so a later forward `next_page` continues beyond the window.
pub(crate) fn open_cursor_anchored(
    table: u64,
    bounds: Bounds,
    anchor: i64,
    anchor_inclusive: bool,
    cap: usize,
) -> Result<(u64, AnchoredPage), i32> {
    let handle = open_cursor(table, bounds)?;
    match with_engine_mut(table, |engine| {
        cursor::open_anchored(engine, bounds, anchor, anchor_inclusive, cap)
    }) {
        Ok(page) => {
            if let Ok(cell) = known_cursor_cell(handle) {
                let mut state = lock(&cell);
                state.last_key = page.last_key;
            }
            Ok((handle, page))
        }
        Err(code) => {
            // Never leak the cursor of a failed open.
            let _ = close_cursor(handle);
            Err(code)
        }
    }
}

pub(crate) fn next_page(cursor: u64, direction: Direction, cap: usize) -> Result<Page, i32> {
    Ok(next_page_result(cursor, direction, cap, usize::MAX)?.page)
}

/// Continue a cursor with a per-page record limit (P5 window read).
pub(crate) fn next_page_limited(
    cursor: u64,
    direction: Direction,
    cap: usize,
    max_records: usize,
) -> Result<Page, i32> {
    Ok(next_page_result(cursor, direction, cap, max_records)?.page)
}

/// Positioned read without a cursor slot (P5 one-shot read). A single operation
/// spans the whole window: pages are fetched once per leaf, never per record.
pub(crate) fn read_at(
    table: u64,
    bounds: Bounds,
    direction: Direction,
    cap: usize,
    max_records: usize,
) -> Result<Page, i32> {
    with_engine_mut(table, |engine| {
        cursor::read_at(engine, bounds, direction, cap, max_records)
    })
    .map(|page| page.page)
}

/// Advance the cursor and retain the advisory leaf hint only on success. The
/// hint holds ids and a direction; the root descent stays authoritative.
fn next_page_result(
    cursor: u64,
    direction: Direction,
    cap: usize,
    max_records: usize,
) -> Result<cursor::CursorPage, i32> {
    let cell = known_cursor_cell(cursor)?;
    let mut state = lock(&cell);
    if state.closed {
        state.leaf_hint = None;
        return Err(closed());
    }
    let table = state.table;
    let bounds = state.bounds;
    let last_key = state.last_key;
    let hint = state.leaf_hint;
    match with_engine_mut(table, |engine| {
        cursor::next_page_limited(engine, bounds, last_key, direction, cap, hint, max_records)
    }) {
        Ok(result) => {
            if let Some(key) = result.last_key {
                state.last_key = Some(key);
            }
            state.leaf_hint = result.hint;
            Ok(result)
        }
        Err(error) => {
            state.leaf_hint = None;
            Err(error)
        }
    }
}

/// cfg(test)-only observation of whether the last page used the sibling hint.
#[cfg(test)]
pub(crate) fn next_page_observed(
    cursor: u64,
    direction: Direction,
    cap: usize,
) -> Result<(Page, bool), i32> {
    let result = next_page_result(cursor, direction, cap, usize::MAX)?;
    Ok((result.page, result.used_hint))
}

#[cfg(test)]
pub(crate) fn cursor_hint(cursor: u64) -> Option<cursor::LeafHint> {
    known_cursor_cell(cursor)
        .ok()
        .and_then(|cell| lock(&cell).leaf_hint)
}

#[cfg(test)]
pub(crate) fn set_cursor_hint(cursor: u64, hint: Option<cursor::LeafHint>) -> bool {
    match known_cursor_cell(cursor) {
        Ok(cell) => {
            lock(&cell).leaf_hint = hint;
            true
        }
        Err(_) => false,
    }
}

pub(crate) fn close_cursor(cursor: u64) -> Result<(), i32> {
    let mut handles = lock(&HANDLES);
    match handles.cursors.get(&cursor) {
        Some(slot) if slot.generation == generation(cursor) => {
            handles.cursors.remove(&cursor);
            Ok(())
        }
        _ => match handles.raw_iters.get(&cursor) {
            Some(slot) if slot.generation == generation(cursor) => {
                handles.raw_iters.remove(&cursor);
                Ok(())
            }
            _ => Err(bad_handle()),
        },
    }
}

pub(crate) fn statistics(table: u64) -> Result<Stats, i32> {
    with_engine_mut(table, super::super::stats::statistics)
}

pub(crate) fn shape(table: u64) -> Result<(Stats, i64), i32> {
    with_engine_mut(table, super::super::stats::shape)
}

pub(crate) fn is_consistent(table: u64) -> Result<bool, i32> {
    with_engine_mut(table, super::super::stats::is_consistent)
}

pub(crate) fn is_consistent_with_cancel(
    table: u64,
    cancel: impl Fn() -> bool,
) -> Result<bool, i32> {
    with_engine_mut(table, |engine| {
        super::super::stats::is_consistent_with_cancel(engine, &cancel)
    })
}
