use super::*;

pub(crate) struct CachedNode {
    pub(crate) cell: Rc<RefCell<NodeCell>>,
    pub(crate) created: bool,
    pub(crate) deleted: bool,
    /// Whether this operation holds a BufferMgr pin for the id. Image-backed
    /// nodes taken from the store are unpinned until a write needs the pin.
    pub(crate) pinned: bool,
}

/// Bytes, abort snapshot and dirty flag of one buffer id, shared by every handle
/// the operation hands out. One `Rc` per node instead of three.
pub(crate) struct NodeCell {
    pub(crate) bytes: NodeBytes,
    pub(crate) original: Option<NodeBytes>,
    pub(crate) dirty: bool,
}

/// One recorded mutation, expressed so that replaying it backwards restores the
/// exact pre-mutation bytes. `kind` 0 saves the old bytes of `[a, a+b)`; kind 1
/// records `copy_within(a..b, c)` and saves the destination bytes that the copy
/// overwrites but does not restore (the saved span is implicit: `|c-a|` bytes
/// at `b` when `c > a`, at `c` otherwise).
pub(crate) struct UndoOp {
    pub(crate) id: i32,
    pub(crate) kind: u8,
    pub(crate) a: u32,
    pub(crate) b: u32,
    pub(crate) c: u32,
    pub(crate) at: u32,
}

/// Operation-scoped undo log shared by every node of one write. Writes record
/// only the bytes they actually overwrite, so an abort can rebuild the original
/// page without a 16 KiB snapshot; a whole page is never copied on the common
/// in-place update/insert path.
#[derive(Default)]
pub(crate) struct UndoLog {
    pub(crate) arena: Vec<u8>,
    pub(crate) ops: Vec<UndoOp>,
}

pub(crate) const fn aux_capacity(arena: usize) -> usize {
    if arena == 0 {
        0
    } else {
        32
    }
}

impl UndoLog {
    /// Clear the records but keep the arena/ops capacity for the next operation.
    pub(crate) fn reset(&mut self) {
        self.arena.clear();
        self.ops.clear();
    }
    /// Reserve the arena up front: growing it record by record reallocated it
    /// ~10 times per put (8→16→…→512 B), which cost more than the bytes copied.
    pub(crate) fn with_capacity(arena: usize) -> Self {
        UndoLog {
            arena: Vec::with_capacity(arena),
            ops: Vec::with_capacity(aux_capacity(arena)),
        }
    }

    pub(crate) fn record_bytes(&mut self, id: i32, offset: usize, old: &[u8]) {
        let at = self.arena.len() as u32;
        self.arena.extend_from_slice(old);
        self.ops.push(UndoOp {
            id,
            kind: 0,
            a: offset as u32,
            b: old.len() as u32,
            c: 0,
            at,
        });
    }

    pub(crate) fn record_shift(&mut self, id: i32, start: usize, end: usize, dest: usize, old: &[u8]) {
        let at = self.arena.len() as u32;
        self.arena.extend_from_slice(old);
        self.ops.push(UndoOp {
            id,
            kind: 1,
            a: start as u32,
            b: end as u32,
            c: dest as u32,
            at,
        });
    }

    pub(crate) fn has_ops(&self, id: i32) -> bool {
        self.ops.iter().any(|op| op.id == id)
    }

    /// Replay this node's records backwards over `bytes` (the mutated page),
    /// restoring the bytes the node had before the operation.
    pub(crate) fn restore(&self, id: i32, bytes: &mut [u8]) {
        for op in self.ops.iter().rev() {
            if op.id != id {
                continue;
            }
            let (a, b, c, at) = (op.a as usize, op.b as usize, op.c as usize, op.at as usize);
            match op.kind {
                0 => {
                    let len = b;
                    bytes[a..a + len].copy_from_slice(&self.arena[at..at + len]);
                }
                _ => {
                    let len = b - a;
                    bytes.copy_within(c..c + len, a);
                    let (saved_start, saved_len) = if c > a { (b, c - a) } else { (c, a - c) };
                    bytes[saved_start..saved_start + saved_len]
                        .copy_from_slice(&self.arena[at..at + saved_len]);
                }
            }
        }
    }
}
