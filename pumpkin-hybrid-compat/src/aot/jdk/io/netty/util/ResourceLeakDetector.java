/*
 * Netty's `ResourceLeakDetector` level for Minecraft's own classes: `SharedConstants` sets it,
 * and leak detection is no result a method returns. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/io/netty/util/ResourceLeakDetector.java
 */
package io.netty.util;

public final class ResourceLeakDetector {
    public enum Level {
        DISABLED,
        SIMPLE,
        ADVANCED,
        PARANOID
    }

    private static Level level = Level.SIMPLE;

    private ResourceLeakDetector() {}

    public static void setLevel(Level next) {
        if (next == null) {
            throw new NullPointerException("level");
        }
        level = next;
    }

    public static Level getLevel() {
        return level;
    }
}
