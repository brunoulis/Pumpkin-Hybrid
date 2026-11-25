package fixture;

import java.util.HashMap;
import java.util.Map;

public final class Maps {
    /** The order of `keySet`, `values` and `entrySet` after growing past several resizes. */
    public static long ordered(int n, int step) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < (n & 127); i++) map.put(i * (step | 1), i);
        long order = 0;
        for (int key : map.keySet()) order = order * 31 + key;
        for (int value : map.values()) order = order * 17 + value;
        for (Map.Entry<Integer, Integer> entry : map.entrySet()) order = order * 7 + entry.getKey() - entry.getValue();
        return order ^ map.size();
    }

    /** Colliding keys: a full bin resizes the table, and from 64 the JDK makes a tree. */
    public static long collided(int n) {
        Map<Integer, String> map = new HashMap<>();
        for (int i = 0; i < (n & 15); i++) map.put(i << 22, "v" + i);
        long order = 0;
        for (int key : map.keySet()) order = order * 31 + (key >>> 22);
        return order * 100 + map.size();
    }

    public static long edited(int n) {
        Map<String, Integer> map = new HashMap<>(n & 7);
        for (int i = 0; i < 20; i++) map.put("k" + (i * n % 23), i);
        Integer old = map.put("k1", -5);
        Integer gone = map.remove("k" + (n % 23));
        map.put(null, 99);
        map.put("nothing", null);
        long order = 0;
        for (Map.Entry<String, Integer> entry : map.entrySet()) {
            if (entry.getValue() != null && entry.getValue() > 10) entry.setValue(entry.getValue() * 2);
            order = order * 31 + (entry.getKey() == null ? 7 : entry.getKey().hashCode())
                + (entry.getValue() == null ? 3 : entry.getValue());
        }
        return order + (old == null ? 1 : old) * 1000 + (gone == null ? 2 : gone) * 100000
            + map.getOrDefault("absent", -1) + (map.containsKey(null) ? 11 : 0)
            + (map.containsValue(null) ? 13 : 0) + (map.containsValue(-5) ? 17 : 0) + map.get("k1");
    }

    public static long cleared(int n) {
        Map<Long, Long> map = new HashMap<>();
        for (long i = 0; i < 40; i++) map.put(i * n, i);
        map.clear();
        for (long i = 0; i < (n & 31); i++) map.put(i * 3, -i);
        long order = 0;
        for (long key : map.keySet()) order = order * 31 + key;
        return order + (map.isEmpty() ? 1 : 0) + (map.keySet().contains(6L) ? 5 : 0);
    }

    /** Throws ConcurrentModificationException when the loop inserts. */
    public static int mapModified(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < (n & 7); i++) map.put(i, i);
        int total = 0;
        for (int key : map.keySet()) {
            total += key;
            if ((n & 8) != 0) map.put(key + 100, key);
        }
        return total;
    }

    /** Throws IllegalArgumentException for a negative capacity. */
    public static int mapCapacity(int n) {
        Map<Integer, Integer> map = new HashMap<>(n % 100);
        for (int i = 0; i < 5; i++) map.put(i * 16, i);
        int order = 0;
        for (int key : map.keySet()) order = order * 7 + key;
        return order;
    }

    /** `putIfAbsent` keeps a present value but replaces a null one, in either map. */
    public static long absent(int n) {
        Map<Integer, String> map = (n & 1) == 0 ? new HashMap<>() : new java.util.LinkedHashMap<>();
        for (int i = 0; i < (n & 15); i++) map.put(i, (i & 3) == 0 ? null : "v" + i);
        long changed = 0;
        for (int i = 0; i < 20; i++) {
            String old = map.putIfAbsent(i, "new" + i);
            changed = changed * 3 + (old == null ? 1 : old.length());
        }
        long order = 0;
        for (Map.Entry<Integer, String> entry : map.entrySet()) order = order * 31 + entry.getKey() + entry.getValue().hashCode();
        return order ^ changed;
    }
}
