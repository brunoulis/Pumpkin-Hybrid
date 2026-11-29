/*
 * The general frontend's `java.util.StringJoiner`, as the JDK's, for a JAR compiled against the
 * server's classes; an element that is a `CharSequence` other than a string is unsupported.
 * Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.util;

public final class StringJoiner {
    private final String prefix;
    private final String delimiter;
    private final String suffix;
    private StringBuilder joined;
    private String emptyValue;

    public StringJoiner(CharSequence delimiter) {
        this(delimiter, "", "");
    }

    public StringJoiner(CharSequence delimiter, CharSequence prefix, CharSequence suffix) {
        Objects.requireNonNull(prefix, "The prefix must not be null");
        Objects.requireNonNull(delimiter, "The delimiter must not be null");
        Objects.requireNonNull(suffix, "The suffix must not be null");
        this.prefix = text(prefix);
        this.delimiter = text(delimiter);
        this.suffix = text(suffix);
    }

    private static String text(CharSequence value) {
        if (value == null) {
            return "null";
        }
        if (value instanceof String s) {
            return s;
        }
        return unsupported();
    }

    /** No body: a `CharSequence` the frontend does not model. */
    private static native String unsupported();

    public StringJoiner setEmptyValue(CharSequence emptyValue) {
        this.emptyValue = text(Objects.requireNonNull(emptyValue, "The empty value must not be null"));
        return this;
    }

    public StringJoiner add(CharSequence newElement) {
        String element = text(newElement);
        if (joined == null) {
            joined = new StringBuilder();
        } else {
            joined.append(delimiter);
        }
        joined.append(element);
        return this;
    }

    public int length() {
        if (joined == null) {
            return emptyValue != null ? emptyValue.length() : prefix.length() + suffix.length();
        }
        return prefix.length() + joined.length() + suffix.length();
    }

    @Override
    public String toString() {
        if (joined == null) {
            return emptyValue != null ? emptyValue : prefix + suffix;
        }
        return prefix + joined.toString() + suffix;
    }
}
