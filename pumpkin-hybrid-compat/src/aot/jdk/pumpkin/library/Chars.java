/*
 * `Character.isWhitespace(char)` and `String.join` for a mod's classes, as the JDK defines them;
 * calls to them become calls to these. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Chars.java
 */
package pumpkin.library;

import java.util.Objects;

public final class Chars {
    private Chars() {}

    /** Unicode's space, line and paragraph separators but the no-break ones, and the ASCII controls Java counts. */
    public static boolean isWhitespace(char c) {
        return (c >= 9 && c <= 13)
                || (c >= 0x1C && c <= 0x20)
                || c == 0x1680
                || (c >= 0x2000 && c <= 0x2006)
                || (c >= 0x2008 && c <= 0x200A)
                || c == 0x2028
                || c == 0x2029
                || c == 0x205F
                || c == 0x3000;
    }

    /** `Object.toString`, as `super.toString()` runs it: the class's name and `hashCode()` in hex. */
    public static String objectString(Object o) {
        return o.getClass().getName() + "@" + hex(o.hashCode());
    }

    /** `Integer.toHexString`: the unsigned value in lowercase hex. */
    public static String hex(int value) {
        if (value == 0) {
            return "0";
        }
        StringBuilder reversed = new StringBuilder();
        long rest = value & 0xFFFFFFFFL;
        while (rest != 0) {
            int digit = (int) (rest & 15);
            reversed.append((char) (digit < 10 ? '0' + digit : 'a' + digit - 10));
            rest >>>= 4;
        }
        StringBuilder out = new StringBuilder();
        for (int i = reversed.length() - 1; i >= 0; i--) {
            out.append(reversed.charAt(i));
        }
        return out.toString();
    }

    private static String text(CharSequence value) {
        return String.valueOf((Object) value);
    }

    public static String join(CharSequence delimiter, Iterable<?> elements) {
        Objects.requireNonNull(delimiter);
        Objects.requireNonNull(elements);
        String between = text(delimiter);
        StringBuilder out = new StringBuilder();
        boolean first = true;
        for (Object element : elements) {
            if (!first) {
                out.append(between);
            }
            first = false;
            out.append(String.valueOf(element));
        }
        return out.toString();
    }

    public static String join(CharSequence delimiter, CharSequence... elements) {
        Objects.requireNonNull(delimiter);
        Objects.requireNonNull(elements);
        String between = text(delimiter);
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < elements.length; i++) {
            if (i > 0) {
                out.append(between);
            }
            out.append(text(elements[i]));
        }
        return out.toString();
    }
}
