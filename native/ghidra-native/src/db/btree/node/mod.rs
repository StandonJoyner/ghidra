//! Java-compatible node envelopes and operation-scoped buffer pin ownership.

use std::cell::Cell;
use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use super::super::bmgr::Bm;
use super::super::chained::ChainedBuffer;
use super::interior::Interior;
use super::leaf_fixed::FixedLeaf;
use crate::{set_err, GN_E_INTERNAL};

#[path = "../leaf_var.rs"]
pub(crate) mod leaf_var;
pub(crate) use leaf_var::{RecordBody, VarLeaf};

pub(crate) const NODE_HEADER_SIZE: usize = 5;
pub(crate) const FIXED_LEAF_HEADER_SIZE: usize = 13;
pub(crate) const VAR_LEAF_HEADER_SIZE: usize = 13;
pub(crate) const VAR_LEAF_ENTRY_SIZE: usize = 13;
pub(crate) const KEY_SIZE: usize = 8;
pub(crate) const INTERIOR_ENTRY_SIZE: usize = 12;

fn internal(message: &str) -> i32 {
    set_err(message, GN_E_INTERNAL);
    GN_E_INTERNAL
}

fn lock<T>(cell: &Mutex<T>) -> MutexGuard<'_, T> {
    cell.lock().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn read_i32(bytes: &[u8], offset: usize) -> i32 {
    i32::from_be_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn read_i64(bytes: &[u8], offset: usize) -> i64 {
    i64::from_be_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

pub(crate) fn write_i32(bytes: &mut [u8], offset: usize, value: i32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_be_bytes());
}

/// Node bytes are either a private working buffer or a borrowed image from the
/// shared store. The borrowed form makes the read path copy-free; the first
/// mutation promotes it to a private buffer exactly once (copy-on-write).
pub(crate) enum NodeBytes {
    Owned(Vec<u8>),
    Shared(Arc<Vec<u8>>),
}

impl NodeBytes {
    fn as_slice(&self) -> &[u8] {
        match self {
            NodeBytes::Owned(bytes) => bytes.as_slice(),
            NodeBytes::Shared(image) => image.as_slice(),
        }
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        match self {
            NodeBytes::Owned(bytes) => bytes.as_mut_slice(),
            // `bytes_mut` promotes a shared image before lending out a slice.
            NodeBytes::Shared(_) => unreachable!("shared node bytes were not promoted"),
        }
    }
}

impl std::ops::Deref for NodeBytes {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.as_slice()
    }
}

mod image_store;
mod journal;
mod node;
mod undo;

pub(crate) use image_store::*;
pub(crate) use journal::*;
pub(crate) use node::*;
pub(crate) use undo::*;
