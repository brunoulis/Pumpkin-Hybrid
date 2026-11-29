package fixture;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;

/** A `ConcurrentHashMap` interning values as `ResourceKey.create` does, held as `ConcurrentMap`. */
public final class ConcurrentMaps {
    private static final ConcurrentMap<String, String> VALUES = new ConcurrentHashMap<>();

    private ConcurrentMaps() {}

    /** The same instance for an equal key: 1, and how many distinct keys the map holds. */
    public static int intern(int which) {
        String key = "k" + Math.floorMod(which, 3);
        String first = VALUES.computeIfAbsent(key, k -> k + "!");
        String second = VALUES.computeIfAbsent(new String(key), k -> k + "?");
        return (first == second ? 100 : 0) + (first.endsWith("!") ? 10 : 0) + (VALUES.get(key) == first ? 1 : 0);
    }

    public static int counts(int extra) {
        ConcurrentHashMap<Integer, Integer> map = new ConcurrentHashMap<>(16);
        for (int i = 0; i < 5 + Math.floorMod(extra, 4); i++) {
            map.put(i % 3, map.getOrDefault(i % 3, 0) + 1);
        }
        return map.size() * 100 + map.get(0) * 10 + (map.containsKey(2) ? 1 : 0);
    }
}
