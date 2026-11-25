package fixture;

import java.util.Objects;

public final class Checks {
    static final class Point {
        final int x;
        final int y;
        Point(int x, int y) { this.x = Objects.requireNonNull(Integer.valueOf(x)); this.y = y; }
        @Override
        public boolean equals(Object other) {
            return other instanceof Point p && p.x == x && p.y == y;
        }
        @Override
        public int hashCode() { return Objects.hash(x, y); }
    }

    /** Throws NullPointerException when n is odd. */
    public static int checked(int n) {
        Integer value = (n & 1) == 0 ? n : null;
        return Objects.requireNonNull(value) + 1;
    }

    /** Throws NullPointerException when n is odd, with a message. */
    public static int checkedMessage(int n) {
        String text = (n & 1) == 0 ? "a" + n : null;
        return Objects.requireNonNull(text, "text").length();
    }

    /** `Objects.equals` with nulls, boxes, strings and an overriding class. */
    public static int sameObjects(int n) {
        Integer a = (n & 1) == 0 ? null : n;
        Integer b = (n & 2) == 0 ? null : n;
        int total = (Objects.equals(a, b) ? 1 : 0) + (Objects.equals("x" + n, "x" + n) ? 2 : 0);
        total += Objects.equals(new Point(n, 1), new Point(n, (n & 4) >> 2)) ? 4 : 0;
        total += Objects.equals(null, null) ? 8 : 0;
        return total;
    }

    /** `Objects.hashCode` and `Objects.hash` with nulls and overriding classes. */
    public static int hashedObjects(int n) {
        Integer a = (n & 1) == 0 ? null : n;
        return Objects.hashCode(a) * 31 + Objects.hash(a, "k" + n, new Point(n, 2), (long) n)
            + Objects.hash() + new Point(n, -n).hashCode();
    }
}
