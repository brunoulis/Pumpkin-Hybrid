package fixture;

import java.util.Optional;

public final class Unmodelled {
    static final class Box { final int v; Box(int v) { this.v = v; } }

    private static Box kept;

    /** An array of a type the frontend does not model holds nulls; an object is reported. */
    public static int opaqueArray(int n) {
        Optional<?>[] slots = new Optional<?>[n & 3];
        Object[] view = slots;
        int r = slots.length + (view instanceof Object[] ? 10 : 0);
        if ((n & 4) != 0 && slots.length > 0) {
            ((Object[]) slots)[0] = Optional.empty();
        }
        return r;
    }

    /** A static keeps a call's object: the module reports it; a literal stays. */
    public static int staticKept(int n) {
        kept = (n & 1) == 0 ? null : new Box(n);
        return kept == null ? 0 : kept.v;
    }

    /** A class literal of an unmodelled class, a method type: reported when reached. */
    public static int constants(int n) {
        if ((n & 1) == 0) {
            return n;
        }
        return Optional.class.getSimpleName().length();
    }

    /** A handler of a class the frontend does not model never catches; the next one does. */
    public static int unknownCatch(int n) {
        try {
            return 100 / n;
        } catch (java.io.UncheckedIOException e) {
            return -2;
        } catch (ArithmeticException e) {
            return -1;
        }
    }

    /** A `<clinit>` that reaches what the frontend does not model is refused. */
    static final class Refused {
        static final Optional<String> NAME = Optional.of("x");
        static int twice(int n) { return n * 2; }
        static int named() { return NAME.isPresent() ? 1 : 0; }
    }

    /** A static call into the refused class still runs: its value does not need it. */
    public static int refusedCall(int n) {
        return Refused.twice(n) + new Box(n).v;
    }

    /** Its static field reports. */
    public static int refusedStatic(int n) {
        return Refused.named() + n;
    }
}
