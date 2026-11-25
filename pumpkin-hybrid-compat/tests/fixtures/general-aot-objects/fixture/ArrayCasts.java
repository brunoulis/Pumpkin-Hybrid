package fixture;

public final class ArrayCasts {
    private static Object pick(int n) {
        return switch (n & 3) {
            case 0 -> new int[] {n};
            case 1 -> new long[] {n};
            case 2 -> new String[] {"a"};
            default -> null;
        };
    }

    /** `instanceof` of primitive arrays and `Object[]`, `null` included. */
    public static int arrayKinds(int n) {
        Object o = pick(n);
        int r = 0;
        if (o instanceof int[] a) r += a[0] + 1;
        if (o instanceof long[]) r += 10;
        if (o instanceof Object[]) r += 100;
        if (o instanceof boolean[]) r += 1000;
        return r;
    }

    /** A cast to the wrong primitive array is a ClassCastException. */
    public static int arrayCastFails(int n) {
        Object o = (n & 1) == 0 ? new int[2] : new double[2];
        return ((int[]) o).length;
    }

    /** An array of arrays does not record its element class: the module reports it. */
    public static int nestedCast(int n) {
        Object o = new int[n & 3][];
        return ((int[][]) o).length;
    }
}
