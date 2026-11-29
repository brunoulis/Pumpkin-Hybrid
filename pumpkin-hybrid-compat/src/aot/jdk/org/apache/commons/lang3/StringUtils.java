/*
 * The commons-lang3 methods Minecraft's own classes call, as the library writes them. Compiled
 * into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/org/apache/commons/lang3/StringUtils.java src/aot/jdk/org/apache/commons/lang3/math/NumberUtils.java
 */
package org.apache.commons.lang3;

public final class StringUtils {
    private StringUtils() {}

    public static boolean isEmpty(CharSequence text) {
        return text == null || text.length() == 0;
    }
}
