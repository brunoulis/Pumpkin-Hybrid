package fixture;

import java.util.function.BinaryOperator;
import java.util.function.Function;
import java.util.function.Supplier;

public final class References {
    private static int twice(int x) { return x * 2; }
    private static long ticks() { return 12345678901L; }

    /** `LambdaMetafactory` unboxes the arguments and boxes the result. */
    public static int summed(int a, int b) {
        BinaryOperator<Integer> add = Integer::sum;
        Function<Integer, Integer> doubled = References::twice;
        Integer result = add.apply(a, b);
        return doubled.apply(result) + (add.apply(1, 2) == add.apply(2, 1) ? 1000 : 0);
    }

    /** The boxed result uses the `valueOf` cache: equal small values are the same object. */
    public static int cached(int a) {
        Function<Integer, Integer> doubled = References::twice;
        return doubled.apply(a) == doubled.apply(a) ? 1 : 0;
    }

    /** Throws NullPointerException when n is odd: unboxing a null argument. */
    public static int unboxedNull(int n) {
        Function<Integer, Integer> doubled = References::twice;
        return doubled.apply((n & 1) == 0 ? Integer.valueOf(n) : null);
    }

    public static long supplied(int n) {
        Supplier<Long> clock = References::ticks;
        return clock.get() + n;
    }
}
