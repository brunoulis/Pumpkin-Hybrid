package fixture;

/**
 * An initializer that meets an operation the frontend does not model (`Runtime.getRuntime`) after
 * storing some fields. A field stored once, before that point, reads as Java's; the others stay
 * refused.
 */
public final class PartialInit {
    private PartialInit() {}

    static final class Holder {
        static final int[] FIRST = {1, 2, 3};
        static int[] twice = {5};

        static {
            twice = new int[] {6};
        }

        static final Object LATER = Runtime.getRuntime();
        static final int[] AFTER = {4};
    }

    public static int first(int which) {
        return Holder.FIRST[Math.floorMod(which, 3)];
    }

    public static int twice(int which) {
        return Holder.twice[0] + which;
    }

    public static int after(int which) {
        return Holder.AFTER[0] + (Holder.LATER == null ? 0 : 10) + which;
    }
}
