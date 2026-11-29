/*
 * Guava's `Doubles.constrainToRange`, as the library writes it. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/com/google/common/primitives/*.java
 */
package com.google.common.primitives;

public final class Doubles {
    private Doubles() {}

    public static double constrainToRange(double value, double min, double max) {
        if (!(min <= max)) {
            throw new IllegalArgumentException("min (" + min + ") must be less than or equal to max (" + max + ")");
        }
        return Math.min(Math.max(value, min), max);
    }
}
