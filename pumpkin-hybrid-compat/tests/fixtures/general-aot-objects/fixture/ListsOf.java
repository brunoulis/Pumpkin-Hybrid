package fixture;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.Collections;
import java.util.Iterator;
import java.util.List;

public final class ListsOf {
    private static int sum(List<Integer> list) {
        int total = 0;
        for (int value : list) total = total * 31 + value;
        return total * 100 + list.size();
    }

    public static int ofSum(int n) {
        return sum(List.of()) + sum(List.of(n)) + sum(List.of(n, 2)) + sum(List.of(n, 2, 3, 4, 5));
    }

    public static int ofVarargs(int n) {
        Integer[] values = new Integer[n & 7];
        for (int i = 0; i < values.length; i++) values[i] = i * n;
        List<Integer> list = List.of(values);
        values[0 % Math.max(1, values.length)] = (values.length == 0) ? null : -1;
        return sum(list);
    }

    /** Throws NullPointerException for a null element. */
    public static int ofNull(int n) {
        Integer value = (n & 1) == 0 ? n : null;
        return List.of(1, value, 3).size();
    }

    /** Throws UnsupportedOperationException. */
    public static int ofAdd(int n) {
        List<Integer> list = (n & 1) == 0 ? List.of(n) : List.of(n, 1, 2);
        list.add(4);
        return list.size();
    }

    /** IndexOutOfBounds for List12, ArrayIndexOutOfBounds for ListN. */
    public static int ofGet(int n) {
        List<Integer> list = (n & 1) == 0 ? List.of(1, 2) : List.of(1, 2, 3);
        return list.get((n >> 1) & 3);
    }

    /** Throws NullPointerException: `List.of` refuses null searches. */
    public static int ofContainsNull(int n) {
        List<Integer> list = List.of(n, 2);
        return (list.contains((n & 1) == 0 ? (Integer) 2 : null) ? 1 : 0) + list.indexOf(n);
    }

    /** `Arrays.asList` writes through to its array, both ways. */
    public static int asListWrites(int n) {
        Integer[] values = {1, 2, 3, n};
        List<Integer> list = Arrays.asList(values);
        list.set(0, 10);
        values[1] = 20;
        return sum(list) + values[0];
    }

    /** Throws UnsupportedOperationException: the size is fixed. */
    public static int asListAdd(int n) {
        List<String> list = Arrays.asList("a", "b" + n);
        if ((n & 1) == 0) list.add("c");
        else list.remove(0);
        return list.size();
    }

    /** Throws ArrayIndexOutOfBoundsException. */
    public static int asListGet(int n) {
        return Arrays.asList(1, 2, 3).get(n & 3);
    }

    /** `remove(Object)` refuses only when the element is there. */
    public static int asListRemove(int n) {
        Collection<Integer> list = Arrays.asList(1, 2, 3);
        return list.remove((Integer) (n & 7)) ? 1 : 0;
    }

    /** `emptyList` is empty; clearing it is fine, adding refuses. */
    public static int emptyOps(int n) {
        List<Integer> list = Collections.emptyList();
        list.clear();
        int total = list.size() + (list.contains(null) ? 1 : 0) + (list.isEmpty() ? 10 : 0);
        Iterator<Integer> it = list.iterator();
        if (it.hasNext()) total += 100;
        if ((n & 1) == 0) list.add(n);
        return total;
    }

    public static int listsPrinted(int n) {
        return (List.of(n, 2).toString() + Arrays.asList("x", null) + Collections.emptyList() + List.of(1, 2, 3)).hashCode();
    }

    /** `instanceof` and copying into an `ArrayList`. */
    public static int listKinds(int n) {
        Object list = (n & 1) == 0 ? List.of(n) : Arrays.asList(n);
        List<Integer> copy = new ArrayList<>();
        for (int value : (List<Integer>) list) copy.add(value + 1);
        return (list instanceof ArrayList ? 1 : 0) + (list instanceof List ? 2 : 0) + copy.get(0) * 4;
    }
}
