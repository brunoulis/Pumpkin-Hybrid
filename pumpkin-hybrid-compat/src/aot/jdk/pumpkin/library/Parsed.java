/*
 * `Integer.valueOf(String)` and its kin for a mod's classes, as the JDK writes them: the box of
 * the parsed value. Calls to them become calls to these. Compiled into `library/` by
 *   javac --release 25 -d <out> src/aot/jdk/pumpkin/library/Parsed.java
 */
package pumpkin.library;

public final class Parsed {
    private Parsed() {}

    public static Integer integer(String s) {
        return Integer.valueOf(Integer.parseInt(s));
    }

    public static Integer integer(String s, int radix) {
        return Integer.valueOf(Integer.parseInt(s, radix));
    }

    public static Double decimal(String s) {
        return Double.valueOf(Double.parseDouble(s));
    }

    public static Float single(String s) {
        return Float.valueOf(Float.parseFloat(s));
    }

    public static Boolean truth(String s) {
        return Boolean.valueOf(Boolean.parseBoolean(s));
    }
}
