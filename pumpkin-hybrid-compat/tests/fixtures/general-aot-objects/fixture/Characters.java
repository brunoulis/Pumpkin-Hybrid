package fixture;

/** `Character.isWhitespace(int)`, `Character.isSpaceChar(int)` and `Math.clamp`. */
public final class Characters {
    private Characters() {}

    public static int spaces(int codePoint) {
        return (Character.isWhitespace(codePoint) ? 1 : 0) | (Character.isSpaceChar(codePoint) ? 2 : 0);
    }

    public static int around(int base) {
        int found = 0;
        for (int point : new int[] {9, 13, 14, 27, 28, 31, 32, 0xa0, 0x1680, 0x2007, 0x200a, 0x200b, 0x2028, 0x202f, 0x205f, 0x3000, -1, 0x110000}) {
            found = found * 3 + spaces(point + base);
        }
        return found;
    }

    public static double clamp(double value, double min, double max) {
        return Math.clamp(value, min, max);
    }

    public static float clampFloat(float value, float min, float max) {
        return Math.clamp(value, min, max);
    }
}
