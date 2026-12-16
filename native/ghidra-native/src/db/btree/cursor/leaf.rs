use super::*;

pub(crate) enum Leaf<'a> {
    Fixed(FixedLeaf<'a>),
    Variable(VarLeaf<'a>),
}

impl<'a> Leaf<'a> {
    pub(crate) fn new(
        node: &'a Node,
        cache: &'a OpJournal,
        record_length: Option<usize>,
    ) -> Result<Self, i32> {
        match record_length {
            Some(length) => node
                .as_fixed_leaf(length)
                .map(Self::Fixed)
                .ok_or_else(|| internal("invalid fixed leaf or record length")),
            None => node
                .as_var_leaf(cache)
                .map(Self::Variable)
                .ok_or_else(|| internal("invalid variable leaf")),
        }
    }

    pub(crate) fn key_count(&self) -> usize {
        match self {
            Self::Fixed(leaf) => leaf.key_count(),
            Self::Variable(leaf) => leaf.key_count(),
        }
    }

    pub(crate) fn key(&self, index: usize) -> i64 {
        match self {
            Self::Fixed(leaf) => leaf.key(index),
            Self::Variable(leaf) => leaf.key(index),
        }
    }

    pub(crate) fn body(&self, index: usize) -> Result<RecordBody<'_>, i32> {
        match self {
            Self::Fixed(leaf) => Ok(RecordBody::Borrowed(leaf.body_slice(index))),
            Self::Variable(leaf) => leaf.cursor_body(index),
        }
    }

    /// Location of the record body inside the leaf image. `None` means the body
    /// is not part of this page (an indirect variable record).
    pub(crate) fn view_span(&self, index: usize) -> Option<(usize, usize)> {
        match self {
            Self::Fixed(leaf) => Some(leaf.body_span(index)),
            Self::Variable(leaf) => leaf.inline_span(index),
        }
    }

    pub(crate) fn outgoing_link(&self, direction: Direction) -> Result<Option<i32>, i32> {
        let id = match (self, direction) {
            (Self::Fixed(leaf), Direction::Forward) => leaf.next_leaf(),
            (Self::Fixed(leaf), Direction::Reverse) => leaf.previous_leaf(),
            (Self::Variable(leaf), Direction::Forward) => leaf.next_leaf(),
            (Self::Variable(leaf), Direction::Reverse) => leaf.previous_leaf(),
        };
        match id {
            -1 => Ok(None),
            0.. => Ok(Some(id)),
            _ => Err(internal("invalid negative leaf sibling id")),
        }
    }

    pub(crate) fn incoming_link(&self, direction: Direction) -> Result<i32, i32> {
        let id = match (self, direction) {
            (Self::Fixed(leaf), Direction::Forward) => leaf.previous_leaf(),
            (Self::Fixed(leaf), Direction::Reverse) => leaf.next_leaf(),
            (Self::Variable(leaf), Direction::Forward) => leaf.previous_leaf(),
            (Self::Variable(leaf), Direction::Reverse) => leaf.next_leaf(),
        };
        if id < -1 {
            Err(internal("invalid negative leaf sibling id"))
        } else {
            Ok(id)
        }
    }
}

/// Select the lower bound for forward scans, or the rightmost key `<= seek`
/// for reverse scans. An empty reverse range means this leaf has no predecessor.
pub(crate) fn first_index(leaf: &Leaf<'_>, key: i64, direction: Direction) -> Option<usize> {
    let mut insertion = 0;
    let mut end = leaf.key_count();
    while insertion < end {
        let middle = insertion + (end - insertion) / 2;
        if match direction {
            Direction::Forward => leaf.key(middle) < key,
            Direction::Reverse => leaf.key(middle) <= key,
        } {
            insertion = middle + 1;
        } else {
            end = middle;
        }
    }
    match direction {
        Direction::Forward => (insertion < leaf.key_count()).then_some(insertion),
        Direction::Reverse => insertion.checked_sub(1),
    }
}

/// Position of the first record a seek observes, honouring the inclusivity of
/// the start key. Unlike [`first_index`], which only implements the inclusive
/// predicate, this is the exact rule of `getRecordAt`: forward inclusive means
/// `key >= start`, forward exclusive `key > start`; reverse mirrors it.
pub(crate) fn seek_index(leaf: &Leaf<'_>, key: i64, inclusive: bool, direction: Direction) -> Option<usize> {
    let mut low = 0;
    let mut high = leaf.key_count();
    while low < high {
        let middle = low + (high - low) / 2;
        let at = leaf.key(middle);
        let move_right = match direction {
            Direction::Forward if inclusive => at < key,
            Direction::Forward => at <= key,
            Direction::Reverse if inclusive => at <= key,
            Direction::Reverse => at < key,
        };
        if move_right {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    match direction {
        Direction::Forward => (low < leaf.key_count()).then_some(low),
        Direction::Reverse => low.checked_sub(1),
    }
}
