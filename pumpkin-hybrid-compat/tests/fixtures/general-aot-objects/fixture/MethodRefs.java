package fixture;

import java.util.function.Function;
import java.util.function.IntFunction;
import java.util.function.Supplier;
import java.util.function.ToIntFunction;

public final class MethodRefs {
    static final class Counter {
        final int start;
        Counter(int start) { this.start = start; }
        Counter() { this(7); }
        int doubled() { return start * 2; }
        int plus(int n) { return start + n; }
    }

    static class Shape { int sides() { return 0; } }
    static final class Square extends Shape { @Override int sides() { return 4; } }

    /** `Type::method` over a final method: no dispatch needed. */
    public static int referenced(int n) {
        ToIntFunction<Counter> doubled = Counter::doubled;
        Counter counter = new Counter(n);
        Function<Integer, Integer> plus = counter::plus;
        return doubled.applyAsInt(counter) * 1000 + plus.apply(5);
    }

    /** `Type::new`, with and without arguments; a null receiver throws. */
    public static int constructed(int n) {
        IntFunction<Counter> make = Counter::new;
        Supplier<Counter> fresh = Counter::new;
        ToIntFunction<Counter> doubled = Counter::doubled;
        return make.apply(n).doubled() + fresh.get().start * 100
            + ((n & 1) == 1 ? doubled.applyAsInt(null) : 0);
    }

    /** An overridden method: the reference needs dispatch, so it stays out. */
    public static int overridden(int n) {
        ToIntFunction<Shape> sides = Shape::sides;
        return sides.applyAsInt((n & 1) == 0 ? new Shape() : new Square()) + n;
    }
}
