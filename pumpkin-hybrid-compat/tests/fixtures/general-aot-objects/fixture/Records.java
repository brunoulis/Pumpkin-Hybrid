package fixture;

public final class Records {
    record Point(int x, long y) {}
    record Mixed(boolean flag, char letter, byte small, short middle, float ratio, double weight, String name, Point at) {}
    record Empty() {}

    private static double weight(int n) {
        return switch (n & 3) { case 0 -> 1.5; case 1 -> Double.NaN; case 2 -> -0.0; default -> 0.0; };
    }

    private static Mixed make(int n) {
        return new Mixed((n & 1) == 1, (char) ('a' + (n & 7)), (byte) n, (short) (n * 300), n / 3.0f, weight(n),
            (n & 2) == 0 ? "p" + n : null, (n & 4) == 0 ? new Point(n, n * 1_000_000_007L) : null);
    }

    public static int recordText(int n) {
        return make(n).toString().hashCode() + new Point(n, -n).toString().length();
    }

    public static int recordHash(int n) {
        return make(n).hashCode() * 31 + new Point(n, n).hashCode();
    }

    /** Equal components, NaN and -0.0 as `Double.compare`, and a record of another class. */
    public static int recordEquals(int a, int b) {
        Object other = (b & 8) == 0 ? make(b) : new Point(a, b);
        return (make(a).equals(make(a)) ? 1 : 0) + (make(a).equals(other) ? 2 : 0)
            + (make(a).equals(null) ? 4 : 0) + (new Point(a, b).equals(new Point(a, b)) ? 8 : 0);
    }

    public static int emptyRecord(int n) {
        return new Empty().toString().length() * 100 + new Empty().hashCode() + (new Empty().equals(new Empty()) ? n : -n);
    }
}
