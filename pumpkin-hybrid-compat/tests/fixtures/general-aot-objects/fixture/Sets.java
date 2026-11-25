package fixture;

import java.util.ArrayList;
import java.util.Collection;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;

public final class Sets {
    public static long setOrder(int n) {
        Set<String> words = new HashSet<>();
        int added = 0;
        for (int i = 0; i < (n & 63); i++) if (words.add("w" + (i * 7 % 23))) added++;
        boolean removed = words.remove("w3");
        long order = 0;
        for (String word : words) order = order * 31 + word.hashCode();
        return order + added * 1000 + (removed ? 1 : 0) + (words.contains("w5") ? 7 : 0);
    }

    /** One variable that is a list or a set: each call picks its class at run time. */
    public static int mixed(int n) {
        Collection<Integer> values = (n & 1) == 0 ? new ArrayList<>() : new HashSet<>(4);
        for (int i = 0; i < 10; i++) values.add(i % 4 * n);
        int total = values.size() * 100 + (values.contains(n) ? 10 : 0) + (values.remove(0) ? 1 : 0);
        for (int value : values) total = total * 3 + value;
        values.clear();
        return total + (values.isEmpty() ? 5 : 0);
    }

    public static int keys(int n) {
        Map<Integer, String> map = new HashMap<>();
        for (int i = 0; i < 6; i++) map.put(i, (i & 1) == 0 ? null : "v" + i);
        Set<Integer> keys = map.keySet();
        boolean nullValue = keys.remove(n & 3);
        return (nullValue ? 1 : 0) + map.size() * 10 + (keys.contains(5) ? 100 : 0);
    }

    /** Throws UnsupportedOperationException: a key view cannot add. */
    public static int addToView(int n) {
        Map<Integer, Integer> map = new HashMap<>();
        map.put(n, n);
        Set<Integer> keys = map.keySet();
        if ((n & 1) == 1) keys.add(n + 1);
        return keys.size();
    }
}
