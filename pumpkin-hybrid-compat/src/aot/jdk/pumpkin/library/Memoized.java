/*
 * Guava's `Suppliers.memoize`: the first `get` runs the delegate and keeps its value, which
 * every later `get` returns. A call to `memoize` becomes `Memoized.of`, and Guava's `Supplier`,
 * which only extends the JDK's, becomes the JDK's.
 */
package pumpkin.library;

import java.util.Objects;
import java.util.function.Supplier;

public final class Memoized<T> implements Supplier<T> {
    private Supplier<T> delegate;
    private boolean initialized;
    private T value;

    private Memoized(Supplier<T> delegate) {
        this.delegate = delegate;
    }

    /** A memoized supplier is returned as it is, as Guava does. */
    public static <T> Supplier<T> of(Supplier<T> delegate) {
        if (delegate instanceof Memoized) {
            return delegate;
        }
        return new Memoized<>(Objects.requireNonNull(delegate));
    }

    @Override
    public T get() {
        if (!initialized) {
            T computed = delegate.get();
            value = computed;
            initialized = true;
            delegate = null;
            return computed;
        }
        return value;
    }
}
