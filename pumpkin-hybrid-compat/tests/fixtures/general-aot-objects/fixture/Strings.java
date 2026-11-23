package fixture;

public final class Strings {
    private static String word(int n) {
        switch (n & 3) {
            case 0: return "alpha";
            case 1: return "beta";
            case 2: return "gamma ñandú";
            default: return null;
        }
    }

    public static int literal(int n) {
        String s = word(n);
        return s.length() * 1000 + s.hashCode() % 997 + (s.isEmpty() ? 1 : 0);
    }

    /** Throws NullPointerException for the null word and StringIndexOutOfBoundsException past the end. */
    public static int at(int n, int i) {
        return word(n).charAt(i);
    }

    public static boolean interned(int n) {
        return word(n) == word(n + 4);
    }

    public static int command(int n) {
        String s = "go" + (n & 3);
        switch (s) {
            case "go0": return 10;
            case "go1": return 11;
            case "go2": return 12;
            default: return s.equals("go3") ? 13 : -1;
        }
    }

    public static int concat(int a, long b, char c, boolean z) {
        String s = "a=" + a + ", b=" + b + ", c=" + c + ", z=" + z + ", w=" + word(a) + ".";
        return s.hashCode() ^ s.length();
    }

    public static boolean copies(int a) {
        String x = "n" + a;
        String y = "n" + a;
        return x.equals(y) && x != y && !x.equals(null) && !x.equals("m" + a);
    }

    public static int extremes(long v) {
        String s = "" + Long.MIN_VALUE + "|" + Integer.MIN_VALUE + "|" + v + "|" + (int) v;
        return s.hashCode() + s.length() * 7;
    }
}
