package ghidra.program.database.mem;

/**
 * Mode B 的 wire 句柄：壳只把它交给 helper，**不是**壳自身。
 *
 * <p>helper 拿到 map + blockId 就能现取 buffer manager 并调用内核；如果句柄是壳对象，helper 的
 * 任何回调都会命中壳的 {@code @Override} 再走一次 wire，形成回调环。manager 每次现取，源文件
 * 切换后不会留下过期快照。
 */
final class MemoryBlockHandle {

	private final MemoryMapDB map;
	private final int blockId;

	MemoryBlockHandle(MemoryMapDB map, int blockId) {
		this.map = map;
		this.blockId = blockId;
	}

	MemoryMapDB map() {
		return map;
	}

	int blockId() {
		return blockId;
	}

	long manager() {
		return map.getNativeBufferMgrHandle();
	}
}
