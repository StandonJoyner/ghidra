use super::*;

impl ChainedBuffer {
    /// Layout and table sizes, for the shell's id-table mirror.
    pub const fn shape(&self) -> ChainedShape {
        ChainedShape {
            size: self.size,
            data_space: self.data_space,
            data_base_offset: self.data_base_offset as i32,
            data_count: self.data_buffer_id_table.len() as i32,
            index_count: self.index_buffer_id_table.len() as i32,
            indexes_per_buffer: self.indexes_per_buffer,
        }
    }

    /// Data-node ids in chain order (`-1` is a lazily unallocated node).
    pub fn data_table(&self) -> &[i32] {
        &self.data_buffer_id_table
    }

    /// Index-node ids in chain order (empty for the single-node layout).
    pub fn index_table(&self) -> &[i32] {
        &self.index_buffer_id_table
    }
}
