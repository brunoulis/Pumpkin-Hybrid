package fixture;

import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.NoSuchElementException;

public final class OwnIterables {
    /** The JAR's own `Iterable` and `Iterator`, next to the JDK's. */
    static final class Range implements Iterable<Integer> {
        final int start;
        final int end;
        Range(int start, int end) { this.start = start; this.end = end; }
        @Override
        public Iterator<Integer> iterator() { return new Cursor(start, end); }
    }

    static final class Cursor implements Iterator<Integer> {
        int at;
        final int end;
        Cursor(int at, int end) { this.at = at; this.end = end; }
        @Override
        public boolean hasNext() { return at < end; }
        @Override
        public Integer next() {
            if (at >= end) throw new NoSuchElementException();
            return at++;
        }
    }

    private static int sum(Iterable<Integer> values) {
        int total = 0;
        for (int value : values) total = total * 31 + value;
        return total;
    }

    public static int ownRange(int n) {
        return sum(new Range(n % 10, n % 10 + 6));
    }

    public static int lambdaIterable(int n) {
        List<Integer> list = new ArrayList<>();
        for (int i = 0; i < (n & 7); i++) list.add(i * n);
        Iterable<Integer> view = () -> list.iterator();
        return sum(view);
    }

    /** One variable holds the JDK list and the JAR's range. */
    public static int mixedIterables(int n) {
        List<Integer> list = List.of(n, 2, 3);
        Iterable<Integer> chosen = (n & 1) == 0 ? list : new Range(0, n & 7);
        Iterator<Integer> it = chosen.iterator();
        int total = 0;
        while (it.hasNext()) total += it.next();
        return total * 10 + (chosen instanceof List ? 1 : 0);
    }

    /** Throws NoSuchElementException from the JAR's own iterator. */
    public static int ownIteratorEnd(int n) {
        Iterator<Integer> it = new Range(0, n & 3).iterator();
        int total = 0;
        for (int i = 0; i < 3; i++) total += it.next();
        return total;
    }
}
