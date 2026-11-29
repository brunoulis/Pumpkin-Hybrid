/*
 * The commons-lang3 `Strings` the mods' classes call, `CS` and `CI`, as the library writes them,
 * over strings: another `CharSequence` is unsupported. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/apache/commons/lang3/Strings.java
 */
package org.apache.commons.lang3;

public final class Strings {
    public static final Strings CS = new Strings(false);
    public static final Strings CI = new Strings(true);

    private final boolean ignoreCase;

    private Strings(boolean ignoreCase) {
        this.ignoreCase = ignoreCase;
    }

    /** No body: a `CharSequence` the frontend does not model. */
    private static native String unsupported();

    private static String text(CharSequence value) {
        if (value == null || value instanceof String) {
            return (String) value;
        }
        return unsupported();
    }

    private static boolean isEmpty(String s) {
        return s == null || s.isEmpty();
    }

    /** `String.regionMatches`, as the JDK compares each char (and, ignoring case, its cases). */
    private boolean matches(String str, int from, String part) {
        for (int i = 0; i < part.length(); i++) {
            char a = str.charAt(from + i);
            char b = part.charAt(i);
            if (a == b) {
                continue;
            }
            if (!ignoreCase) {
                return false;
            }
            char upperA = Character.toUpperCase(a);
            char upperB = Character.toUpperCase(b);
            if (upperA != upperB && Character.toLowerCase(upperA) != Character.toLowerCase(upperB)) {
                return false;
            }
        }
        return true;
    }

    public String removeStart(String str, CharSequence remove) {
        String prefix = text(remove);
        if (isEmpty(str) || isEmpty(prefix)) {
            return str;
        }
        return prefix.length() <= str.length() && matches(str, 0, prefix) ? str.substring(prefix.length()) : str;
    }

    public String removeEnd(String str, CharSequence remove) {
        String suffix = text(remove);
        if (isEmpty(str) || isEmpty(suffix)) {
            return str;
        }
        int from = str.length() - suffix.length();
        return from >= 0 && matches(str, from, suffix)
                ? str.substring(0, from)
                : str;
    }
}
