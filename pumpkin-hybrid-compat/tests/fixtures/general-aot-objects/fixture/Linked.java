package fixture;

import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;
import java.util.Set;

public final class Linked {
    /** Insertion order, kept through resizes; a key put again keeps its place. */
    public static long inserted(int n, int step) {
        Map<Integer, Integer> map = new LinkedHashMap<>();
        for (int i = 0; i < (n & 63); i++) map.put((i * (step | 1)) % 97, i);
        map.put(0, -1);
        map.remove(5);
        map.put(5, 55);
        long order = 0;
        for (Map.Entry<Integer, Integer> entry : map.entrySet()) order = order * 31 + entry.getKey() * 7 + entry.getValue();
        return order ^ map.size();
    }

    public static long either(int n) {
        Map<String, Integer> map = (n & 1) == 0 ? new HashMap<>() : new LinkedHashMap<>(4);
        for (int i = 0; i < 12; i++) map.put("k" + (i * 7 % 13), i);
        for (Iterator<String> it = map.keySet().iterator(); it.hasNext(); ) if (it.next().length() > 2) it.remove();
        long order = 0;
        for (String key : map.keySet()) order = order * 31 + key.hashCode();
        map.clear();
        map.put("again", 1);
        return order + map.size() + (map instanceof HashMap ? 100 : 0);
    }

    public static int words(int n) {
        Set<String> words = new LinkedHashSet<>();
        for (int i = 0; i < (n & 31); i++) words.add("w" + (i * 5 % 11));
        words.remove("w3");
        words.add("w3");
        int order = 0;
        for (String word : words) order = order * 31 + word.hashCode();
        return order + words.size();
    }
}
