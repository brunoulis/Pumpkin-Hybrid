/*
 * Guava's `Floats.constrainToRange`, as the library writes it. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/common/primitives/*.java
 */
package com.google.common.primitives;

public final class Floats {
    private Floats() {}

    public static float constrainToRange(float value, float min, float max) {
        if (!(min <= max)) {
            throw new IllegalArgumentException("min (" + min + ") must be less than or equal to max (" + max + ")");
        }
        return Math.min(Math.max(value, min), max);
    }
}
