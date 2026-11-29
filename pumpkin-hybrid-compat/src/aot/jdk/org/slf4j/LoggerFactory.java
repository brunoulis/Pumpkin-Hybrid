/*
 * slf4j's `LoggerFactory` for Minecraft's own classes and their libraries: the logger that drops
 * its messages, as `LogUtils.getLogger` gives. Compiled into `library/` with `Logger.java` and
 * `com/mojang/logging/LogUtils.java`.
 */
package org.slf4j;

public final class LoggerFactory {
    private LoggerFactory() {}

    public static Logger getLogger(Class<?> owner) {
        return com.mojang.logging.LogUtils.getLogger();
    }

    public static Logger getLogger(String name) {
        return com.mojang.logging.LogUtils.getLogger();
    }
}
