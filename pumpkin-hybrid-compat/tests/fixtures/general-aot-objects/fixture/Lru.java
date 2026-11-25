package fixture;

import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Set;

public final class Lru {
    /** Access order: reads and puts of present keys move them to the end. */
    public static long cached(int n) {
        Map<Integer, Integer> cache = new LinkedHashMap<>(8, 0.75f, true);
        for (int i = 0; i < 10; i++) cache.put(i, i * i);
        for (int i = 0; i < (n & 15); i++) {
            cache.get((i * 7 + n) % 12);
            if ((i & 3) == 0) cache.put(i % 5, -i);
            cache.getOrDefault(i % 3, 0);
        }
        long order = 0;
        for (int key : cache.keySet()) order = order * 31 + key;
        return order;
    }

    /** Throws ConcurrentModificationException: a read in access order modifies the map. */
    public static int readWhileIterating(int n) {
        Map<Integer, Integer> cache = new LinkedHashMap<>(4, 0.75f, (n & 1) == 1);
        for (int i = 0; i < 4; i++) cache.put(i, i);
        int total = 0;
        for (int key : cache.keySet()) total += cache.get((key + 1) % 4);
        return total;
    }

    /** The load factor sets when the table grows, and so the order. */
    public static long loaded(int n) {
        float factor = switch (n & 3) { case 0 -> 0.5f; case 1 -> 0.9f; case 2 -> 2.0f; default -> 0.75f; };
        Map<Integer, Integer> map = new HashMap<>(n & 7, factor);
        Set<Integer> set = new HashSet<>(4, factor);
        for (int i = 0; i < 40; i++) {
            map.put(i * 37 % 101, i);
            set.add(i * 13);
        }
        long order = 0;
        for (int key : map.keySet()) order = order * 31 + key;
        for (int value : set) order = order * 7 + value;
        return order;
    }

    /** Throws IllegalArgumentException for a load factor of zero or below. */
    public static int badFactor(int n) {
        return new HashMap<Integer, Integer>(4, (n & 1) == 0 ? 0f : -1f).size();
    }
}
