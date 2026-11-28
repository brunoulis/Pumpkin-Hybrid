package fixture;

public final class StringOps {
    private static String word(int n) {
        return switch (n & 7) {
            case 0 -> "";
            case 1 -> "abc";
            case 2 -> "ab";
            case 3 -> "bcab";
            case 4 -> " a b ";
            case 5 -> "\t x　";
            case 6 -> "ABcd";
            default -> "abcabc😀c";
        };
    }

    public static int prefixes(int n) {
        String s = word(n), p = word(n >> 3);
        return (s.startsWith(p) ? 1 : 0) + (s.endsWith(p) ? 2 : 0) + (s.startsWith(p, (n >> 6) % 5 - 1) ? 4 : 0)
            + (s.contains(p) ? 8 : 0);
    }

    public static int searches(int n) {
        String s = word(n), p = word(n >> 3);
        return s.indexOf(p) * 1000 + s.indexOf(p, (n >> 6) % 9 - 2) * 10 + s.lastIndexOf(p);
    }

    public static int lastSearches(int n) {
        return word(n).lastIndexOf(word(n >> 3)) + 100 * word(n).lastIndexOf('c');
    }

    public static int charSearches(int n) {
        String s = word(n);
        int ch = switch ((n >> 3) & 3) { case 0 -> 'a'; case 1 -> 'c'; case 2 -> 0x1F600; default -> -5; };
        return s.indexOf(ch) * 1000 + s.indexOf(ch, (n >> 5) % 7 - 1) * 10 + s.lastIndexOf(ch) + 3;
    }

    public static int compared(int n) {
        return word(n).compareTo(word(n >> 3));
    }

    public static int ignoringCase(int n) {
        String a = word(n), b = (n & 64) == 0 ? word(n >> 3) : word(n).toUpperCase();
        return (a.equalsIgnoreCase(b) ? 1 : 0) + ("x".equalsIgnoreCase(null) ? 2 : 0);
    }

    public static int blanks(int n) {
        return (word(n).isBlank() ? 1 : 0) + ("  \n".isBlank() ? 2 : 0) + (" ".isBlank() ? 4 : 0);
    }

    public static int pieces(int n) {
        String s = word(n);
        int at = Math.min(s.length(), (n >> 3) & 3);
        return (s.substring(at) + "|" + s.substring(0, at) + "|" + s.substring(at, s.length())).hashCode()
            + (s.substring(0) == s ? 1 : 0);
    }

    /** Throws StringIndexOutOfBoundsException. */
    public static int badPiece(int n) {
        return word(n).substring((n >> 3) % 5 - 1, 2).length();
    }

    public static int trimmed(int n) {
        String s = word(n);
        return s.trim().hashCode() * 31 + s.strip().hashCode() + (s.trim() == s ? 1 : 0);
    }

    public static int cased(int n) {
        String s = word(n & 3) + (n & 64);
        return s.toUpperCase().hashCode() * 7 + s.toLowerCase().hashCode() + (s.toLowerCase() == s ? 1 : 0);
    }

    public static int replaced(int n) {
        String s = word(n);
        return s.replace('a', (char) ('x' + (n >> 3 & 1))).hashCode() + s.replace('q', 'r').length();
    }

    public static int replacedText(int n) {
        String s = word(n);
        String target = word(n >> 3);
        String replacement = (n & 64) == 0 ? "-" : "";
        String twice = s.replace("ab", "%s").replace("%s", "q");
        return s.replace(target, replacement).hashCode() * 31 + twice.hashCode()
            + (s.replace("zz", "y") == s ? 1 : 0);
    }

    /** Throws NullPointerException for a null replacement. */
    public static int nullReplacement(int n) {
        return "abc".replace("b", (n & 1) == 0 ? "x" : null).length();
    }

    public static int joinedText(int n) {
        return word(n).concat(word(n >> 3)).hashCode() + word(n).concat("").length();
    }

    public static int repeated(int n) {
        return word(n).repeat((n >> 3) & 3).hashCode();
    }

    /** Throws IllegalArgumentException for a negative count. */
    public static int badRepeat(int n) {
        return "ab".repeat((n & 1) == 0 ? 2 : -1).length();
    }

    public static int charArray(int n) {
        char[] units = word(n).toCharArray();
        int total = units.length;
        for (char unit : units) total = total * 31 + unit;
        return total;
    }

    /** Throws NullPointerException: a null prefix. */
    public static int nullPrefix(int n) {
        return word(n).startsWith((n & 1) == 0 ? "a" : null) ? 1 : 0;
    }
}
