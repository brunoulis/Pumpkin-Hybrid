/*
 * The general frontend's enum reflection: `Class.getEnumConstants` and
 * `Enum.getDeclaringClass` become calls to these, whose bodies the frontend writes for the
 * JAR's own enums (`mixins::enum_reflection`). These bodies are what a JAR without enums gets.
 * Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Enums.java
 */
package pumpkin.library;

public final class Enums {
    private Enums() {}

    /** The constants of `type` when it is an enum, as `values()` gives them; else `null`. */
    public static Object[] constants(Class<?> type) {
        return null;
    }

    /** The enum of a constant, whose class may be its own body's. */
    public static Class<?> declaring(Enum<?> constant) {
        return constant.getClass();
    }
}
