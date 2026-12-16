use super::*;

/// `BufferMgr.cleanupOldCacheFiles()` (BufferMgr.java:2122-2132): delete every
/// `ghidra*.cache` file in the temp directory.  Returns the number removed.
pub fn cleanup_old_cache_files() -> i32 {
    let dir = std::env::temp_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(_) => return 0,
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(CACHE_FILE_PREFIX) && name.ends_with(CACHE_FILE_EXT) {
            if fs::remove_file(entry.path()).is_ok() {
                removed += 1;
            }
        }
    }
    removed
}
