package ghidra.program.database.mem;

/**
 * Mode B 的 wire 落点（手写）。M2 只落结构：46 个面成员全部路由为 {@code unsupported}，
 * 因此这里还没有方法体。
 *
 * <p>M3 把内核编组写在这里：每个方法只收 {@link MemoryBlockHandle}＋入参，绝不接受
 * {@code MemoryBlockDB}，也绝不回调壳（C2/C3）。
 */
final class MemoryBlockDBWire {

	private MemoryBlockDBWire() {
	}
}
