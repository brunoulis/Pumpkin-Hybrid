/*
 * The general frontend's `Class.cast` and `Class.isInstance`: calls to them in a mod's
 * classes become calls to these. `isInstance`'s body is the frontend's
 * (`mixins::class_casts`): it compares the class with each class literal of the JARs and
 * tests that class; any other class is unsupported.
 * Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Classes.java
 */
package pumpkin.library;

public final class Classes {
    private Classes() {}

    public static boolean isInstance(Class<?> type, Object value) {
        return unknown(type, value);
    }

    public static Object cast(Class<?> type, Object value) {
        if (value != null && !isInstance(type, value)) {
            throw new ClassCastException(
                    "Cannot cast " + value.getClass().getName() + " to " + type.getName());
        }
        return value;
    }

    /** A class with no literal in the JARs: no body, so unsupported. */
    private static native boolean unknown(Class<?> type, Object value);
}
