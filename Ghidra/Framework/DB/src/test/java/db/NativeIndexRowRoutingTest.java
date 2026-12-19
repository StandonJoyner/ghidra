/* ###
 * IP: GHIDRA
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package db;

import static org.junit.Assert.*;

import java.io.IOException;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import org.junit.After;
import org.junit.Before;
import org.junit.Test;

import generic.test.AbstractGenericTest;

/**
 * DB46 批次 1 / 批次 3：{@link NativeIndexFieldIterator#isRoutableKeyType(byte)} 的路由门控。
 * <p>
 * 归因报告（db46-triage §3 步骤 2）把 45 条失败里的 17 条收敛到 RC-1：内核
 * {@code KeyOrder::for_key_type} 没有 {@code 0x35}（{@code IndexField(Binary, Long)}）
 * 和 {@code 0x70-0x76}（{@code FixedField10} 主键）的条目，索引树却由 Java 按字段序写入，
 * 因此内核的每次 bound/seek 都落在错行上。批次 3 把同源的第三种形状
 * {@code 0x37}（{@code IndexField(FixedField10, Long)}）并入同一门控：内核按无符号比尾部
 * long 主键（Java 有符号），且 {@code Long.MIN_VALUE} 的编码在字节序里高于
 * {@code Long.MAX_VALUE}，点查/区间的上下界因此反转。本类钉住止血后的语义：
 * <ol>
 * <li>这三类键型的四个原生入口（{@code findPrimaryKeysNative} /
 * {@code nativeIndexIterator} / {@code nativePrimaryKeyIterator} /
 * {@code nativeSingleValueKeyIterator}）全部拒绝原生路径，并按
 * {@code key_order_unmapped} 计数；</li>
 * <li>被拒绝后 {@code findRecords} 与各迭代器仍给出与 Java 一致的答案（Java 即 oracle）；</li>
 * <li>开关 {@code ghidra.db.nativeL2IndexRow.enabled} 关闭时计数不增长。</li>
 * </ol>
 * 门控发生在碰内核之前，所以本类不依赖内核 DLL：无论 {@code ghidra.db.nativeL2IndexRow.enabled}
 * 是开是关，走的都是同一条 Java 回退路径，只是计数不同。
 */
public class NativeIndexRowRoutingTest extends AbstractGenericTest {

	private static final int BUFFER_SIZE = 256;
	private static final int CACHE_SIZE = 4 * 1024 * 1024;

	private static final String NATIVE_SWITCH = NativeIndexFieldIterator.ENABLED_PROPERTY;

	private String savedSwitch;
	private DBHandle dbh;

	@Before
	public void setUp() throws IOException {
		savedSwitch = System.getProperty(NATIVE_SWITCH);
		dbh = new DBHandle(BUFFER_SIZE, CACHE_SIZE);
	}

	@After
	public void tearDown() throws IOException {
		restore(NATIVE_SWITCH, savedSwitch);
		if (dbh != null) {
			dbh.close();
			dbh = null;
		}
	}

	private static void restore(String key, String value) {
		if (value == null) {
			System.clearProperty(key);
		}
		else {
			System.setProperty(key, value);
		}
	}

	/* ==================== 1. 键型形状 ==================== */

	/**
	 * 报告里的三个形状必须真的对应这三个编码，且门控表的边界与规格一致：
	 * {@code 0x35}、{@code 0x37} 与 {@code 0x70-0x76} 不可路由，其余（含写侧白名单里的
	 * {@code 0x30-0x36/0x80-0x84} 和两侧都按字节比较的 {@code 0x77}）保持现状。
	 */
	@Test
	public void routingTableMatchesTheReportedShapes() {
		assertEquals("IndexField(Binary, Long) is the 0x35 shape", 0x35,
			IndexField.getIndexFieldType(BinaryField.INSTANCE, LongField.INSTANCE) & 0xff);
		assertFalse("0x35 has no kernel key order",
			NativeIndexFieldIterator.isRoutableKeyType((byte) 0x35));

		assertEquals("IndexField(FixedField10, Long) is the 0x37 shape", 0x37,
			IndexField.getIndexFieldType(FixedField10.INSTANCE, LongField.INSTANCE) & 0xff);
		assertFalse("0x37 orders the trailing long unsigned on the kernel, signed on Java",
			NativeIndexFieldIterator.isRoutableKeyType((byte) 0x37));

		assertEquals("IndexField(Int, FixedField10) is the 0x72 shape", 0x72,
			IndexField.getIndexFieldType(IntField.INSTANCE, FixedField10.INSTANCE) & 0xff);
		for (int type = 0x70; type <= 0x76; type++) {
			assertFalse("0x" + Integer.toHexString(type) + " has no kernel key order",
				NativeIndexFieldIterator.isRoutableKeyType((byte) type));
		}

		for (int type : new int[] { 0x30, 0x31, 0x32, 0x33, 0x34, 0x36, 0x80, 0x81, 0x82,
			0x84 }) {
			assertTrue("0x" + Integer.toHexString(type) + " must keep its routing",
				NativeIndexFieldIterator.isRoutableKeyType((byte) type));
		}
		assertTrue("0x77 is FixedField10 on both sides: bytewise order already agrees",
			NativeIndexFieldIterator.isRoutableKeyType((byte) 0x77));
	}

	/* ==================== 2. 0x35 点查 ==================== */

	/**
	 * {@code findRecords} 走 {@code findPrimaryKeysNative}：0x35 必须被计数拒绝、
	 * 由 Java 作答，且内核既没有服务行也没有回答点查。
	 */
	@Test
	public void binaryIndexPointQueryStaysOnJava() throws IOException {
		Table table = createBinaryIndexTable("bin35point");
		BinaryField probe = new BinaryField(new byte[] { 0x01, 0x02 });

		Field[] oracle = keysWithSwitchOff(table, probe);
		assertArrayEquals("the Java leg is the oracle",
			new Field[] { new LongField(1000), new LongField(1001), new LongField(1003) }, oracle);

		long unsupported = NativeIndexFieldIterator.unsupportedIterators();
		long served = NativeIndexFieldIterator.servedRows();
		long pointQueries = NativeIndexFieldIterator.pointQueries();

		System.setProperty(NATIVE_SWITCH, "true");
		Field[] keys = table.findRecords(probe, 0);
		Arrays.sort(keys);

		assertArrayEquals("a refused index must answer exactly like Java", oracle, keys);
		assertEquals("one point query must be counted as unmapped", unsupported + 1,
			NativeIndexFieldIterator.unsupportedIterators());
		assertEquals("a refused index must not serve a row", served,
			NativeIndexFieldIterator.servedRows());
		assertEquals("a refused index must not answer the point query", pointQueries,
			NativeIndexFieldIterator.pointQueries());

		String breakdown = NativeIndexFieldIterator.unsupportedBreakdown();
		assertTrue("the refusal must be attributed to the key order: " + breakdown,
			breakdown.contains("key_order_unmapped"));
		assertTrue("the refusal must name the column: " + breakdown,
			breakdown.contains("#0 reason=key_order_unmapped"));
	}

	/* ==================== 3. 四个入口 ==================== */

	/**
	 * 四个入口统一门控：每个入口各计一次拒绝（总计 +4），且每条结果与开关关闭时的
	 * Java 结果逐条相同；开关关闭的那一轮一次都不计数。
	 * <p>
	 * 入口与键型的对应关系（0x35 上并非每个入口都能用合法调用触发）：
	 * <ul>
	 * <li>{@code findPrimaryKeysNative} ← {@code findRecords}：0x35；</li>
	 * <li>{@code nativePrimaryKeyIterator} ← {@code indexIterator(0, v, v, true)}：0x35；</li>
	 * <li>{@code nativeSingleValueKeyIterator} ← {@code indexKeyIteratorBefore(0, v)}：0x35；</li>
	 * <li>{@code nativeIndexIterator} ← {@code indexFieldIterator(0)}：**0x72**。
	 * {@code BinaryField} 是变长字段，而 {@code FieldIndexTable.IndexFieldIterator}
	 * 的两个构造器对变长索引列一律抛
	 * {@code UnsupportedOperationException("Due to potential truncation issues, ...")}，
	 * 所以 0x35 上这条公开 API 在纯 Java 口径下就不可用，不能拿它做 +4 的一环；
	 * 这里改用固定长键的 0x72 表覆盖同一个入口（同样是不可路由键型，同样计
	 * {@code key_order_unmapped}）。</li>
	 * </ul>
	 */
	@Test
	public void allFourEntryPointsRefuseTheKeyOrder() throws IOException {
		Table binary = createBinaryIndexTable("bin35routes");
		BinaryField probe = new BinaryField(new byte[] { 0x01, 0x02 });
		Table fixed = createFixedKeyIntIndexTable("fix72routes");

		// 关闭开关：Java 即 oracle，且一次拒绝都不能记。
		System.setProperty(NATIVE_SWITCH, "false");
		long unsupportedOff = NativeIndexFieldIterator.unsupportedIterators();
		Field[] javaPoint = findKeys(binary, probe);
		List<Field> javaRangeKeys = recordKeyFields(binary.indexIterator(0, probe, probe, true));
		List<Field> javaSingleKeys = fieldValues(binary.indexKeyIteratorBefore(0, probe));
		List<Field> javaIndexValues = fieldValues(fixed.indexFieldIterator(0));
		assertEquals("a switched-off path must not count a refusal", unsupportedOff,
			NativeIndexFieldIterator.unsupportedIterators());

		// 打开开关：四个入口各拒绝一次，答案不变。
		long unsupported = NativeIndexFieldIterator.unsupportedIterators();
		System.setProperty(NATIVE_SWITCH, "true");
		assertArrayEquals("findPrimaryKeysNative (0x35)", javaPoint, findKeys(binary, probe));
		assertEquals("nativePrimaryKeyIterator (0x35)", javaRangeKeys,
			recordKeyFields(binary.indexIterator(0, probe, probe, true)));
		assertEquals("nativeSingleValueKeyIterator (0x35)", javaSingleKeys,
			fieldValues(binary.indexKeyIteratorBefore(0, probe)));
		assertEquals("nativeIndexIterator (0x72)", javaIndexValues,
			fieldValues(fixed.indexFieldIterator(0)));
		assertEquals("each of the four entry points must count one refusal", unsupported + 4,
			NativeIndexFieldIterator.unsupportedIterators());
	}

	/* ==================== 4. 0x7x 点查与扫描 ==================== */

	/**
	 * {@code FixedField10} 主键下的索引列（这里 0x72 = {@code IndexField(Int, FixedField10)}）：
	 * 点查与索引值扫描两条都必须回 Java，且答案与 Java 一致。构造这张表本身就是覆盖
	 * {@code 0x7x} 的证据，不需要另造数据。
	 */
	@Test
	public void fixedKeyIndexStaysOnJava() throws IOException {
		Table table = createFixedKeyIntIndexTable("fix72");
		IntField probe = new IntField(5);

		// 关掉开关：Java 作答，这一轮的计数与后面打开开关的那一轮对比。
		System.setProperty(NATIVE_SWITCH, "false");
		Field[] oracle = findKeys(table, probe);
		assertArrayEquals("the Java leg is the oracle",
			new Field[] { fixedKey(1), fixedKey(2), fixedKey(5) }, oracle);
		List<Field> javaIndexValues = fieldValues(table.indexFieldIterator(0));
		assertEquals("duplicate index values collapse to one row",
			List.of(new IntField(-1), new IntField(5), new IntField(7)), javaIndexValues);

		long unsupported = NativeIndexFieldIterator.unsupportedIterators();
		long served = NativeIndexFieldIterator.servedRows();

		System.setProperty(NATIVE_SWITCH, "true");
		Field[] keys = table.findRecords(probe, 0);
		Arrays.sort(keys);

		assertArrayEquals("a 0x7x index must answer exactly like Java", oracle, keys);
		assertEquals(javaIndexValues, fieldValues(table.indexFieldIterator(0)));
		assertEquals("the point query and the scan are each counted once", unsupported + 2,
			NativeIndexFieldIterator.unsupportedIterators());
		assertEquals("a refused index must not serve a row", served,
			NativeIndexFieldIterator.servedRows());
	}

	/* ==================== 5. 0x37 四个入口 ==================== */

	/**
	 * DB46 批次 3：{@code 0x37}（{@code IndexField(FixedField10, Long)}）与批次 1 的两个
	 * 形状同源，四个入口同样整体拒绝。这里一次覆盖四个入口——0x37 的索引列是定长
	 * {@code FixedField10}，不存在 0x35 那种「变长列让 {@code indexFieldIterator} 本身
	 * 不可用」的限制，所以 +4 可以全落在同一种键型上。
	 * <p>
	 * 断言三件事：答案与开关关闭时的 Java 结果逐条相同；四个入口各计一次
	 * {@code key_order_unmapped}（总计 +4）；门控在碰内核之前，所以既没有服务行也没有
	 * 回答点查。
	 */
	@Test
	public void fixedValueLongKeyRefusesAllFourEntryPoints() throws IOException {
		Table table = createFixedValueLongKeyTable("fix37routes");
		FixedField10 probe = fixedKey(5);

		// 关闭开关：Java 即 oracle，且一次拒绝都不能记。
		System.setProperty(NATIVE_SWITCH, "false");
		long unsupportedOff = NativeIndexFieldIterator.unsupportedIterators();
		Field[] javaPoint = findKeys(table, probe);
		List<Field> javaRangeKeys = recordKeyFields(table.indexIterator(0, probe, probe, true));
		List<Field> javaSingleKeys = fieldValues(table.indexKeyIteratorBefore(0, probe));
		List<Field> javaIndexValues = fieldValues(table.indexFieldIterator(0));
		assertEquals("a switched-off path must not count a refusal", unsupportedOff,
			NativeIndexFieldIterator.unsupportedIterators());
		assertArrayEquals("the Java leg is the oracle",
			new Field[] { new LongField(1000), new LongField(1001), new LongField(1004) },
			javaPoint);
		assertEquals("only the three distinct index values survive",
			List.of(fixedKey(1), fixedKey(5), fixedKey(7)), javaIndexValues);

		long unsupported = NativeIndexFieldIterator.unsupportedIterators();
		long served = NativeIndexFieldIterator.servedRows();
		long pointQueries = NativeIndexFieldIterator.pointQueries();

		// 打开开关：四个入口各拒绝一次，答案不变。
		System.setProperty(NATIVE_SWITCH, "true");
		assertArrayEquals("findPrimaryKeysNative (0x37)", javaPoint, findKeys(table, probe));
		assertEquals("nativePrimaryKeyIterator (0x37)", javaRangeKeys,
			recordKeyFields(table.indexIterator(0, probe, probe, true)));
		assertEquals("nativeSingleValueKeyIterator (0x37)", javaSingleKeys,
			fieldValues(table.indexKeyIteratorBefore(0, probe)));
		assertEquals("nativeIndexIterator (0x37)", javaIndexValues,
			fieldValues(table.indexFieldIterator(0)));
		assertEquals("each of the four entry points must count one refusal", unsupported + 4,
			NativeIndexFieldIterator.unsupportedIterators());
		assertEquals("a refused index must not serve a row", served,
			NativeIndexFieldIterator.servedRows());
		assertEquals("a refused index must not answer the point query", pointQueries,
			NativeIndexFieldIterator.pointQueries());

		String breakdown = NativeIndexFieldIterator.unsupportedBreakdown();
		assertTrue("the refusal must be attributed to the key order: " + breakdown,
			breakdown.contains("fix37routes#0 reason=key_order_unmapped"));
	}

	/* ==================== helpers ==================== */

	/** 0x37：long 主键 + FixedField10 索引列（值 5 出现三次）。 */
	private Table createFixedValueLongKeyTable(String name) throws IOException {
		long tx = dbh.startTransaction();
		try {
			Table table = DBTestUtils.createLongKeyTable(dbh, name, DBTestUtils.SINGLE_FIXED, true,
				false);
			int[] values = { 5, 5, 1, 7, 5 };
			for (int i = 0; i < values.length; i++) {
				DBRecord rec = table.getSchema().createRecord(1000L + i);
				rec.setField(0, fixedKey(values[i]));
				table.putRecord(rec);
			}
			return table;
		}
		finally {
			dbh.endTransaction(tx, true);
		}
	}

	/** 0x35：long 主键 + Binary 索引列（值 0x0102 出现三次）。 */
	private Table createBinaryIndexTable(String name) throws IOException {
		long tx = dbh.startTransaction();
		try {
			Table table = DBTestUtils.createLongKeyTable(dbh, name, DBTestUtils.SINGLE_BINARY, true,
				false);
			byte[][] values = { { 0x01, 0x02 }, { 0x01, 0x02 }, { 0x03 }, { 0x01, 0x02 },
				{ 0x04, 0x05 } };
			for (int i = 0; i < values.length; i++) {
				DBRecord rec = table.getSchema().createRecord(1000L + i);
				rec.setBinaryData(0, values[i]);
				table.putRecord(rec);
			}
			return table;
		}
		finally {
			dbh.endTransaction(tx, true);
		}
	}

	/** 0x72：FixedField10 主键 + Int 索引列（值 5 出现三次）。 */
	private Table createFixedKeyIntIndexTable(String name) throws IOException {
		long tx = dbh.startTransaction();
		try {
			Table table = DBTestUtils.createFixedKeyTable(dbh, name, DBTestUtils.SINGLE_INT, true,
				false);
			int[] values = { 5, 5, -1, 7, 5 };
			for (int i = 0; i < values.length; i++) {
				DBRecord rec = table.getSchema().createRecord(fixedKey(i + 1));
				rec.setIntValue(0, values[i]);
				table.putRecord(rec);
			}
			return table;
		}
		finally {
			dbh.endTransaction(tx, true);
		}
	}

	private static FixedField10 fixedKey(int suffix) {
		byte[] bytes = new byte[10];
		bytes[9] = (byte) suffix;
		return new FixedField10(bytes);
	}

	/**
	 * Java 即 oracle：关掉开关直接问 Java，并把开关留在关闭状态，供随后的 Java 口径
	 * 调用沿用。
	 */
	private static Field[] keysWithSwitchOff(Table table, Field value) throws IOException {
		System.setProperty(NATIVE_SWITCH, "false");
		return findKeys(table, value);
	}

	private static Field[] findKeys(Table table, Field value) throws IOException {
		Field[] keys = table.findRecords(value, 0);
		Arrays.sort(keys);
		return keys;
	}

	private static List<Field> fieldValues(DBFieldIterator it) throws IOException {
		List<Field> out = new ArrayList<>();
		while (it.hasNext()) {
			out.add(it.next());
		}
		return out;
	}

	private static List<Field> recordKeyFields(RecordIterator it) throws IOException {
		List<Field> out = new ArrayList<>();
		while (it.hasNext()) {
			out.add(it.next().getKeyField());
		}
		return out;
	}
}
