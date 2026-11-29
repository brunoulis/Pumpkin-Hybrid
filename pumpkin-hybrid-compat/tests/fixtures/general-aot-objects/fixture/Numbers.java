package fixture;

/** `Number`'s conversions on each numeric box, as a bounds helper reads them. */
public final class Numbers {
    private Numbers() {}

    private static Number pick(int which, int value) {
        switch (Math.floorMod(which, 6)) {
            case 0: return Integer.valueOf(value);
            case 1: return Long.valueOf(value * 3_000_000_000L);
            case 2: return Double.valueOf(value / 3.0);
            case 3: return Float.valueOf(value * 1.5f);
            case 4: return Short.valueOf((short) value);
            default: return Byte.valueOf((byte) value);
        }
    }

    public static int asInt(int which, int value) {
        return pick(which, value).intValue();
    }

    public static long asLong(int which, int value) {
        return pick(which, value).longValue();
    }

    public static double asDouble(int which, int value) {
        return pick(which, value).doubleValue();
    }

    public static int asByte(int which, int value) {
        return pick(which, value).byteValue();
    }
}
