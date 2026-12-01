/*
 * The general frontend's `java.util.concurrent.atomic.AtomicInteger`: one thread runs a module at
 * a time, so each operation is the plain one.
 * shortcut: it does not extend `Number`, whose model is the frontend's; extend it when a
 * translated method tests an `AtomicInteger` as a `Number`. Compiled into `library/` by
 *   javac --release 25 --patch-module java.base=src/aot/jdk -d <out> <file>
 */
package java.util.concurrent.atomic;

public class AtomicInteger {
    private int value;

    public AtomicInteger() {}

    public AtomicInteger(int initialValue) {
        value = initialValue;
    }

    public final int get() {
        return value;
    }

    public final void set(int next) {
        value = next;
    }

    public final int getAndSet(int next) {
        int old = value;
        value = next;
        return old;
    }

    public final boolean compareAndSet(int expected, int next) {
        if (value != expected) {
            return false;
        }
        value = next;
        return true;
    }

    public final int getAndIncrement() {
        return value++;
    }

    public final int getAndDecrement() {
        return value--;
    }

    public final int getAndAdd(int delta) {
        int old = value;
        value += delta;
        return old;
    }

    public final int incrementAndGet() {
        return ++value;
    }

    public final int decrementAndGet() {
        return --value;
    }

    public final int addAndGet(int delta) {
        value += delta;
        return value;
    }

    public final int getAndUpdate(java.util.function.IntUnaryOperator update) {
        int previous = value;
        value = update.applyAsInt(previous);
        return previous;
    }

    public final int updateAndGet(java.util.function.IntUnaryOperator update) {
        value = update.applyAsInt(value);
        return value;
    }

    public final int getAndAccumulate(int x, java.util.function.IntBinaryOperator accumulator) {
        int previous = value;
        value = accumulator.applyAsInt(previous, x);
        return previous;
    }

    public final int accumulateAndGet(int x, java.util.function.IntBinaryOperator accumulator) {
        value = accumulator.applyAsInt(value, x);
        return value;
    }

    public String toString() {
        return Integer.toString(value);
    }

    public int intValue() {
        return value;
    }

    public long longValue() {
        return value;
    }

    public float floatValue() {
        return value;
    }

    public double doubleValue() {
        return value;
    }
}
