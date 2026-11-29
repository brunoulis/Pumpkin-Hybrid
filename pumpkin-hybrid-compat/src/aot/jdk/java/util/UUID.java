/*
 * The general frontend's `java.util.UUID`: its two halves, the canonical text and the JDK's
 * equality, hash and order. `randomUUID`, `nameUUIDFromBytes` and `fromString` are left out, so
 * calls to them stay unmodelled. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.util;

public final class UUID implements Comparable<UUID> {
    private final long mostSigBits;
    private final long leastSigBits;

    public UUID(long mostSigBits, long leastSigBits) {
        this.mostSigBits = mostSigBits;
        this.leastSigBits = leastSigBits;
    }

    public long getMostSignificantBits() {
        return mostSigBits;
    }

    public long getLeastSignificantBits() {
        return leastSigBits;
    }

    public int version() {
        return (int) ((mostSigBits >> 12) & 0x0f);
    }

    private static void hex(char[] out, int at, long value, int digits) {
        for (int i = digits - 1; i >= 0; i--) {
            out[at + i] = Character.forDigit((int) (value & 0xf), 16);
            value >>>= 4;
        }
    }

    public String toString() {
        char[] out = new char[36];
        hex(out, 0, mostSigBits >>> 32, 8);
        out[8] = '-';
        hex(out, 9, mostSigBits >>> 16, 4);
        out[13] = '-';
        hex(out, 14, mostSigBits, 4);
        out[18] = '-';
        hex(out, 19, leastSigBits >>> 48, 4);
        out[23] = '-';
        hex(out, 24, leastSigBits, 12);
        return new String(out);
    }

    public int hashCode() {
        long hilo = mostSigBits ^ leastSigBits;
        return ((int) (hilo >> 32)) ^ (int) hilo;
    }

    public boolean equals(Object other) {
        if (!(other instanceof UUID id)) {
            return false;
        }
        return mostSigBits == id.mostSigBits && leastSigBits == id.leastSigBits;
    }

    public int compareTo(UUID other) {
        int mostSigBits = Long.compare(this.mostSigBits, other.mostSigBits);
        return mostSigBits != 0 ? mostSigBits : Long.compare(this.leastSigBits, other.leastSigBits);
    }
}
