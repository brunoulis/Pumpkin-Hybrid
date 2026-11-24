package fixture;

public final class Boxes {
    /** The JDK caches -128..127: equal small values are the same object, large ones are not. */
    public static int identity(int n) {
        Integer a = n, b = n;
        Long c = (long) n, d = (long) n;
        Character e = (char) n, f = (char) n;
        Short g = (short) n, h = (short) n;
        return (a == b ? 1 : 0) | (c == d ? 2 : 0) | (e == f ? 4 : 0) | (g == h ? 8 : 0)
            | (a.equals(b) ? 16 : 0) | (c.equals(a) ? 32 : 0);
    }

    public static int floats(double x, float y) {
        Double a = x, b = x;
        Float c = y, d = y;
        Double zero = 0.0, minus = -0.0;
        return (a.equals(b) ? 1 : 0) | (c.equals(d) ? 2 : 0) | (zero.equals(minus) ? 4 : 0)
            | (a == b ? 8 : 0);
    }

    public static int hashes(int i, long l, double d, float f, boolean z, char c) {
        Integer a = i;
        Long b = l;
        Double e = d;
        Float g = f;
        Boolean h = z;
        Character k = c;
        return a.hashCode() * 31 ^ b.hashCode() * 17 ^ e.hashCode() * 7 ^ g.hashCode() * 3 ^ h.hashCode() ^ k.hashCode();
    }

    public static long numbers(double d, int i) {
        Double a = d;
        Integer b = i;
        Number n = (i & 1) == 0 ? a : b;
        return a.intValue() + a.longValue() * 3 + b.byteValue() * 5 + b.shortValue() * 7
            + (long) b.doubleValue() + (long) a.floatValue() + (n instanceof Double ? 1000 : 0);
    }

    public static boolean flags(boolean z) {
        Boolean b = z;
        return b == Boolean.TRUE && b.booleanValue() && !Boolean.FALSE.booleanValue();
    }

    /** Throws NullPointerException when n is odd: unboxing null. */
    public static int unboxed(int n) {
        Integer value = (n & 1) == 0 ? Integer.valueOf(n) : null;
        return value + 1;
    }

    public static long summed(int n) {
        Long total = 0L;
        for (int i = 0; i < (n & 63); i++) total += i * (long) n;
        return total;
    }
}
