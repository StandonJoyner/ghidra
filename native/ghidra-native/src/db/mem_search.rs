//! K06 byte-search engine (C2 B1): candidate ranges, the Java `match` rule and
//! the cursor walk.
//!
//! `MemoryMapDB.findBytes` is a *scan*, not a read: it walks an `AddressSet`,
//! reads a pattern-sized window at every candidate address and answers the first
//! address whose bytes match under a mask. The set itself (`loadedAndInitialized`
//! / `allInitialized`, with the mapped-block intersection and the `isLoaded` bit)
//! is product semantics owned by `MemoryMapDBBase$MemoryAddressSetViews`, so the
//! Java shell hands the candidate set to the kernel as an ordered list of
//! inclusive ranges — one per `AddressRange` of
//! `AddressSetView.getAddressRanges(start, forward)`, already clipped to the
//! caller's `start`/`end`. This module never derives a set of its own; it only
//! walks what it was given.
//!
//! The walk is deliberately written to reproduce `MemoryMapDBBase.match`
//! (`:1914-1984`) branch by branch, because a search that finds a *different*
//! address is a product change, not an optimisation:
//!
//! * a window that does not fit in the range, and a window that cannot be read
//!   (a hole, an uninitialized span, an unregistered mapped span, a missing
//!   image) are both "no match, do not skip, advance one address" — the Java
//!   `match` returns `0` for a short read and its `catch (Exception e)` returns
//!   `0` for everything else;
//! * the skip distance is `match`'s negative return: the smallest `j` in
//!   `1..len` whose pattern head matches the window tail, else `len`. The mask
//!   index is `off` (not `j + off`), which looks like a bug in Java but is the
//!   rule that decides which addresses a masked search ever visits;
//! * a backward search never skips (`match` returns `0` when `!forward`).
//!
//! Offsets are compared and advanced as the `u64` bit pattern of the Java
//! `long` offset, i.e. the unsigned order `GenericAddress` uses for program
//! memory spaces. A signed address space (`SignedAddressFactory`) is out of
//! scope for this export: `findBytes` is a `Memory` API and memory blocks live
//! in unsigned spaces.

/// One candidate range: `[lo, hi]` inclusive, in the given space.
///
/// The list order is the scan order (ascending for a forward search, descending
/// for a backward one). This module never sorts it: the ordering is Java's
/// `AddressSet` ordering, which knows about overlay spaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchRange {
    pub space_id: u32,
    pub lo: u64,
    pub hi: u64,
}

/// The immutable part of one search: what to look for and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchSpec {
    pub ranges: Vec<SearchRange>,
    /// Pattern bytes; empty means "match at the first candidate" (Java's
    /// `Arrays.equals` on a zero-length array).
    pub pattern: Vec<u8>,
    /// `None` is Java's `masks == null` (no mask); `Some` must be as long as
    /// the pattern.
    pub mask: Option<Vec<u8>>,
    pub forward: bool,
}

/// One open cursor: the spec plus the position of the next candidate.
///
/// `range_index` walks the range list in scan order and `next` is the offset
/// inside `ranges[range_index]`; `done` is the exhausted flag (also the state of
/// a cursor opened on an empty candidate set).
#[derive(Debug, Clone)]
pub struct SearchCursor {
    spec: SearchSpec,
    range_index: usize,
    next: u64,
    done: bool,
    /// Pattern-sized window reused by every candidate, so a scan does not
    /// allocate per address.
    scratch: Vec<u8>,
}

impl SearchCursor {
    /// Open a cursor at the first candidate of `spec`.
    pub fn new(spec: SearchSpec) -> SearchCursor {
        let mut cursor = SearchCursor {
            spec,
            range_index: 0,
            next: 0,
            done: true,
            scratch: Vec::new(),
        };
        if let Some(range) = cursor.spec.ranges.first() {
            cursor.next = if cursor.spec.forward {
                range.lo
            } else {
                range.hi
            };
            cursor.done = false;
        }
        cursor
    }

    pub fn spec(&self) -> &SearchSpec {
        &self.spec
    }

    /// The next candidate, or `None` when the set is exhausted.
    pub fn current(&self) -> Option<(u32, u64)> {
        if self.done {
            return None;
        }
        let range = self.spec.ranges.get(self.range_index)?;
        Some((range.space_id, self.next))
    }

    /// Move to the candidate `delta` addresses away in scan order, skipping
    /// whatever holes lie between ranges (Java's `set.getAddresses(addr)`
    /// yields the first set address at or past the jumped-to address).
    pub fn skip(&mut self, delta: u64) {
        if self.done {
            return;
        }
        if delta == 0 {
            return;
        }
        if self.spec.forward {
            match self.next.checked_add(delta) {
                Some(target) => self.seek_forward(target),
                // `Address.addNoWrap` overflow: no address is representable past
                // the top, so the walk ends here (Java catches
                // `AddressOverflowException` and stops too).
                None => self.done = true,
            }
        } else {
            match self.next.checked_sub(delta) {
                Some(target) => self.seek_backward(target),
                None => self.done = true,
            }
        }
    }

    /// Advance one address (the "no match, no skip" step).
    pub fn advance_one(&mut self) {
        self.skip(1);
    }

    /// First candidate `>= target` in scan order, clamped into the range it
    /// lands in.
    fn seek_forward(&mut self, target: u64) {
        let space = match self.spec.ranges.get(self.range_index) {
            Some(range) => range.space_id,
            None => {
                self.done = true;
                return;
            }
        };
        while let Some(range) = self.spec.ranges.get(self.range_index) {
            // A range in a later space is a later address whatever its offsets
            // are (`AddressSet` order is space then offset), so a jump that runs
            // off the end of this space lands on the *near end* of the next one —
            // comparing the carried offset against that range's offsets would
            // silently drop the whole space.
            if range.space_id != space {
                self.next = range.lo;
                return;
            }
            if range.hi >= target {
                self.next = if target < range.lo { range.lo } else { target };
                return;
            }
            self.range_index += 1;
        }
        self.done = true;
    }

    /// First candidate `<= target` in scan order (ranges arrive descending).
    fn seek_backward(&mut self, target: u64) {
        let space = match self.spec.ranges.get(self.range_index) {
            Some(range) => range.space_id,
            None => {
                self.done = true;
                return;
            }
        };
        while let Some(range) = self.spec.ranges.get(self.range_index) {
            if range.space_id != space {
                self.next = range.hi;
                return;
            }
            if range.lo <= target {
                self.next = if target > range.hi { range.hi } else { target };
                return;
            }
            self.range_index += 1;
        }
        self.done = true;
    }
}

/// How one budgeted slice of a scan ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepStatus {
    /// A candidate matched; the cursor has moved past it.
    Found,
    /// No candidate is left.
    Exhausted,
    /// The budget ran out; call again.
    Budget,
}

/// One [`SearchCursor::step`] outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepOutcome {
    pub status: StepStatus,
    /// The matched `(space_id, offset)`; `None` unless `status == Found`.
    pub found: Option<(u32, u64)>,
    /// Addresses the skip rule passed over without testing them.
    pub skipped: u32,
}

impl SearchCursor {
    /// Examine up to `budget` candidates and answer how the slice ended.
    ///
    /// `read` fills a pattern-sized window at `(space_id, offset)` and answers
    /// `false` when any byte of it cannot be produced. A window that cannot be
    /// read is "no match, no skip, advance one address" — Java's `match` returns
    /// `0` for a short read and for every exception it catches.
    ///
    /// The window is read from memory, not from the candidate set: Java's
    /// `match` calls `getBytesBody(addr, data)`, which knows nothing about the
    /// `AddressSet` the scan walks. So a window that starts near the end of a
    /// candidate range still matches when the bytes after it are readable (the
    /// six-argument `findBytes` clips the *candidates* to its `end`, not the
    /// read), and still fails when they are not. This walk therefore never
    /// bounds the read by the range; it asks the byte layer and lets the same
    /// blocks answer.
    pub fn step<F>(&mut self, budget: u32, mut read: F) -> StepOutcome
    where
        F: FnMut(u32, u64, &mut [u8]) -> bool,
    {
        let len = self.spec.pattern.len();
        if self.scratch.len() != len {
            self.scratch.resize(len, 0);
        }
        let mut examined: u32 = 0;
        let mut skipped: u32 = 0;
        while examined < budget {
            let Some((space_id, offset)) = self.current() else {
                return StepOutcome {
                    status: StepStatus::Exhausted,
                    found: None,
                    skipped,
                };
            };
            if len == 0 {
                // The empty pattern matches without reading anything.
                self.advance_one();
                return StepOutcome {
                    status: StepStatus::Found,
                    found: Some((space_id, offset)),
                    skipped,
                };
            }
            let readable = read(space_id, offset, &mut self.scratch);
            if readable && is_match(&self.scratch, &self.spec.pattern, self.spec.mask.as_deref()) {
                self.advance_one();
                return StepOutcome {
                    status: StepStatus::Found,
                    found: Some((space_id, offset)),
                    skipped,
                };
            }
            if readable {
                let distance = skip_distance(
                    &self.scratch,
                    &self.spec.pattern,
                    self.spec.mask.as_deref(),
                    self.spec.forward,
                );
                skipped = skipped.saturating_add((distance - 1) as u32);
                self.skip(distance);
            } else {
                self.advance_one();
            }
            examined += 1;
        }
        StepOutcome {
            status: StepStatus::Budget,
            found: None,
            skipped,
        }
    }
}

/// Mask byte at `index`, with `None` meaning "every bit significant".
#[inline]
fn mask_at(mask: Option<&[u8]>, index: usize) -> u8 {
    match mask {
        Some(mask) => mask[index],
        None => 0xFF,
    }
}

/// Java `Arrays.equals(data, bytes)` / the masked equivalent: does the window
/// match the pattern at this address?
pub fn is_match(data: &[u8], pattern: &[u8], mask: Option<&[u8]>) -> bool {
    if data.len() != pattern.len() {
        return false;
    }
    (0..pattern.len()).all(|index| {
        let bits = mask_at(mask, index);
        (data[index] & bits) == (pattern[index] & bits)
    })
}

/// `match`'s negative return: how many addresses the scan may skip after a
/// mismatch at this window.
///
/// Returns `1` when the scan must not skip (a backward search, or an empty
/// pattern), otherwise the smallest `j` in `1..len` whose pattern head matches
/// the window tail, and `len` when there is none. The mask is indexed by `off`
/// exactly as Java does (`maskes[off]`, not `maskes[j + off]`), so a masked
/// search visits the same addresses it always did.
pub fn skip_distance(data: &[u8], pattern: &[u8], mask: Option<&[u8]>, forward: bool) -> u64 {
    if !forward || pattern.is_empty() {
        return 1;
    }
    let len = pattern.len();
    for j in 1..len {
        let matched = (0..len - j).all(|off| {
            let bits = mask_at(mask, off);
            (pattern[off] & bits) == (data[j + off] & bits)
        });
        if matched {
            return j as u64;
        }
    }
    len as u64
}

/// Decode `width`-byte groups in place from the memory byte order to the host
/// order (K07 `gn_mem_get_multibyte`).
///
/// `buf` is the raw window the cross-block read produced, `big_endian` the
/// caller's endianness, and only the first `elements * width` bytes are
/// touched (a short read leaves the tail alone — Java copies exactly
/// `elements` values back).
pub fn decode_in_place(buf: &mut [u8], width: usize, big_endian: bool, elements: usize) {
    for element in 0..elements {
        let offset = element * width;
        let value: u64 = match width {
            2 => {
                let bytes = [buf[offset], buf[offset + 1]];
                if big_endian {
                    u16::from_be_bytes(bytes) as u64
                } else {
                    u16::from_le_bytes(bytes) as u64
                }
            }
            4 => {
                let bytes = [
                    buf[offset],
                    buf[offset + 1],
                    buf[offset + 2],
                    buf[offset + 3],
                ];
                if big_endian {
                    u32::from_be_bytes(bytes) as u64
                } else {
                    u32::from_le_bytes(bytes) as u64
                }
            }
            8 => {
                let mut bytes = [0u8; 8];
                bytes.copy_from_slice(&buf[offset..offset + 8]);
                if big_endian {
                    u64::from_be_bytes(bytes)
                } else {
                    u64::from_le_bytes(bytes)
                }
            }
            _ => unreachable!("width is validated by the caller"),
        };
        let host = value.to_ne_bytes();
        buf[offset..offset + width].copy_from_slice(&host[..width]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(space_id: u32, lo: u64, hi: u64) -> SearchRange {
        SearchRange { space_id, lo, hi }
    }

    fn spec(ranges: Vec<SearchRange>, pattern: &[u8], forward: bool) -> SearchSpec {
        SearchSpec {
            ranges,
            pattern: pattern.to_vec(),
            mask: None,
            forward,
        }
    }

    #[test]
    fn cursor_starts_at_the_near_end_of_the_scan() {
        let forward = SearchCursor::new(spec(vec![range(3, 10, 20)], b"ab", true));
        assert_eq!(forward.current(), Some((3, 10)));
        let backward = SearchCursor::new(spec(vec![range(3, 10, 20)], b"ab", false));
        assert_eq!(backward.current(), Some((3, 20)));
    }

    #[test]
    fn cursor_walks_ranges_in_the_given_order() {
        // Forward: two ranges ascending, a hole between them.
        let mut cursor =
            SearchCursor::new(spec(vec![range(3, 10, 11), range(3, 20, 21)], b"ab", true));
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 11)));
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 20)), "the hole is skipped whole");
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 21)));
        cursor.skip(1);
        assert_eq!(cursor.current(), None);

        // Backward: the same ranges arrive descending.
        let mut cursor =
            SearchCursor::new(spec(vec![range(3, 20, 21), range(3, 10, 11)], b"ab", false));
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 20)));
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 11)));
        cursor.skip(1);
        assert_eq!(cursor.current(), Some((3, 10)));
        cursor.skip(1);
        assert_eq!(cursor.current(), None);
    }

    #[test]
    fn a_jump_past_a_space_boundary_lands_on_the_next_space() {
        // Space 3 ends at 0x101F; the set continues in space 9 at 0x10..0x20.
        // A forward jump of 4 from 0x101F carries the offset 0x1023 with it, but
        // an AddressSet orders by space first: the next candidate is space 9's
        // near end, not "nothing" (the offsets are not comparable across spaces).
        let mut cursor = SearchCursor::new(spec(
            vec![range(3, 0x1000, 0x1002), range(9, 0x10, 0x20)],
            b"abcd",
            true,
        ));
        cursor.skip(4);
        assert_eq!(cursor.current(), Some((9, 0x10)));

        // Same thing going backward: the ranges arrive descending, and the jump
        // off the low end of space 9 lands on space 3's far end.
        let mut cursor = SearchCursor::new(spec(
            vec![range(9, 0x10, 0x20), range(3, 0x1000, 0x1002)],
            b"abcd",
            false,
        ));
        cursor.skip(0x11);
        assert_eq!(cursor.current(), Some((3, 0x1002)));
    }

    #[test]
    fn a_jump_lands_on_the_first_set_address_past_the_hole() {
        let mut cursor = SearchCursor::new(spec(
            vec![range(3, 10, 11), range(3, 40, 45)],
            b"abcd",
            true,
        ));
        // From 10, a skip of 4 lands at 14, i.e. inside the hole: the next
        // candidate is 40, not 14.
        cursor.skip(4);
        assert_eq!(cursor.current(), Some((3, 40)));
        // A jump past the last range exhausts the cursor.
        cursor.skip(100);
        assert_eq!(cursor.current(), None);
    }

    #[test]
    fn an_empty_range_list_is_immediately_exhausted() {
        let cursor = SearchCursor::new(spec(Vec::new(), b"ab", true));
        assert_eq!(cursor.current(), None);
    }

    #[test]
    fn match_honours_the_mask() {
        assert!(is_match(&[0x51, 0x52], &[0x51, 0x52], None));
        assert!(!is_match(&[0x51, 0x52], &[0x51, 0x53], None));
        // Masked: the low nibble of the first byte is ignored.
        assert!(is_match(&[0x5F, 0x52], &[0x51, 0x52], Some(&[0xF0, 0xFF])));
        assert!(!is_match(&[0x4F, 0x52], &[0x51, 0x52], Some(&[0xF0, 0xFF])));
        // Different lengths never match (Java returns 0 on a short read).
        assert!(!is_match(&[0x51], &[0x51, 0x52], None));
        // An empty pattern matches an empty window: the first candidate wins.
        assert!(is_match(&[], &[], None));
    }

    #[test]
    fn skip_is_the_smallest_tail_match() {
        // Window "abcd", pattern "cd": the pattern head matches at j = 2, so a
        // forward scan may skip 2 addresses.
        assert_eq!(skip_distance(b"abcd", b"cd", None, true), 2);
        // No tail matches the head at all: skip the whole pattern.
        assert_eq!(skip_distance(b"wxyz", b"abcd", None, true), 4);
        // A partial head match at j = 1.
        assert_eq!(skip_distance(b"xabc", b"abcd", None, true), 1);
        // Backward never skips.
        assert_eq!(skip_distance(b"abcd", b"cd", None, false), 1);
        // An empty pattern has no tail to compare.
        assert_eq!(skip_distance(b"", b"", None, true), 1);
    }

    #[test]
    fn skip_uses_the_mask_indexed_by_off_like_java() {
        // Java compares pattern[off] against data[j + off] under masks[off]
        // (`:1971`), so a zero mask bit at `off` can make a comparison vacuous
        // and shorten the skip. Window "xaz", pattern "abc":
        //   j = 1, off = 0: 'a' vs data[1] 'a' -> equal
        //   j = 1, off = 1: mask[1] = 0 makes 'b' vs data[2] 'z' vacuous
        // so the scan skips 1 instead of 3 — the exact address set Java visits.
        let off_masked = [0xFF, 0x00, 0xFF];
        assert_eq!(skip_distance(b"xaz", b"abc", Some(&off_masked), true), 1);
        // With a full mask the same window has no tail match at all.
        let strict = [0xFF, 0xFF, 0xFF];
        assert_eq!(skip_distance(b"xaz", b"abc", Some(&strict), true), 3);
    }

    #[test]
    fn decode_reads_both_endiannesses() {
        // Little endian 0x1234 in memory.
        let mut le = [0x34u8, 0x12, 0x78, 0x56];
        decode_in_place(&mut le, 2, false, 2);
        assert_eq!(&le[..2], &0x1234u16.to_ne_bytes());
        assert_eq!(&le[2..4], &0x5678u16.to_ne_bytes());

        // Big endian 0x1234 in memory.
        let mut be = [0x12u8, 0x34];
        decode_in_place(&mut be, 2, true, 1);
        assert_eq!(&be[..2], &0x1234u16.to_ne_bytes());

        let mut be4 = [0x12u8, 0x34, 0x56, 0x78];
        decode_in_place(&mut be4, 4, true, 1);
        assert_eq!(&be4[..4], &0x12345678u32.to_ne_bytes());

        let mut be8 = [1u8, 2, 3, 4, 5, 6, 7, 8];
        decode_in_place(&mut be8, 8, true, 1);
        assert_eq!(&be8[..8], &0x0102030405060708u64.to_ne_bytes());

        // Only the first `elements` groups are touched.
        let mut tail = [0xAAu8; 4];
        decode_in_place(&mut tail, 2, false, 1);
        assert_eq!(tail[2..], [0xAA, 0xAA]);
    }
}
