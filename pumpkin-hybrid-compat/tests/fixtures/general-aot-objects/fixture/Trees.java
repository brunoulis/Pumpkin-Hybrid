package fixture;

import java.util.Iterator;
import java.util.Map;
import java.util.NavigableMap;
import java.util.TreeMap;

public final class Trees {
    private static long keys(Map<Integer, Integer> map) {
        long order = 0;
        for (int key : map.keySet()) order = order * 31 + key;
        return order * 1000 + map.size();
    }

    /** Iteration follows the keys' order, whatever the insertion order. */
    public static long sortedKeys(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 40; i++) map.put((i * 37 + n) % 101 - 50, i);
        map.put(n % 101 - 50, -1);
        return keys(map) + map.get(n % 101 - 50);
    }

    /** Strings in `compareTo` order, values in key order. */
    public static long textKeys(int n) {
        Map<String, Integer> map = new TreeMap<>();
        for (int i = 0; i < 12; i++) map.put("k" + ((i * 7 + n) % 13) + (i & 1), i);
        map.put("", 99);
        map.put("k", 98);
        long order = 0;
        for (int value : map.values()) order = order * 17 + value;
        return order;
    }

    /** Removing rebalances the tree; absent keys change nothing. */
    public static long removals(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 64; i++) map.put(i * 29 % 64, i);
        int step = (n & 3) + 2;
        long removed = 0;
        for (int i = 0; i < 64; i += step) {
            Integer old = map.remove(i * 13 % 64);
            removed = removed * 3 + (old == null ? 0 : old);
        }
        if (map.remove(1000) == null) removed++;
        return keys(map) * 7 + removed;
    }

    /** `ceilingKey`, `higherKey`, `floorKey`, `lowerKey`, `firstKey` and `lastKey`. */
    public static long navigation(int n) {
        NavigableMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 20; i++) map.put(i * 5, i);
        int k = (n % 120) - 10;
        Integer[] found = {map.ceilingKey(k), map.higherKey(k), map.floorKey(k), map.lowerKey(k)};
        long total = map.firstKey() * 1000L + map.lastKey();
        for (Integer key : found) total = total * 131 + (key == null ? -1 : key);
        return total;
    }

    /** A comparator lambda orders the keys. */
    public static long reversed(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>((a, b) -> b - a);
        for (int i = 0; i < 25; i++) map.put((i * 11 + n) % 31, i);
        return keys(map) + map.firstKey();
    }

    /** Throws NoSuchElementException: an empty map has no first key. */
    public static int emptyFirst(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        if ((n & 1) == 0) map.put(n, n);
        return map.firstKey();
    }

    /** Throws NullPointerException: natural order refuses a null key. */
    public static int nullKey(int n) {
        Map<Integer, Integer> map = new TreeMap<>();
        if ((n & 1) == 0) map.put(n, 1);
        map.put((n & 2) == 0 ? null : n, 2);
        return map.size();
    }

    /** `Iterator.remove` on the entries while walking. */
    public static long thinned(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 30; i++) map.put(i * 7 % 30, i);
        int every = (n & 3) + 2;
        int seen = 0;
        for (Iterator<Map.Entry<Integer, Integer>> it = map.entrySet().iterator(); it.hasNext(); ) {
            Map.Entry<Integer, Integer> entry = it.next();
            if (seen++ % every == 0) it.remove();
            else entry.setValue(entry.getValue() + 100);
        }
        long total = 0;
        for (Map.Entry<Integer, Integer> entry : map.entrySet()) {
            total = total * 13 + entry.getKey() + entry.getValue();
        }
        return total + map.size();
    }

    /** Throws ClassCastException: an Integer compared with a String. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static int mixedKeys(int n) {
        Map map = new TreeMap();
        map.put(n, 1);
        map.put("x" + n, 2);
        return map.size();
    }

    /** `toString` of the map in key order. */
    public static int printedTree(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 6; i++) map.put((i * 5 + n) % 9, i);
        return map.toString().hashCode();
    }

    static final class Version implements Comparable<Version> {
        final int major;
        final int minor;
        Version(int major, int minor) { this.major = major; this.minor = minor; }
        @Override
        public int compareTo(Version other) {
            return major != other.major ? Integer.compare(major, other.major) : Integer.compare(minor, other.minor);
        }
    }

    /** A class of the JAR that implements `Comparable`. */
    public static long versions(int n) {
        TreeMap<Version, Integer> map = new TreeMap<>();
        for (int i = 0; i < 15; i++) map.put(new Version((i * 3 + n) % 4, i % 5), i);
        long total = 0;
        for (Map.Entry<Version, Integer> entry : map.entrySet()) {
            total = total * 7 + entry.getKey().major * 10 + entry.getKey().minor + entry.getValue();
        }
        return total;
    }

    /** `containsKey`, `containsValue`, `putIfAbsent`, `getOrDefault`, `clear`. */
    public static long treeMisc(int n) {
        TreeMap<Integer, Integer> map = new TreeMap<>();
        for (int i = 0; i < 10; i++) map.put(i * 2, i);
        long total = (map.containsKey(n & 15) ? 1 : 0) + (map.containsValue(n & 15) ? 2 : 0);
        map.putIfAbsent(n & 15, 77);
        total = total * 100 + map.getOrDefault(n & 15, -5) + map.getOrDefault(99, -5);
        map.clear();
        map.put(3, 3);
        return total * 10 + map.size() + map.firstKey();
    }
}
