/*
 * Guava's `CharMatcher` for the general frontend: `javaLetterOrDigit`, `anyOf`, `or`,
 * `matches` and `matchesAllOf`, as Guava defines them; a `CharSequence` that is not a `String`
 * is refused. A JAR that brings Guava's own class compiles that one. Compiled into `library/`
 * with `CharMatcher$*.class` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/common/base/CharMatcher.java
 */
package com.google.common.base;

public abstract class CharMatcher {
    protected CharMatcher() {}

    public abstract boolean matches(char c);

    private static String text(CharSequence sequence) {
        if (sequence instanceof String string) {
            return string;
        }
        // Unmodelled: the call reports `UNSUPPORTED`.
        Runtime.getRuntime();
        return "";
    }

    public static CharMatcher javaLetterOrDigit() {
        return new LetterOrDigit();
    }

    public static CharMatcher anyOf(CharSequence sequence) {
        return new AnyOf(text(sequence));
    }

    public CharMatcher or(CharMatcher other) {
        if (other == null) {
            throw new NullPointerException();
        }
        return new Or(this, other);
    }

    public boolean matchesAllOf(CharSequence sequence) {
        String string = text(sequence);
        for (int i = string.length() - 1; i >= 0; i--) {
            if (!matches(string.charAt(i))) {
                return false;
            }
        }
        return true;
    }

    private static final class LetterOrDigit extends CharMatcher {
        @Override
        public boolean matches(char c) {
            return Character.isLetterOrDigit(c);
        }
    }

    private static final class AnyOf extends CharMatcher {
        private final String chars;

        AnyOf(String chars) {
            this.chars = chars;
        }

        @Override
        public boolean matches(char c) {
            return chars.indexOf(c) >= 0;
        }
    }

    private static final class Or extends CharMatcher {
        private final CharMatcher first;
        private final CharMatcher second;

        Or(CharMatcher first, CharMatcher second) {
            this.first = first;
            this.second = second;
        }

        @Override
        public boolean matches(char c) {
            return first.matches(c) || second.matches(c);
        }
    }
}
