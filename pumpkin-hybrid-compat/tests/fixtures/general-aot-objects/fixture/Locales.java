package fixture;

import java.util.Locale;

public final class Locales {
    private static final Locale CHOSEN = Locale.ROOT;

    private static String word(int n) {
        return switch (n & 3) { case 0 -> "MiXeD" + n; case 1 -> "lower"; case 2 -> "UPPER"; default -> ""; };
    }

    public static int rootCase(int n) {
        String s = word(n);
        return s.toLowerCase(Locale.ROOT).hashCode() * 31 + s.toUpperCase(CHOSEN).hashCode()
            + (s.toLowerCase(Locale.ROOT) == s ? 1 : 0);
    }

    public static int localeCase(int n) {
        Locale locale = switch (n & 3) { case 0 -> Locale.ENGLISH; case 1 -> Locale.US; case 2 -> Locale.UK; default -> Locale.ROOT; };
        return word(n >> 2).toUpperCase(locale).hashCode();
    }

    /** Throws NullPointerException for a null locale. */
    public static int nullLocale(int n) {
        return word(n).toLowerCase((n & 1) == 0 ? Locale.ROOT : null).length();
    }

    public static int sameLocale(int n) {
        Locale a = (n & 1) == 0 ? Locale.ENGLISH : Locale.ROOT;
        return (a == Locale.ROOT ? 1 : 0) + (Locale.US == Locale.US ? 2 : 0);
    }
}
