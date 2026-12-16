use super::*;

/* ------------------------------------------------------------------ *
 * Table access (get / put / delete / full scan)
 * ------------------------------------------------------------------ */

pub(crate) fn read_body(table: u64, key: i64) -> Result<Option<Vec<u8>>, i32> {
    let mut len = 0i32;
    let mut found = 0u8;
    let rc = unsafe { gn_table_get(table, key, std::ptr::null_mut(), 0, &mut len, &mut found) };
    if rc == GN_E_BUFFER_TOO_SMALL {
        if found == 0 {
            return Ok(None);
        }
        if len <= 0 {
            return Ok(Some(Vec::new()));
        }
        let mut body = vec![0u8; len as usize];
        let mut got = len;
        let mut found = 1u8;
        let rc = unsafe { gn_table_get(table, key, body.as_mut_ptr(), got, &mut got, &mut found) };
        if rc != GN_OK {
            return Err(rc);
        }
        body.truncate(got.max(0) as usize);
        return Ok(Some(body));
    }
    if rc != GN_OK {
        return Err(rc);
    }
    if found == 0 {
        return Ok(None);
    }
    Ok(Some(Vec::new()))
}

pub(crate) fn put_body(table: u64, key: i64, body: &[u8]) -> i32 {
    let mut root = -1i32;
    let mut inserted = 0u8;
    unsafe {
        gn_table_put(
            table,
            key,
            body.as_ptr(),
            body.len() as i32,
            &mut root,
            &mut inserted,
        )
    }
}

pub(crate) fn delete_body(table: u64, key: i64) -> i32 {
    let mut root = -1i32;
    let mut deleted = 0u8;
    let rc = unsafe { gn_table_delete(table, key, &mut root, &mut deleted) };
    if rc != GN_OK {
        return rc;
    }
    if deleted == 0 {
        return plan_drift();
    }
    GN_OK
}

pub(crate) fn parse_records(page: &[u8], count: i32, out: &mut Vec<(i64, Vec<u8>)>) -> Result<(), i32> {
    let mut at = 0usize;
    for index in 0..count {
        if at + 12 > page.len() {
            return Err(bad_row(&format!(
                "table page ends inside entry {} after {} byte(s)",
                index, at
            )));
        }
        let key = i64::from_be_bytes(page[at..at + 8].try_into().map_err(|_| bad_row("key"))?);
        let body_len = i32::from_be_bytes(
            page[at + 8..at + 12]
                .try_into()
                .map_err(|_| bad_row("len"))?,
        );
        if body_len < 0 {
            return Err(bad_row(&format!(
                "table entry {} has negative body length",
                index
            )));
        }
        at += 12;
        let end = at.saturating_add(body_len as usize);
        if end > page.len() {
            return Err(bad_row(&format!(
                "table entry {} body runs past the page",
                index
            )));
        }
        out.push((key, page[at..end].to_vec()));
        at = end;
    }
    Ok(())
}

/// Every `[key, body]` of one table, forward.
pub(crate) fn scan_table(table: u64) -> Result<Vec<(i64, Vec<u8>)>, i32> {
    let mut page = vec![0u8; 16 * 1024];
    let mut bytes = 0i32;
    let mut count = 0i32;
    let mut has_more = 0u8;
    let mut cursor = 0u64;
    let mut rc = unsafe {
        gn_table_iter_open(
            table,
            i64::MIN,
            i64::MAX,
            i64::MIN,
            1,
            0,
            page.as_mut_ptr(),
            page.len() as i32,
            &mut bytes,
            &mut count,
            &mut has_more,
            &mut cursor,
        )
    };
    let mut records = Vec::new();
    loop {
        if rc == GN_E_BUFFER_TOO_SMALL {
            let required = (bytes.max(1) as usize).max(page.len() * 2);
            page.resize(required, 0);
            rc = if cursor == 0 {
                unsafe {
                    gn_table_iter_open(
                        table,
                        i64::MIN,
                        i64::MAX,
                        i64::MIN,
                        1,
                        0,
                        page.as_mut_ptr(),
                        page.len() as i32,
                        &mut bytes,
                        &mut count,
                        &mut has_more,
                        &mut cursor,
                    )
                }
            } else {
                unsafe {
                    gn_table_iter_next_page(
                        cursor,
                        0,
                        page.as_mut_ptr(),
                        page.len() as i32,
                        &mut bytes,
                        &mut count,
                        &mut has_more,
                    )
                }
            };
            continue;
        }
        if rc != GN_OK {
            if cursor != 0 {
                unsafe { gn_table_iter_close(cursor) };
            }
            return Err(rc);
        }
        parse_records(&page[..bytes.max(0) as usize], count, &mut records)?;
        if has_more == 0 {
            break;
        }
        rc = unsafe {
            gn_table_iter_next_page(
                cursor,
                0,
                page.as_mut_ptr(),
                page.len() as i32,
                &mut bytes,
                &mut count,
                &mut has_more,
            )
        };
    }
    if cursor != 0 {
        unsafe { gn_table_iter_close(cursor) };
    }
    Ok(records)
}
