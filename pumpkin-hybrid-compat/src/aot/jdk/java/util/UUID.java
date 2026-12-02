/*
 * The general frontend's `java.util.UUID`: its two halves, the canonical text and the JDK's
 * equality, hash and order, `fromString`, and `randomUUID` from a generator seeded with the
 * clock. `nameUUIDFromBytes` is left out, so calls to it stay unmodelled. Compiled into
 * `library/` by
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

    private static void hex(StringBuilder out, long value, int digits) {
        for (int i = digits - 1; i >= 0; i--) {
            int digit = (int) ((value >>> (i * 4)) & 0xf);
            out.append((char) (digit < 10 ? '0' + digit : 'a' + digit - 10));
        }
    }

    public String toString() {
        StringBuilder out = new StringBuilder(36);
        hex(out, mostSigBits >>> 32, 8);
        out.append('-');
        hex(out, mostSigBits >>> 16, 4);
        out.append('-');
        hex(out, mostSigBits, 4);
        out.append('-');
        hex(out, leastSigBits >>> 48, 4);
        out.append('-');
        hex(out, leastSigBits, 12);
        return out.toString();
    }

    /** A version 4 UUID. shortcut: from a generator seeded with the clock, not a secure one. */
    public static UUID randomUUID() {
        Random random = new Random(System.nanoTime());
        long most = (random.nextLong() & ~0xf000L) | 0x4000L;
        long least = (random.nextLong() & 0x3fffffffffffffffL) | 0x8000000000000000L;
        return new UUID(most, least);
    }

    /** The JDK's parse of the five dash-separated hex fields. */
    public static UUID fromString(String name) {
        int length = name.length();
        if (length > 36) {
            throw new IllegalArgumentException("UUID string too large");
        }
        int dash1 = name.indexOf('-', 0);
        int dash2 = name.indexOf('-', dash1 + 1);
        int dash3 = name.indexOf('-', dash2 + 1);
        int dash4 = name.indexOf('-', dash3 + 1);
        int dash5 = name.indexOf('-', dash4 + 1);
        if (dash4 < 0 || dash5 >= 0) {
            throw new IllegalArgumentException("Invalid UUID string: " + name);
        }
        long most = field(name, 0, dash1) & 0xffffffffL;
        most <<= 16;
        most |= field(name, dash1 + 1, dash2) & 0xffffL;
        most <<= 16;
        most |= field(name, dash2 + 1, dash3) & 0xffffL;
        long least = field(name, dash3 + 1, dash4) & 0xffffL;
        least <<= 48;
        least |= field(name, dash4 + 1, length) & 0xffffffffffffL;
        return new UUID(most, least);
    }

    private static long field(String name, int start, int end) {
        if (start >= end) {
            throw new NumberFormatException("Error at index 0 in: \"" + name.substring(start, end) + "\"");
        }
        long value = 0;
        for (int i = start; i < end; i++) {
            char c = name.charAt(i);
            int digit = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1;
            if (digit < 0) {
                throw new NumberFormatException("Error at index " + (i - start) + " in: \"" + name.substring(start, end) + "\"");
            }
            value = (value << 4) | digit;
        }
        return value;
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
