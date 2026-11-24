package fixture;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Iterator;
import java.util.List;

public final class Lists {
    public static long grown(int n) {
        List<Integer> values = new ArrayList<>();
        for (int i = 0; i < (n & 127); i++) values.add(i * n);
        long sum = 0;
        for (int value : values) sum += value;
        return sum * 1000 + values.size();
    }

    /** Throws IndexOutOfBoundsException outside 0..size-1. */
    public static int indexed(int n, int i) {
        List<Integer> values = new ArrayList<>(4);
        for (int k = 0; k < (n & 7); k++) values.add(k + 10);
        Integer old = values.set(i, -1);
        return old * 100 + values.get(i) + values.remove(0) * 7 + values.size();
    }

    /** Throws ConcurrentModificationException when the loop adds to a non-empty list. */
    public static int modified(int n) {
        List<String> words = new ArrayList<>();
        for (int k = 0; k < (n & 3); k++) words.add("w" + k);
        int length = 0;
        for (String word : words) {
            length += word.length();
            if ((n & 4) != 0) words.add(word);
        }
        return length;
    }

    /** Throws NoSuchElementException once the iterator is exhausted. */
    public static int drained(int n) {
        Collection<Long> values = new ArrayList<>();
        for (int k = 0; k < (n & 3); k++) values.add((long) k);
        Iterator<Long> iterator = values.iterator();
        long total = 0;
        for (int k = 0; k < 3; k++) total += iterator.next();
        return (int) total;
    }

    /** Throws IllegalArgumentException for a negative capacity. */
    public static int capacityOf(int n) {
        ArrayList<Integer> values = new ArrayList<>(n % 20);
        values.add(n);
        values.clear();
        return values.isEmpty() ? 1 : 0;
    }
}
