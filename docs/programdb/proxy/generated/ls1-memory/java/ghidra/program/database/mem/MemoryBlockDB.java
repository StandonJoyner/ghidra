// 生成物，禁止手改。来源：ghidra.proxy.manifest/1 sha256=f96af10da8c611ed9a152f16176f570b72c48d7f84b71a3d1aa5b9c9e9c27737
// proxygen six-tuple: manifest=f96af10da8c611ed9a152f16176f570b72c48d7f84b71a3d1aa5b9c9e9c27737 plan=acdd3d5d21f352d618c352252afda414172301613b00dd9c1c69f959850649ae type-map=06487af4517a4820b239443d764db2c4966c8a79dfe3ae6256b0071629d41e6e templates=ec20357328815e85890aa97c1bbd1cea1657f3b23f65a10427a16c003b40512a generator=proxygen/1.0.0 jdk=25
// class=ghidra.program.database.mem.MemoryBlockDB mode=proxy base=ghidra.program.database.mem.MemoryBlockDBBase helper=ghidra.program.database.mem.MemoryBlockDBWire
package ghidra.program.database.mem;

public class MemoryBlockDB extends ghidra.program.database.mem.MemoryBlockDBBase implements ghidra.program.model.mem.MemoryBlock {

	protected ghidra.program.database.mem.MemoryMapDB memMap;

	protected db.DBRecord record;

	MemoryBlockDB(ghidra.program.database.mem.MemoryMapDBAdapter adapter, db.DBRecord record, java.util.List subBlocks) {
		super(adapter, record, subBlocks);
	}

	public int compareTo(ghidra.program.model.mem.MemoryBlock arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#compareTo(Lghidra/program/model/mem/MemoryBlock;)I");
	}

	@Override
	public boolean contains(ghidra.program.model.address.Address arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#contains(Lghidra/program/model/address/Address;)Z");
	}

	@Override
	public ghidra.program.model.address.AddressRange getAddressRange() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getAddressRange()Lghidra/program/model/address/AddressRange;");
	}

	protected long getBlockOffset(ghidra.program.model.address.Address arg0) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getBlockOffset(Lghidra/program/model/address/Address;)J");
	}

	public byte getByte(long arg0) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getByte(J)B");
	}

	@Override
	public byte getByte(ghidra.program.model.address.Address arg0) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getByte(Lghidra/program/model/address/Address;)B");
	}

	public int getBytes(long arg0, byte[] arg1, int arg2, int arg3) throws java.lang.IndexOutOfBoundsException, ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getBytes(J[BII)I");
	}

	@Override
	public int getBytes(ghidra.program.model.address.Address arg0, byte[] arg1) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getBytes(Lghidra/program/model/address/Address;[B)I");
	}

	@Override
	public int getBytes(ghidra.program.model.address.Address arg0, byte[] arg1, int arg2, int arg3) throws java.lang.IndexOutOfBoundsException, ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getBytes(Lghidra/program/model/address/Address;[BII)I");
	}

	@Override
	public java.lang.String getComment() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getComment()Ljava/lang/String;");
	}

	@Override
	public java.io.InputStream getData() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getData()Ljava/io/InputStream;");
	}

	@Override
	public ghidra.program.model.address.Address getEnd() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getEnd()Lghidra/program/model/address/Address;");
	}

	@Override
	public int getFlags() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getFlags()I");
	}

	@Override
	public java.lang.String getName() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getName()Ljava/lang/String;");
	}

	@Override
	public long getSize() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getSize()J");
	}

	@Override
	public java.math.BigInteger getSizeAsBigInteger() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getSizeAsBigInteger()Ljava/math/BigInteger;");
	}

	@Override
	public java.util.List<ghidra.program.model.mem.MemoryBlockSourceInfo> getSourceInfos() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getSourceInfos()Ljava/util/List;");
	}

	@Override
	public java.lang.String getSourceName() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getSourceName()Ljava/lang/String;");
	}

	@Override
	public ghidra.program.model.address.Address getStart() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getStart()Lghidra/program/model/address/Address;");
	}

	@Override
	public ghidra.program.model.mem.MemoryBlockType getType() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#getType()Lghidra/program/model/mem/MemoryBlockType;");
	}

	public void invalidate() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#invalidate()V");
	}

	@Override
	public boolean isArtificial() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isArtificial()Z");
	}

	@Override
	public boolean isExecute() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isExecute()Z");
	}

	@Override
	public boolean isInitialized() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isInitialized()Z");
	}

	@Override
	public boolean isLoaded() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isLoaded()Z");
	}

	@Override
	public boolean isMapped() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isMapped()Z");
	}

	@Override
	public boolean isOverlay() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isOverlay()Z");
	}

	@Override
	public boolean isRead() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isRead()Z");
	}

	@Override
	public boolean isVolatile() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isVolatile()Z");
	}

	@Override
	public boolean isWrite() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#isWrite()Z");
	}

	@Override
	public void putByte(ghidra.program.model.address.Address arg0, byte arg1) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#putByte(Lghidra/program/model/address/Address;B)V");
	}

	@Override
	public int putBytes(ghidra.program.model.address.Address arg0, byte[] arg1) throws ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#putBytes(Lghidra/program/model/address/Address;[B)I");
	}

	@Override
	public int putBytes(ghidra.program.model.address.Address arg0, byte[] arg1, int arg2, int arg3) throws java.lang.IndexOutOfBoundsException, ghidra.program.model.mem.MemoryAccessException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#putBytes(Lghidra/program/model/address/Address;[BII)I");
	}

	@Override
	public void setArtificial(boolean arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setArtificial(Z)V");
	}

	@Override
	public void setComment(java.lang.String arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setComment(Ljava/lang/String;)V");
	}

	@Override
	public void setExecute(boolean arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setExecute(Z)V");
	}

	@Override
	public void setName(java.lang.String arg0) throws ghidra.framework.store.LockException {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setName(Ljava/lang/String;)V");
	}

	@Override
	public void setPermissions(boolean arg0, boolean arg1, boolean arg2) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setPermissions(ZZZ)V");
	}

	@Override
	public void setRead(boolean arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setRead(Z)V");
	}

	@Override
	public void setSourceName(java.lang.String arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setSourceName(Ljava/lang/String;)V");
	}

	@Override
	public void setVolatile(boolean arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setVolatile(Z)V");
	}

	@Override
	public void setWrite(boolean arg0) {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#setWrite(Z)V");
	}

	public java.lang.String toString() {
		throw new UnsupportedOperationException("T1 proxy not wired: ghidra.program.database.mem.MemoryBlockDB#toString()Ljava/lang/String;");
	}

}
