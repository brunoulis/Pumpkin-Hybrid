/*
 * Guava's `Splitter` for the general frontend: `on` a literal separator, and `onPattern` for
 * "\r?\n" or a pattern without metacharacters; `split` and `splitToList` as Guava's, keeping
 * empty parts and not trimming. Any other pattern is refused. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/common/base/Splitter.java
 */
package com.google.common.base;

import java.util.ArrayList;
import java.util.List;

public final class Splitter {
    /** The separator, or `null` for "\r?\n". */
    private final String separator;

    private Splitter(String separator) {
        this.separator = separator;
    }

    public static Splitter on(char separator) {
        return new Splitter(String.valueOf(separator));
    }

    public static Splitter on(String separator) {
        if (separator.isEmpty()) {
            throw new IllegalArgumentException("The separator may not be the empty string.");
        }
        return new Splitter(separator);
    }

    public static Splitter onPattern(String pattern) {
        if (pattern.equals("\r?\n")) {
            return new Splitter(null);
        }
        for (int i = 0; i < pattern.length(); i++) {
            if ("\\[](){}.*+?^$|".indexOf(pattern.charAt(i)) >= 0) {
                // Unmodelled: the call reports `UNSUPPORTED`.
                Runtime.getRuntime();
            }
        }
        return on(pattern);
    }

    public Iterable<String> split(CharSequence sequence) {
        return splitToList(sequence);
    }

    public List<String> splitToList(CharSequence sequence) {
        if (!(sequence instanceof String text)) {
            // Unmodelled: the call reports `UNSUPPORTED`.
            Runtime.getRuntime();
            return new ArrayList<>();
        }
        List<String> parts = new ArrayList<>();
        int start = 0;
        int at = 0;
        while (at <= text.length()) {
            int end;
            int next;
            if (separator == null) {
                int newline = text.indexOf('\n', at);
                if (newline < 0) {
                    break;
                }
                end = newline > start && text.charAt(newline - 1) == '\r' ? newline - 1 : newline;
                next = newline + 1;
            } else {
                int found = text.indexOf(separator, at);
                if (found < 0) {
                    break;
                }
                end = found;
                next = found + separator.length();
            }
            parts.add(text.substring(start, end));
            start = next;
            at = next;
        }
        parts.add(text.substring(start));
        return parts;
    }
}
