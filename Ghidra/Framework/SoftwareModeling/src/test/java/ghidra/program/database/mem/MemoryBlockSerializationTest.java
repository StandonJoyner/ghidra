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
package ghidra.program.database.mem;

import static org.junit.Assert.*;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.ObjectInputStream;
import java.io.ObjectOutputStream;

import org.junit.*;

import generic.test.AbstractGenericTest;
import ghidra.program.database.ProgramDB;
import ghidra.program.model.address.Address;
import ghidra.program.model.lang.CompilerSpec;
import ghidra.program.model.lang.Language;
import ghidra.program.model.lang.LanguageNotFoundException;
import ghidra.program.model.lang.LanguageService;
import ghidra.program.model.mem.Memory;
import ghidra.program.model.mem.MemoryBlock;
import ghidra.program.util.DefaultLanguageService;
import ghidra.util.task.TaskMonitor;

/**
 * {@link MemoryBlock} extends {@link java.io.Serializable}; this test asks whether a real
 * {@link MemoryBlockDB} actually survives a Java serialization round trip.
 *
 * <p>After a round trip the restored block must answer the same key questions and read the same
 * bytes as the original: name, bounds, size, flags, {@code isMapped}/{@code isInitialized} and
 * {@code getByte}/{@code getBytes}.
 */
public class MemoryBlockSerializationTest extends AbstractGenericTest {

	private ProgramDB program;
	private int txId;

	@Before
	public void setUp() throws Exception {
		Language language = getLanguage("Toy:BE:64:default");
		CompilerSpec compilerSpec = language.getDefaultCompilerSpec();
		program = new ProgramDB("Test", language, compilerSpec, this);
		txId = program.startTransaction("test");
	}

	@After
	public void tearDown() {
		program.endTransaction(txId, true);
		program.release(this);
	}

	@Test
	public void testRoundTripPreservesBlockBehaviour() throws Exception {
		Memory memory = program.getMemory();
		Address source = address(0x1000);
		memory.createInitializedBlock("source", source, 16, (byte) 0x5a, TaskMonitor.DUMMY,
			false);

		Address start = address(0x2000);
		MemoryBlock block = memory.createBitMappedBlock("mapped", start, source, 16, false);
		assertTrue(block.isMapped());

		byte[] expected = new byte[16];
		block.getBytes(start, expected);

		MemoryBlock restored = (MemoryBlock) deserialize(serialize(block));

		assertEquals(block.getName(), restored.getName());
		assertEquals(block.getStart(), restored.getStart());
		assertEquals(block.getEnd(), restored.getEnd());
		assertEquals(block.getSize(), restored.getSize());
		assertEquals(block.isMapped(), restored.isMapped());
		assertEquals(block.isInitialized(), restored.isInitialized());
		assertEquals(block.isRead(), restored.isRead());
		assertEquals(block.isWrite(), restored.isWrite());
		assertEquals(block.isExecute(), restored.isExecute());

		assertEquals(block.getByte(start), restored.getByte(restored.getStart()));
		byte[] actual = new byte[16];
		restored.getBytes(restored.getStart(), actual);
		assertArrayEquals(expected, actual);
	}

	private static Language getLanguage(String languageName) throws LanguageNotFoundException {
		LanguageService languageService = DefaultLanguageService.getLanguageService();
		return languageService.getLanguage(new ghidra.program.model.lang.LanguageID(
			languageName));
	}

	private Address address(long offset) {
		return program.getAddressFactory().getDefaultAddressSpace().getAddress(offset);
	}

	private static byte[] serialize(Object value) throws IOException {
		ByteArrayOutputStream bytes = new ByteArrayOutputStream();
		try (ObjectOutputStream out = new ObjectOutputStream(bytes)) {
			out.writeObject(value);
		}
		return bytes.toByteArray();
	}

	private static Object deserialize(byte[] bytes) throws IOException, ClassNotFoundException {
		try (ObjectInputStream in = new ObjectInputStream(new ByteArrayInputStream(bytes))) {
			return in.readObject();
		}
	}
}
