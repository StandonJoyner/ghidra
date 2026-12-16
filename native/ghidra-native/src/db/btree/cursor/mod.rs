//! Persistent bidirectional table cursors.
//!
//! A cursor retains only its table handle, bounds, last returned key, and an
//! advisory sibling hint made of leaf ids. Every page that cannot use the hint
//! resolves its key from the root again and uses a fresh operation-scoped
//! `OpJournal`; no node bytes or BufferMgr pins survive an ABI call.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, MutexGuard};

use super::super::bmgr::Bm;
use super::super::chained::ChainedBuffer;
use super::super::table::{AnchoredPage, Bounds, Direction, Page};
use super::engine::{with_node_cache, Engine};
use super::leaf_fixed::FixedLeaf;
use super::node::{
    read_i32, read_i64, Node, NodeImageStore, OpJournal, RecordBody, VarLeaf,
    FIXED_LEAF_HEADER_SIZE, INTERIOR_ENTRY_SIZE, KEY_SIZE, NODE_HEADER_SIZE, VAR_LEAF_ENTRY_SIZE,
    VAR_LEAF_HEADER_SIZE,
};
use crate::{set_err, GN_E_INTERNAL};

const PAGE_ENTRY_HEADER: usize = 12;

/// Fixed capacity for one root descent. Interior nodes always hold at least two
/// children, so an i32 node-id tree cannot have a legitimate path this long.
const MAX_DESCENT: usize = 32;

/// Advisory cursor-local sibling hint. It stores ids and a direction only; no
/// node bytes, `Node`, `Ref`, pin, or owned buffer may cross an ABI call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LeafHint {
    pub(super) leaf_id: i32,
    /// Sibling id expected in `incoming_link(direction)` for that leaf.
    pub(super) incoming: i32,
    pub(super) direction: Direction,
}

pub(super) struct CursorState {
    pub(super) table: u64,
    pub(super) closed: bool,
    pub(super) bounds: Bounds,
    /// Last key actually returned. Empty pages and first-entry overflow leave it
    /// unchanged, so a retry observes exactly the same entry.
    pub(super) last_key: Option<i64>,
    /// Advisory hint for the next same-direction page. Cleared on error,
    /// direction change, exhaustion, and close; the root stays authoritative.
    pub(super) leaf_hint: Option<LeafHint>,
}

pub(super) struct CursorPage {
    pub(super) page: Page,
    pub(super) last_key: Option<i64>,
    pub(super) hint: Option<LeafHint>,
    #[cfg(test)]
    pub(super) used_hint: bool,
}

fn internal(message: &str) -> i32 {
    set_err(message, GN_E_INTERNAL);
    GN_E_INTERNAL
}

mod anchored;
mod image;
mod leaf;
mod page;
mod record;
mod view;

pub(crate) use anchored::*;
pub(crate) use image::*;
pub(crate) use leaf::*;
pub(crate) use page::*;
pub(crate) use record::*;
pub(crate) use view::*;
