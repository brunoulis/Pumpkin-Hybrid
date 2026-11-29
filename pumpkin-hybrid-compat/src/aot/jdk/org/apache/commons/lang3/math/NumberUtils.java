/* commons-lang3's `NumberUtils.toInt`; built with `../StringUtils.java`. */
package org.apache.commons.lang3.math;

public final class NumberUtils {
    private NumberUtils() {}

    public static int toInt(String text, int otherwise) {
        if (text == null) {
            return otherwise;
        }
        try {
            return Integer.parseInt(text);
        } catch (NumberFormatException e) {
            return otherwise;
        }
    }
}
