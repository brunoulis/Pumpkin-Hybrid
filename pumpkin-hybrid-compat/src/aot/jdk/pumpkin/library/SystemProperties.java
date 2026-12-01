/*
 * `System.getProperty` for the general frontend: calls to it are rewritten to these. A key the
 * JVM defines at start (`java.*`, `os.*`, `user.*`, ...) or that a library may set has a value
 * this module cannot know, so it is refused; any other key is unset, as in a JVM started without
 * `-D`. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/SystemProperties.java
 */
package pumpkin.library;

public final class SystemProperties {
    private static final String[] DEFINED = {
        "file.", "java.", "jdk.", "line.", "native.", "os.", "path.", "stderr.", "stdin.",
        "stdout.", "sun.", "user.", "io.netty.", "log4j", "org.", "com.",
    };

    private SystemProperties() {}

    /** `System.lineSeparator()`: the platform's, Linux's. */
    public static String lineSeparator() {
        return "\n";
    }

    /** The separators of the server's platform, Linux; set by no `-D`. */
    private static String platform(String key) {
        return switch (key) {
            case "line.separator" -> "\n";
            case "file.separator" -> "/";
            case "path.separator" -> ":";
            default -> null;
        };
    }

    /**
     * For a mod in a running server, which may set any other property: only the platform's
     * separators, and the rest is refused.
     */
    public static String platformProperty(String key) {
        if (key == null) {
            throw new NullPointerException("key can't be null");
        }
        if (key.isEmpty()) {
            throw new IllegalArgumentException("key can't be empty");
        }
        String value = platform(key);
        if (value == null) {
            // Unmodelled: the call reports `UNSUPPORTED`.
            Runtime.getRuntime();
        }
        return value;
    }

    public static String platformProperty(String key, String otherwise) {
        String value = platformProperty(key);
        return value == null ? otherwise : value;
    }

    public static String getProperty(String key) {
        if (key == null) {
            throw new NullPointerException("key can't be null");
        }
        if (key.isEmpty()) {
            throw new IllegalArgumentException("key can't be empty");
        }
        String known = platform(key);
        if (known != null) {
            return known;
        }
        for (String prefix : DEFINED) {
            if (key.startsWith(prefix)) {
                // Unmodelled: the call reports `UNSUPPORTED`.
                Runtime.getRuntime();
            }
        }
        return null;
    }

    public static String getProperty(String key, String otherwise) {
        String value = getProperty(key);
        return value == null ? otherwise : value;
    }
}
