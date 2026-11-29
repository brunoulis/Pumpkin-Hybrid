/*
 * The general frontend's slf4j `Logger` for Minecraft's own classes: what they log is no result
 * a method returns, so every message is dropped. `is*Enabled` and the `Marker` overloads stay
 * unmodelled. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/slf4j/Logger.java src/aot/jdk/com/mojang/logging/LogUtils.java
 */
package org.slf4j;

public interface Logger {
    default void trace(String message) {}

    default void trace(String format, Object argument) {}

    default void trace(String format, Object first, Object second) {}

    default void trace(String format, Object... arguments) {}

    default void trace(String message, Throwable thrown) {}

    default void debug(String message) {}

    default void debug(String format, Object argument) {}

    default void debug(String format, Object first, Object second) {}

    default void debug(String format, Object... arguments) {}

    default void debug(String message, Throwable thrown) {}

    default void info(String message) {}

    default void info(String format, Object argument) {}

    default void info(String format, Object first, Object second) {}

    default void info(String format, Object... arguments) {}

    default void info(String message, Throwable thrown) {}

    default void warn(String message) {}

    default void warn(String format, Object argument) {}

    default void warn(String format, Object first, Object second) {}

    default void warn(String format, Object... arguments) {}

    default void warn(String message, Throwable thrown) {}

    default void error(String message) {}

    default void error(String format, Object argument) {}

    default void error(String format, Object first, Object second) {}

    default void error(String format, Object... arguments) {}

    default void error(String message, Throwable thrown) {}
}
