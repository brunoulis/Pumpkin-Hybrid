package fixture;

import java.util.EnumMap;
import java.util.Map;
import java.util.TreeMap;

/** `TreeMap`'s compute methods, and an `EnumMap`, which the frontend keeps as a tree. */
public class TreeComputes {
    enum Layer { CORE, INNER, OUTER, SHELL }

    public static int computes(int seed) {
        Map<Integer, Integer> map = new TreeMap<>();
        int out = 0;
        for (int i = 0; i < 12; i++) {
            int key = (seed * 31 + i * 7) % 5;
            switch (i % 4) {
                case 0 -> out += map.computeIfAbsent(key, k -> k * 10 + 1);
                case 1 -> { Integer v = map.computeIfPresent(key, (k, old) -> old % 3 == 0 ? null : old + k); out += v == null ? -1 : v; }
                case 2 -> { Integer v = map.compute(key, (k, old) -> old == null ? k : (old > 20 ? null : old * 2)); out += v == null ? -2 : v; }
                default -> { Integer v = map.merge(key, i, (a, b) -> a + b > 30 ? null : a + b); out += v == null ? -3 : v; }
            }
            out = out * 7 + map.size();
        }
        StringBuilder order = new StringBuilder();
        for (Map.Entry<Integer, Integer> e : map.entrySet()) {
            order.append(e.getKey()).append('=').append(e.getValue()).append(';');
        }
        return out * 31 + order.toString().hashCode();
    }

    public static int enums(int seed) {
        EnumMap<Layer, Integer> map = new EnumMap<>(Layer.class);
        Layer[] all = Layer.values();
        for (int i = 0; i < 6; i++) {
            Layer layer = all[Math.floorMod(seed + i * 3, all.length)];
            map.merge(layer, i + 1, Integer::sum);
            map.computeIfAbsent(all[Math.floorMod(seed * i, all.length)], l -> l.ordinal() * 100);
        }
        return map.toString().hashCode() * 31 + map.size();
    }

    public static int nullKey(int seed) {
        Map<Integer, Integer> map = new TreeMap<>();
        map.put(seed, 1);
        try {
            map.computeIfAbsent(null, k -> 2);
            return 0;
        } catch (NullPointerException e) {
            return map.size() + 10;
        }
    }

    public static int modified(int seed) {
        Map<Integer, Integer> map = new TreeMap<>();
        map.put(1, seed);
        try {
            map.computeIfAbsent(2, k -> { map.put(3, 3); return 4; });
            return map.size();
        } catch (java.util.ConcurrentModificationException e) {
            return -map.size();
        }
    }
}
