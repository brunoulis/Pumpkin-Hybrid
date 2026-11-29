/*
 * The general frontend's `java.text.DecimalFormatSymbols`: the English symbols only, which
 * `DecimalFormat` uses. Another locale's are refused. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.text;

import java.util.Locale;

public class DecimalFormatSymbols {
    private DecimalFormatSymbols() {}

    public static DecimalFormatSymbols getInstance(Locale locale) {
        if (locale != Locale.ENGLISH && locale != Locale.ROOT && locale != Locale.US) {
            // Unmodelled: the call reports `UNSUPPORTED`.
            Runtime.getRuntime();
        }
        return new DecimalFormatSymbols();
    }
}
