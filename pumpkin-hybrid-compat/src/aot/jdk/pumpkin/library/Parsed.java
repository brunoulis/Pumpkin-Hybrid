/*
 * `Integer.valueOf(String)` and its kin for a mod's classes, as the JDK writes them: the box of
 * the parsed value. Calls to them become calls to these. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Parsed.java
 */
package pumpkin.library;

public final class Parsed {
    private Parsed() {}

    public static Integer integer(String s) {
        return Integer.valueOf(Integer.parseInt(s));
    }

    public static Integer integer(String s, int radix) {
        return Integer.valueOf(Integer.parseInt(s, radix));
    }

    public static Double decimal(String s) {
        return Double.valueOf(Double.parseDouble(s));
    }

    public static Float single(String s) {
        return Float.valueOf(Float.parseFloat(s));
    }

    public static Boolean truth(String s) {
        return Boolean.valueOf(Boolean.parseBoolean(s));
    }

    /** `Long.parseLong(s)`, as the JDK parses it in base 10, its messages included. */
    public static long parseLong(String s) {
        if (s == null) {
            throw new NumberFormatException("Cannot parse null string: null");
        }
        int length = s.length();
        if (length == 0) {
            throw new NumberFormatException("For input string: \"\"");
        }
        int i = 0;
        boolean negative = false;
        long limit = -Long.MAX_VALUE;
        char first = s.charAt(0);
        if (first < '0') {
            if (first == '-') {
                negative = true;
                limit = Long.MIN_VALUE;
            } else if (first != '+') {
                throw new NumberFormatException("For input string: \"" + s + "\"");
            }
            if (length == 1) {
                throw new NumberFormatException("For input string: \"" + s + "\"");
            }
            i++;
        }
        long floor = limit / 10;
        long result = 0;
        while (i < length) {
            int digit = s.charAt(i++) - '0';
            if (digit < 0 || digit > 9 || result < floor) {
                throw new NumberFormatException("For input string: \"" + s + "\"");
            }
            result *= 10;
            if (result < limit + digit) {
                throw new NumberFormatException("For input string: \"" + s + "\"");
            }
            result -= digit;
        }
        return negative ? result : -result;
    }

    public static Long longBox(String s) {
        return Long.valueOf(parseLong(s));
    }
}
