/*
 * The commons-lang3 `StringUtils` methods Minecraft's and mods' classes call, as the library
 * writes them, over strings: another `CharSequence` is unsupported. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/apache/commons/lang3/StringUtils.java src/aot/jdk/org/apache/commons/lang3/math/NumberUtils.java
 */
package org.apache.commons.lang3;

public final class StringUtils {
    private StringUtils() {}

    /** No body: a `CharSequence` the frontend does not model. */
    private static native String unsupported();

    private static String text(CharSequence value) {
        if (value == null || value instanceof String) {
            return (String) value;
        }
        return unsupported();
    }

    public static boolean isEmpty(CharSequence text) {
        // A `String` without an interface call; any other `CharSequence` as the library does.
        if (text instanceof String string) {
            return string.isEmpty();
        }
        return text == null || text.length() == 0;
    }

    public static CharSequence defaultIfEmpty(CharSequence str, CharSequence defaultStr) {
        return isEmpty(str) ? defaultStr : str;
    }

    public static String removeStart(String str, String remove) {
        if (isEmpty(str) || isEmpty(remove)) {
            return str;
        }
        return str.startsWith(remove) ? str.substring(remove.length()) : str;
    }

    public static String unwrap(String str, String wrapToken) {
        if (isEmpty(str) || isEmpty(wrapToken) || str.length() < 2 * wrapToken.length()) {
            return str;
        }
        if (str.startsWith(wrapToken) && str.endsWith(wrapToken)) {
            return str.substring(wrapToken.length(), str.lastIndexOf(wrapToken));
        }
        return str;
    }

    private static boolean startsWith(String str, String prefix) {
        if (str == null || prefix == null) {
            return str == prefix;
        }
        return prefix.length() <= str.length() && str.startsWith(prefix);
    }

    private static boolean endsWith(String str, String suffix) {
        if (str == null || suffix == null) {
            return str == suffix;
        }
        return suffix.length() <= str.length() && str.endsWith(suffix);
    }

    public static boolean startsWithAny(CharSequence sequence, CharSequence... searchStrings) {
        if (isEmpty(sequence) || searchStrings == null || searchStrings.length == 0) {
            return false;
        }
        for (CharSequence search : searchStrings) {
            if (startsWith(text(sequence), text(search))) {
                return true;
            }
        }
        return false;
    }

    public static boolean endsWithAny(CharSequence sequence, CharSequence... searchStrings) {
        if (isEmpty(sequence) || searchStrings == null || searchStrings.length == 0) {
            return false;
        }
        for (CharSequence search : searchStrings) {
            if (endsWith(text(sequence), text(search))) {
                return true;
            }
        }
        return false;
    }

    public static boolean containsAny(CharSequence cs, CharSequence... searchCharSequences) {
        if (isEmpty(cs) || searchCharSequences == null || searchCharSequences.length == 0) {
            return false;
        }
        for (CharSequence search : searchCharSequences) {
            String found = text(search);
            if (found != null && text(cs).contains(found)) {
                return true;
            }
        }
        return false;
    }
}
