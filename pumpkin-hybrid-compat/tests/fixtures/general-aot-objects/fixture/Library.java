package fixture;

/** One method per library call, so a difference names its function. */
public final class Library {
    public static double floor(double x) { return Math.floor(x) + Math.ceil(x) * 3 + Math.rint(x) * 7; }
    public static long roundD(double x) { return Math.round(x); }
    public static int roundF(float x) { return Math.round(x); }
    public static double signum(double x) { return Math.signum(x); }
    public static float signumF(float x) { return Math.signum(x); }
    public static double nextUp(double x) { return Math.nextUp(x); }
    public static int toIntExact(long x) { return Math.toIntExact(x); }
    public static int floorModLI(long x, int y) { return Math.floorMod(x, y); }
    public static long floorDivLI(long x, int y) { return Math.floorDiv(x, y); }
    /** Throws IllegalArgumentException when lo > hi. */
    public static int clamp(long v, int lo, int hi) { return Math.clamp(v, lo, hi); }
    public static int exactI(int a, int b) { return Math.addExact(a, b) ^ Math.subtractExact(a, b) ^ Math.multiplyExact(a, b); }
    public static long exactL(long a, long b) { return Math.addExact(a, b) ^ Math.subtractExact(a, b) ^ Math.multiplyExact(a, b); }
    public static int classify(double d, float f) {
        return (Double.isNaN(d) ? 1 : 0) | (Double.isInfinite(d) ? 2 : 0) | (Double.isFinite(d) ? 4 : 0)
            | (Float.isNaN(f) ? 8 : 0) | (Float.isInfinite(f) ? 16 : 0) | (Float.isFinite(f) ? 32 : 0);
    }
    public static long bits(double d, float f) {
        return Double.doubleToRawLongBits(d) ^ Double.doubleToLongBits(d) * 31 ^ Float.floatToRawIntBits(f) ^ (long) Float.floatToIntBits(f) << 7;
    }
    public static double fromBits(long l, int i) { return Double.longBitsToDouble(l) + Float.intBitsToFloat(i); }
    public static int compareD(double a, double b) { return Double.compare(a, b); }
    public static int compareF(float a, float b) { return Float.compare(a, b); }
    public static int compareIL(int a, long b) { return Integer.compare(a, (int) b) * 3 + Long.compare(a, b); }
    public static int counts(int i, long l) {
        return Integer.signum(i) + Long.signum(l) * 3 + Integer.bitCount(i) * 5 + Long.bitCount(l) * 7
            + Integer.numberOfLeadingZeros(i) * 11 + Long.numberOfLeadingZeros(l) * 13
            + Integer.numberOfTrailingZeros(i) * 17 + Long.numberOfTrailingZeros(l) * 19;
    }
    public static int hashes(long l, double d, float f) { return Long.hashCode(l) ^ Double.hashCode(d) * 31 ^ Float.hashCode(f); }
    public static double arcs(double x) { return Math.asin(x) + Math.acos(x) * 3 + Math.atan(x) * 7; }
    public static double strictArcs(double x) { return StrictMath.asin(x) - StrictMath.acos(x) * 5 + StrictMath.atan(x * 1e3); }
    public static double angle(double x, double y) { return Math.atan(y / x) * 180 / Math.PI + Math.asin(Math.sin(0.0) + x / (1 + Math.abs(x))); }
}
