package fixture;

/** Final statics a `<clinit>` computes after an operation the frontend does not model. */
public final class Folded {
    private static final String HOME = System.getProperty("java.home");
    private static final int[] TABLE = {3, 1, 4, 1, 5, 9, 2, 6};
    static final int BITS = 1 + log2(highestBit(30000000));
    static final long MASK = (1L << BITS) - 1L;
    static final double SCALE = 1.0 / BITS;
    static final int FROM_TABLE = TABLE[BITS & 7] * 10;

    private Folded() {}

    private static int highestBit(int value) {
        int bit = 1;
        while (bit < value) {
            bit <<= 1;
        }
        return bit;
    }

    private static int log2(int value) {
        int log = 0;
        while ((value >>>= 1) != 0) {
            log++;
        }
        return log;
    }

    public static long pack(int x, int z) {
        return ((long) x & MASK) << BITS | (long) z & MASK;
    }

    public static int unpackX(long packed) {
        return (int) (packed << 64 - 2 * BITS >> 64 - BITS);
    }

    public static int home() {
        return HOME == null ? -1 : HOME.length();
    }

    public static double scaled(int value) {
        return value * SCALE + FROM_TABLE;
    }
}
