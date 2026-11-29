/*
 * The general frontend's `java.lang.ThreadLocal`: the host calls a module from one thread at a
 * time, so one value per variable is what that thread sees. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.lang;

import java.util.Objects;
import java.util.function.Supplier;

public class ThreadLocal<T> {
    private T value;
    private boolean present;

    public ThreadLocal() {}

    protected T initialValue() {
        return null;
    }

    public static <S> ThreadLocal<S> withInitial(Supplier<? extends S> supplier) {
        return new Supplied<>(Objects.requireNonNull(supplier));
    }

    public T get() {
        if (!present) {
            value = initialValue();
            present = true;
        }
        return value;
    }

    public void set(T next) {
        value = next;
        present = true;
    }

    public void remove() {
        value = null;
        present = false;
    }

    private static final class Supplied<T> extends ThreadLocal<T> {
        private final Supplier<? extends T> supplier;

        Supplied(Supplier<? extends T> supplier) {
            this.supplier = supplier;
        }

        @Override
        protected T initialValue() {
            return supplier.get();
        }
    }
}
