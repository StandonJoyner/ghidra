package db;

import static org.junit.Assert.*;

import java.io.IOException;

import org.junit.Test;

public class Dbk1BreakdownProbeTest {

    @Test
    public void zero35IsRefusedByKeyOrderGateNotByKernelFailure() throws IOException {
        String saved = System.getProperty(NativeIndexFieldIterator.ENABLED_PROPERTY);
        System.setProperty(NativeIndexFieldIterator.ENABLED_PROPERTY, "true");
        DBHandle dbh = new DBHandle(256, 4 * 1024 * 1024);
        try {
            Table longTable;
            Table binTable;
            long tx = dbh.startTransaction();
            try {
                longTable = DBTestUtils.createLongKeyTable(dbh, "dbk1long",
                    DBTestUtils.SINGLE_LONG, true, false);
                DBRecord lr = longTable.getSchema().createRecord(1000L);
                lr.setField(0, new LongField(7L));
                longTable.putRecord(lr);

                binTable = DBTestUtils.createLongKeyTable(dbh, "dbk1bin",
                    DBTestUtils.SINGLE_BINARY, true, false);
                DBRecord br = binTable.getSchema().createRecord(1000L);
                br.setField(0, new BinaryField(new byte[] { 0x01, 0x02 }));
                binTable.putRecord(br);
            }
            finally {
                dbh.endTransaction(tx, true);
            }

            long pq0 = NativeIndexFieldIterator.pointQueries();
            Field[] lkeys = longTable.findRecords(new LongField(7L), 0);
            long positivePointQueries =
                NativeIndexFieldIterator.pointQueries() - pq0;
            assertEquals(1, lkeys.length);
            assertEquals(new LongField(1000L), lkeys[0]);

            long u0 = NativeIndexFieldIterator.unsupportedIterators();
            long s0 = NativeIndexFieldIterator.servedRows();
            long p0 = NativeIndexFieldIterator.pointQueries();
            long f0 = NativeIndexFieldIterator.fallbackWarnings();

            Field[] bkeys =
                binTable.findRecords(new BinaryField(new byte[] { 0x01, 0x02 }), 0);

            long unsupported = NativeIndexFieldIterator.unsupportedIterators() - u0;
            long served = NativeIndexFieldIterator.servedRows() - s0;
            long pointQueries = NativeIndexFieldIterator.pointQueries() - p0;
            long fallbacks = NativeIndexFieldIterator.fallbackWarnings() - f0;

            assertEquals(1, bkeys.length);
            assertEquals(new LongField(1000L), bkeys[0]);

            System.out.println("DBK1_IS_ROUTABLE_0x35="
                + NativeIndexFieldIterator.isRoutableKeyType((byte) 0x35));
            System.out.println("DBK1_POSITIVE_CONTROL_POINT_QUERIES_DELTA="
                + positivePointQueries);
            System.out.println("DBK1_UNSUPPORTED_DELTA=" + unsupported);
            System.out.println("DBK1_SERVED_ROWS_DELTA=" + served);
            System.out.println("DBK1_POINT_QUERIES_DELTA=" + pointQueries);
            System.out.println("DBK1_FALLBACK_WARNINGS_DELTA=" + fallbacks);
            System.out.println("DBK1_BREAKDOWN_BEGIN");
            System.out.print(NativeIndexFieldIterator.unsupportedBreakdown());
            System.out.println("DBK1_BREAKDOWN_END");

            assertFalse("0x35 must not be routable",
                NativeIndexFieldIterator.isRoutableKeyType((byte) 0x35));
            assertTrue("positive control failed: a routable 0x33 point query did not "
                + "reach the kernel; the 24/24 green would be vacuous",
                positivePointQueries >= 1);
            assertEquals("0x35 point query must be refused exactly once",
                1, unsupported);
            assertEquals("0x35 must not serve native rows", 0, served);
            assertEquals("0x35 must not answer a native point query", 0, pointQueries);
            assertEquals("0x35 must be refused by the key-order gate, "
                + "not by a kernel failure", 0, fallbacks);
            String breakdown = NativeIndexFieldIterator.unsupportedBreakdown();
            assertTrue("breakdown must attribute the refusal to key order: " + breakdown,
                breakdown.contains("key_order_unmapped"));
            assertTrue("breakdown must name dbk1bin#0: " + breakdown,
                breakdown.contains("dbk1bin#0 reason=key_order_unmapped"));
        }
        finally {
            dbh.close();
            if (saved == null) {
                System.clearProperty(NativeIndexFieldIterator.ENABLED_PROPERTY);
            }
            else {
                System.setProperty(NativeIndexFieldIterator.ENABLED_PROPERTY, saved);
            }
        }
    }
}
