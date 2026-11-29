package fixture;

/**
 * An initializer that meets an operation the frontend does not model (`Runtime.getRuntime`) after
 * storing some fields. A field stored once, before that point, reads as Java's, unless it holds
 * an array or a collection the rest could fill; the others stay refused.
 */
public final class PartialInit {
    private PartialInit() {}

    static final class Point {
        final int x;
        final int y;

        Point(int x, int y) {
            this.x = x;
            this.y = y;
        }
    }

    static final class Holder {
        static final Point FIRST = new Point(2, 3);
        static final int[] FILLED = {1, 2, 3};
        static Point twice = new Point(5, 0);

        static {
            twice = new Point(6, 0);
        }

        static final Object LATER = Runtime.getRuntime();
        static final Point AFTER = new Point(4, 0);
    }

    public static int first(int which) {
        return Holder.FIRST.x * 10 + Holder.FIRST.y + which;
    }

    public static int filled(int which) {
        return Holder.FILLED[Math.floorMod(which, 3)];
    }

    public static int twice(int which) {
        return Holder.twice.x + which;
    }

    public static int after(int which) {
        return Holder.AFTER.x + (Holder.LATER == null ? 0 : 10) + which;
    }
}
