// `Integer.parseInt`, `Double.parseDouble`, `String.split(String, int)` and
// `StringBuilder.isEmpty` of the general frontend against the JVM: numbers.py writes the
// cases, `aot-general-run` and `Oracle.java` run them and `compare.py` compares.
public class NumbersCheck {
    public static int parseInt(String s) {
        return Integer.parseInt(s);
    }

    public static double parseDouble(String s) {
        return Double.parseDouble(s);
    }

    /** The parts of `split`, as their count and a hash of each one in order. */
    public static long split(String s, String regex, int limit) {
        String[] parts = s.split(regex, limit);
        long hash = parts.length;
        for (String part : parts) {
            hash = hash * 1_000_003 + part.hashCode() * 31L + part.length();
        }
        return hash;
    }

    public static boolean builderEmpty(String s) {
        StringBuilder builder = new StringBuilder();
        builder.append(s);
        return builder.isEmpty();
    }
}
