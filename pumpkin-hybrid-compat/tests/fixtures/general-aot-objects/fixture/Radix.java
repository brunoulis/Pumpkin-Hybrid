package fixture;

/** `Integer.parseInt` with a radix, valid and invalid; -1 for `NumberFormatException`. */
public final class Radix {
    private Radix() {}

    public static int parse(int which, int radix) {
        String[] texts = {
            "ff", "-FF", "+7f", "zz", "10", "-2147483648", "2147483647", "80000000", "-",
            "", "12a", "１０", "ｆｆ", "0", "-0", "٣٤", "7fffffff",
        };
        try {
            return Integer.parseInt(texts[Math.floorMod(which, texts.length)], radix);
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    public static int nullText(int radix) {
        try {
            return Integer.parseInt(null, radix);
        } catch (NumberFormatException e) {
            return -1;
        }
    }
}
