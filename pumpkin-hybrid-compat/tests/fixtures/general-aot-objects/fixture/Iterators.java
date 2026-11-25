package fixture;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;

public final class Iterators {
    public static long pruned(int n) {
        List<Integer> values = new ArrayList<>();
        for (int i = 0; i < (n & 31); i++) values.add(i * 3 % 7);
        for (Iterator<Integer> it = values.iterator(); it.hasNext(); ) if (it.next() % 2 == 0) it.remove();
        long order = 0;
        for (int value : values) order = order * 7 + value;
        return order * 100 + values.size();
    }

    public static long mapPruned(int n, int view) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < (n & 63); i++) map.put(i * 5, i);
        Iterator<?> it = switch (view & 3) {
            case 0 -> map.keySet().iterator();
            case 1 -> map.values().iterator();
            default -> map.entrySet().iterator();
        };
        int k = 0;
        while (it.hasNext()) {
            it.next();
            if (k++ % 3 == 0) it.remove();
        }
        long order = 0;
        for (Map.Entry<Integer, Integer> entry : map.entrySet()) order = order * 31 + entry.getKey() * 7 + entry.getValue();
        return order * 1000 + map.size();
    }

    public static int setPruned(int n) {
        Set<String> words = new HashSet<>();
        for (int i = 0; i < (n & 15); i++) words.add("s" + i);
        for (Iterator<String> it = words.iterator(); it.hasNext(); ) if (it.next().length() > 2) it.remove();
        int order = 0;
        for (String word : words) order = order * 31 + word.hashCode();
        return order + words.size();
    }

    /** Throws IllegalStateException: remove before next, or twice. */
    public static int misused(int n) {
        List<Integer> values = new ArrayList<>();
        values.add(n);
        values.add(n + 1);
        Iterator<Integer> it = values.iterator();
        if ((n & 1) == 0) it.remove();
        it.next();
        it.remove();
        if ((n & 2) != 0) it.remove();
        return values.size() * 10 + values.get(0);
    }

    /** Throws ConcurrentModificationException: the map changes under its iterator. */
    public static int changed(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        for (int i = 0; i < 4; i++) map.put(i, i);
        Iterator<Integer> it = map.keySet().iterator();
        it.next();
        if ((n & 1) == 1) map.remove(3);
        it.remove();
        return map.size();
    }
}
