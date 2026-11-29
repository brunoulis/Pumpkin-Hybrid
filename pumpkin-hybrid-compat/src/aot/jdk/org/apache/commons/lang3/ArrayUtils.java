/*
 * The commons-lang3 `ArrayUtils` the mods' classes call, as the library writes them: the joined
 * array keeps the first array's type. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/apache/commons/lang3/ArrayUtils.java
 */
package org.apache.commons.lang3;

import java.util.Arrays;

public final class ArrayUtils {
    private ArrayUtils() {}

    @SafeVarargs
    public static <T> T[] addAll(T[] array1, T... array2) {
        if (array1 == null) {
            return array2 == null ? null : Arrays.copyOf(array2, array2.length);
        }
        if (array2 == null) {
            return Arrays.copyOf(array1, array1.length);
        }
        T[] joined = Arrays.copyOf(array1, array1.length + array2.length);
        for (int i = 0; i < array2.length; i++) {
            joined[array1.length + i] = array2[i];
        }
        return joined;
    }
}
