package fixture;

import java.util.regex.Pattern;
import java.util.regex.PatternSyntaxException;

/** `Pattern.compile` in an initializer and in a method, and `Math.nextDown`. */
public final class Patterns {
    private static final Pattern SEGMENT = Pattern.compile("[-._a-z0-9]+");
    private static final Pattern COUNTER = Pattern.compile("(?<name>.*) \\((?<count>\\d*)\\)", 66);

    private Patterns() {}

    /** 1 when both initializer patterns exist. */
    public static int initialized() {
        return SEGMENT != null && COUNTER != null && SEGMENT != COUNTER ? 1 : 0;
    }

    /** 1 compiled, 2 a syntax error, 3 an illegal argument; valid and invalid Java regexes. */
    public static int compiles(int which) {
        String[] regexes = {
            "abc", "a|b|", "(?i)§[0-9A-FK-OR]", "\\r\\n|\\v", "(?:\\r\\n|\\v)$", "a{2,5}?b+",
            "[^a-z]", "(?=a)b", "a{", "(?<a>x)(?<a>y)", "[]", "\\q", "a**", "(", "[a-", "x{2,1}",
            "\\k<a>", "*a", "a)", "(?<1a>x)", "[z-a]", "a{,3}", "\\", "(?i:ab)c",
        };
        String regex = regexes[Math.floorMod(which, regexes.length)];
        try {
            return Pattern.compile(regex) != null ? 1 : 0;
        } catch (PatternSyntaxException e) {
            return 2;
        } catch (IllegalArgumentException e) {
            return 3;
        }
    }

    /** As `compiles`, with flags: unknown flag bits are an illegal argument. */
    public static int withFlags(int flags) {
        try {
            return Pattern.compile("a.b", flags) != null ? 1 : 0;
        } catch (PatternSyntaxException e) {
            return 2;
        } catch (IllegalArgumentException e) {
            return 3;
        }
    }

    public static double down(double value) {
        return Math.nextDown(value);
    }
}
