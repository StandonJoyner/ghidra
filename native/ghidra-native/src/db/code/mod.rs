//! Pure row-body decoders for the LS-2 `code` slice (M1, read-only).
//!
//! A body is exactly the `DBRecord.write` byte string for the table schema:
//! big-endian integers, `STRING`/`BINARY` = `i32 len (-1 = null) | bytes`, and
//! `BOOLEAN` = one byte (0/1).

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ProjectError {
    /// Stored body does not match the schema (decode side) → FFI `-1`.
    Malformed(&'static str),
    /// Caller-supplied output buffer is too small (encode side) → FFI `-9`.
    /// Kept distinct from [`Malformed`](ProjectError::Malformed) so Java can
    /// tell "grow the buffer" apart from "the stored body is corrupt".
    MalformedOut(&'static str),
}

struct Reader<'a> {
    buf: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Reader { buf, at: 0 }
    }

    fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8], ProjectError> {
        if n > self.buf.len().saturating_sub(self.at) {
            return Err(ProjectError::Malformed(what));
        }
        let s = &self.buf[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }

    fn i32(&mut self, what: &'static str) -> Result<i32, ProjectError> {
        let b = self.take(4, what)?;
        Ok(i32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn i64(&mut self, what: &'static str) -> Result<i64, ProjectError> {
        let b = self.take(8, what)?;
        Ok(i64::from_be_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }

    fn u8(&mut self, what: &'static str) -> Result<u8, ProjectError> {
        Ok(self.take(1, what)?[0])
    }

    /// A STRING/BINARY field: `-1` is null, `n >= 0` is n bytes. Any other
    /// negative length (`< -1`) is malformed — Java's `DBRecord` writer only
    /// ever emits `-1` for null, so a more negative prefix means corruption.
    fn blob(&mut self, what: &'static str) -> Result<Option<&'a [u8]>, ProjectError> {
        let n = self.i32(what)?;
        if n == -1 {
            return Ok(None);
        }
        if n < -1 {
            return Err(ProjectError::Malformed(what));
        }
        Ok(Some(self.take(n as usize, what)?))
    }

    fn finish(self, what: &'static str) -> Result<(), ProjectError> {
        if self.at == self.buf.len() {
            Ok(())
        } else {
            Err(ProjectError::Malformed(what))
        }
    }
}

mod composite;
mod datatype;
mod instruction;
mod merge;
mod project;

pub(crate) use composite::*;
pub(crate) use datatype::*;
pub(crate) use instruction::*;
pub(crate) use merge::*;
pub(crate) use project::*;

#[cfg(test)]
mod tests;
