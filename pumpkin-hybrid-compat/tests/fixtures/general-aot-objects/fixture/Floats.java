package fixture;

/** `Float.parseFloat`, which rounds once to a float; -1 for `NumberFormatException`. */
public final class Floats {
    private Floats() {}

    public static int parse(int which) {
        String[] texts = {
            "1.5", "-0.0", " 3.4028235E38 ", "3.4028236E38", "1.17549435E-38", "1e-46", "0x1.8p1",
            "NaN", "-Infinity", "2.5f", "1.0000000596046448", "1.00000006", "abc", "", "1e", ".5",
            "16777217", "0.1", "7.006492321624085e-46",
        };
        try {
            return Float.floatToIntBits(Float.parseFloat(texts[Math.floorMod(which, texts.length)]));
        } catch (NumberFormatException e) {
            return -1;
        }
    }
}
