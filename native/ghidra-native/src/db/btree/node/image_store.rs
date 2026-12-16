use super::*;

#[derive(Default)]
pub(crate) struct ChainJournal {
    pub(crate) created: Vec<i32>,
    pub(crate) retired: Vec<i32>,
}

/// Default image budget, in pages: 1024 pages of one buffer each.
pub(crate) const DEFAULT_IMAGE_PAGES: usize = 1024;

/// Validate images by per-page version instead of the store-wide `mod_count`
/// generation, so a write to an unrelated table's page no longer empties this
/// table's store. Enabled by default; `GN_TREE_SCOPED_CACHE=0|off|false`
/// selects the historical whole-store invalidation as a rollback switch.
pub(crate) fn tree_scoped_cache_enabled() -> bool {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| match std::env::var("GN_TREE_SCOPED_CACHE") {
            Ok(value) => !matches!(value.trim(), "0" | "off" | "false"),
            Err(_) => true,
        });
    *ENABLED
}

pub(crate) struct StoreEntry {
    pub(crate) image: Arc<Vec<u8>>,
    /// Second-chance bit, set by every hit and cleared when the eviction hand
    /// passes over the entry. Keeps recency out of the hit path: a hit touches
    /// only this flag, never the eviction order.
    pub(crate) referenced: bool,
    /// Insertion serial, matched against the FIFO slot so a stale slot for a
    /// re-inserted id cannot evict the newer image.
    pub(crate) serial: u64,
    /// `Bm::page_version` of the page this image was taken from. `None` means
    /// the entry was inserted without a version (manual/test insertion) and is
    /// always served.
    pub(crate) page_version: Option<u64>,
}

/// Long-lived, read-only node images keyed by buffer id.
///
/// The store holds no BufferMgr pin and no `Rc`/`RefCell`, so it stays `Send`
/// and outlives every operation. Coherence is tracked by `generation`, the
/// `Bm::mod_count` at which the images were last validated: an operation that
/// begins at a different count, or that ends with an unaccounted-for change,
/// drops every image rather than serving a stale page. Eviction is
/// second-chance (clock) under a byte budget, so a hit costs one flag write; an
/// image that is still referenced by a live node stays alive through its `Arc`
/// even after it leaves the map.
pub(crate) struct NodeImageStore {
    pub(crate) generation: u64,
    pub(crate) budget_bytes: usize,
    pub(crate) used_bytes: usize,
    pub(crate) clock: u64,
    pub(crate) images: HashMap<i32, StoreEntry>,
    /// Insertion order `(id, serial)`; the eviction hand walks from the front.
    pub(crate) fifo: VecDeque<(i32, u64)>,
}

impl NodeImageStore {
    pub(crate) fn new() -> Self {
        Self::with_budget(DEFAULT_IMAGE_PAGES * 4096)
    }

    /// Store sized for a real table: the page budget times one buffer.
    pub(crate) fn for_manager(buffer_size: i32) -> Self {
        let buffer_size = usize::try_from(buffer_size).unwrap_or(4096).max(1);
        Self::with_pages(DEFAULT_IMAGE_PAGES, buffer_size)
    }

    /// Budget is expressed in bytes; `pages` comes from the buffer size so the
    /// default 1024-image budget holds regardless of the page size.
    pub(crate) fn with_pages(pages: usize, buffer_size: usize) -> Self {
        let pages = pages.max(1);
        Self::with_budget(pages * buffer_size.max(1))
    }

    pub(crate) fn with_budget(budget_bytes: usize) -> Self {
        NodeImageStore {
            generation: 0,
            budget_bytes,
            used_bytes: 0,
            clock: 0,
            images: HashMap::new(),
            fifo: VecDeque::new(),
        }
    }

    /// Number of cached images.
    pub(crate) fn len(&self) -> usize {
        self.images.len()
    }

    /// Coherence generation: the `Bm::mod_count` the images were validated at.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.images.is_empty()
    }

    /// Start an operation at `mod_count`. A generation mismatch means some
    /// writer this store cannot see moved the file, so no image survives: a
    /// direct BufferMgr write to one of this table's pages bumps `mod_count`
    /// without changing the root, and the end-of-operation check cannot see it.
    /// @return true when images were dropped
    pub(crate) fn begin(&mut self, mod_count: u64) -> bool {
        if self.generation != mod_count {
            self.clear();
            return true;
        }
        false
    }

    /// Finish a write operation. `own_delta` is the `mod_count` growth this
    /// operation observed around its own releases; anything else is a foreign
    /// write, and the whole store is dropped without adopting the new value.
    /// @return true when images were dropped
    pub(crate) fn finish_write(
        &mut self,
        m0: i64,
        m_end: i64,
        own_delta: i64,
        touched: &[i32],
    ) -> bool {
        if m_end - m0 != own_delta {
            self.clear();
            return true;
        }
        for id in touched {
            self.remove(*id);
        }
        self.generation = m_end as u64;
        false
    }

    /// Finish a read operation; a read never changes `mod_count` on its own, so
    /// any growth is a foreign write and clears the store.
    /// @return true when images were dropped
    pub(crate) fn finish_read(&mut self, m0: i64, m_end: i64, own_delta: i64) -> bool {
        if m_end - m0 != own_delta {
            self.clear();
            return true;
        }
        self.generation = m_end as u64;
        false
    }

    /// Look an image up and mark it most recently used. Version-tagged entries
    /// are served without a version check; use [`NodeImageStore::get_versioned`]
    /// when the caller knows the page's current version.
    pub(crate) fn get(&mut self, id: i32) -> Option<Arc<Vec<u8>>> {
        self.lookup(id, None)
    }

    /// Look an image up only when its recorded page version still matches
    /// `current`. A stale entry is dropped instead of served, so an invisible
    /// writer self-heals on the page it actually touched while unrelated pages
    /// keep their images.
    pub(crate) fn get_versioned(&mut self, id: i32, current: Option<u64>) -> Option<Arc<Vec<u8>>> {
        self.lookup(id, Some(current))
    }

    pub(crate) fn lookup(&mut self, id: i32, current: Option<Option<u64>>) -> Option<Arc<Vec<u8>>> {
        // One map access serves both the version check and the recency touch:
        // a hit only sets the second-chance bit, no order structure is touched.
        let mut stale = false;
        let fresh = {
            let entry = self.images.get_mut(&id)?;
            if current.is_some_and(|current| {
                entry.page_version.is_some() && entry.page_version != current
            }) {
                stale = true;
                None
            } else {
                entry.referenced = true;
                Some(Arc::clone(&entry.image))
            }
        };
        if stale {
            self.remove(id);
            return None;
        }
        fresh
    }

    /// Insert or replace an image without a page version (always served).
    pub(crate) fn insert(&mut self, id: i32, image: Arc<Vec<u8>>) {
        self.insert_entry(id, image, None);
    }

    /// Insert or replace an image tagged with the page version it was read at.
    pub(crate) fn insert_versioned(&mut self, id: i32, image: Arc<Vec<u8>>, version: u64) {
        self.insert_entry(id, image, Some(version));
    }

    /// Insert or replace an image, evicting least recently used ones until the
    /// byte budget holds again. References already handed out keep their image
    /// alive through the `Arc`.
    pub(crate) fn insert_entry(&mut self, id: i32, image: Arc<Vec<u8>>, page_version: Option<u64>) {
        self.remove(id);
        self.clock += 1;
        let serial = self.clock;
        self.used_bytes += image.len();
        self.fifo.push_back((id, serial));
        self.images.insert(
            id,
            StoreEntry {
                image,
                referenced: false,
                serial,
                page_version,
            },
        );
        while self.used_bytes > self.budget_bytes {
            if !self.evict_one() {
                break;
            }
        }
    }

    /// Evict one image under the second-chance hand. Stale FIFO slots (the id
    /// was removed or re-inserted since) are skipped. A full pass over
    /// referenced entries clears every bit, so the next slot is evictable.
    pub(crate) fn evict_one(&mut self) -> bool {
        while let Some((id, serial)) = self.fifo.pop_front() {
            let Some(entry) = self.images.get_mut(&id) else {
                continue;
            };
            if entry.serial != serial {
                continue;
            }
            if entry.referenced {
                entry.referenced = false;
                self.fifo.push_back((id, serial));
                continue;
            }
            let length = entry.image.len();
            self.images.remove(&id);
            self.used_bytes = self.used_bytes.saturating_sub(length);
            return true;
        }
        false
    }

    /// Drop the images of exactly these ids (a committed write's touched pages).
    pub(crate) fn evict(&mut self, ids: &[i32]) {
        for id in ids {
            self.remove(*id);
        }
    }

    /// Precise eviction of one id (used when its buffer is deleted). Its FIFO
    /// slot is left behind and skipped when the hand reaches it.
    pub(crate) fn remove(&mut self, id: i32) -> bool {
        match self.images.remove(&id) {
            Some(entry) => {
                self.used_bytes = self.used_bytes.saturating_sub(entry.image.len());
                true
            }
            None => false,
        }
    }

    pub(crate) fn clear(&mut self) {
        self.images.clear();
        self.fifo.clear();
        self.used_bytes = 0;
    }
}
