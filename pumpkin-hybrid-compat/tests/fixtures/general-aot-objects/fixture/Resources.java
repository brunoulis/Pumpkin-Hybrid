package fixture;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public final class Resources {
    static final class Counter implements AutoCloseable {
        final int[] log;
        final boolean failing;
        Counter(int[] log, boolean failing) { this.log = log; this.failing = failing; }
        int use(int n) {
            if ((n & 4) != 0) throw new IllegalStateException("use");
            return n * 2;
        }
        @Override
        public void close() {
            log[0]++;
            if (failing) throw new IllegalArgumentException("close");
        }
    }

    /** `try`-with-resources: `close` runs, and a failing `close` is suppressed by the body's. */
    public static int withResource(int n) {
        int[] log = new int[1];
        try (Counter counter = new Counter(log, (n & 1) == 1)) {
            return counter.use(n) * 10 + log[0];
        } catch (IllegalStateException e) {
            return -100 - log[0];
        } catch (IllegalArgumentException e) {
            return -200 - log[0];
        }
    }

    public static int causes(int n) {
        RuntimeException root = new IllegalStateException("root");
        RuntimeException wrapped = (n & 1) == 0 ? new RuntimeException("wrap", root) : new RuntimeException("alone");
        Throwable cause = wrapped.getCause();
        return (cause == root ? 1 : 0) + (cause == null ? 2 : 0) + (root.getCause() == null ? 4 : 0);
    }

    /** Throws IllegalArgumentException for self-suppression, NullPointerException for null. */
    public static int selfSuppressed(int n) {
        RuntimeException error = new RuntimeException("x");
        error.addSuppressed((n & 1) == 0 ? error : null);
        return 1;
    }

    public static int firstLast(int n) {
        List<Integer> list = new ArrayList<>();
        for (int i = 0; i <= (n & 7); i++) list.add(i * n);
        return list.getFirst() * 31 + list.getLast() + List.of(n, 2, 3).getLast() + Arrays.asList(7, n).getFirst();
    }

    /** `a[i]++` and `a[i] += x` duplicate an array and an index with `dup2`. */
    public static long bumped(int n) {
        int[] counts = new int[4];
        long[] totals = new long[2];
        for (int i = 0; i < 20; i++) {
            counts[(i * n) & 3]++;
            totals[i & 1] += i * (long) n;
        }
        return counts[0] * 1000L + counts[1] * 100 + counts[2] * 10 + counts[3] + totals[0] * 7 + totals[1];
    }

    /** Throws NoSuchElementException for an empty list. */
    public static int emptyFirst2(int n) {
        List<Integer> list = (n & 1) == 0 ? new ArrayList<>() : List.of();
        if ((n & 2) != 0) list = List.of(n);
        return list.getFirst();
    }
}
