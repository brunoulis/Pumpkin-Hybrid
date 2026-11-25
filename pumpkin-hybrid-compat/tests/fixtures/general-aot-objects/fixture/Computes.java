package fixture;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

public final class Computes {
    private static long order(Map<Integer, Integer> map) {
        long order = 0;
        for (Map.Entry<Integer, Integer> entry : map.entrySet()) {
            order = order * 31 + entry.getKey() * 7 + entry.getValue();
        }
        return order * 1000 + map.size();
    }

    /** `merge` counts; a null result removes the key. */
    public static long tallied(int n) {
        Map<Integer, Integer> counts = new HashMap<>();
        for (int i = 0; i < 30 + (n & 31); i++) counts.merge((i * 7 + n) % 13, 1, Integer::sum);
        counts.merge(n % 13, 5, (a, b) -> a > 3 ? null : a + b);
        return order(counts);
    }

    /** `computeIfAbsent` makes each list once, then the same list grows. */
    public static long grouped(int n) {
        Map<Integer, List<Integer>> groups = new LinkedHashMap<>();
        for (int i = 0; i < 20 + (n & 15); i++) {
            groups.computeIfAbsent((i * n) % 5, key -> new ArrayList<>()).add(i);
        }
        long total = 0;
        for (Map.Entry<Integer, List<Integer>> entry : groups.entrySet()) {
            total = total * 31 + entry.getKey() * 100 + entry.getValue().size();
        }
        return total;
    }

    /** `compute` and `computeIfPresent`, absent and present, null and not. */
    public static long computed(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < 8; i++) map.put(i * 3, i);
        for (int i = 0; i < 24; i++) {
            int key = (i * 5 + n) % 26;
            switch (i & 3) {
                case 0 -> map.compute(key, (k, v) -> v == null ? k : v + 1);
                case 1 -> map.computeIfPresent(key, (k, v) -> (v & 1) == 0 ? null : v * 2);
                case 2 -> map.compute(key, (k, v) -> v != null && v > 10 ? null : k + n);
                default -> map.computeIfAbsent(key, k -> (k & 1) == 0 ? null : k * k);
            }
        }
        return order(map);
    }

    /** The results the methods return. */
    public static long returned(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        Integer a = map.computeIfAbsent(n & 7, k -> k + 1);
        Integer b = map.computeIfAbsent(n & 7, k -> k + 2);
        Integer c = map.merge(n & 7, 10, (x, y) -> x * y);
        Integer d = map.computeIfPresent(99, (k, v) -> 1);
        Integer e = map.compute(n & 7, (k, v) -> null);
        return a * 1000000L + b * 10000L + c * 10L + (d == null ? 1 : 0) + (e == null ? 2 : 0) + map.size() * 5;
    }

    /** Throws ConcurrentModificationException: the function changes the map. */
    public static int modifying(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        map.put(1, 1);
        return map.computeIfAbsent(n & 3 | 4, k -> map.put(k + 1, k) == null ? k : 0);
    }

    /** Throws NullPointerException: a null value to `merge`. */
    public static int nullMerge(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        Integer value = (n & 1) == 0 ? null : n;
        return map.merge(1, value, Integer::sum);
    }

    /** Many keys make the table grow while computing. */
    public static long expanded(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < 200; i++) map.merge(i * (n | 1) % 512, i, Integer::max);
        return order(map);
    }
}
