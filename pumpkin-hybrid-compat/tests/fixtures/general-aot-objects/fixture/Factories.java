package fixture;

import java.util.Map;
import java.util.Set;

/** `Set.of` and `Map.of`: membership, size, lookups, and the nulls and duplicates they refuse. */
public final class Factories {
    private Factories() {}

    private static final Set<String> NAMES = Set.of("a", "b", "c");
    private static final Map<String, Integer> SIZES = Map.of("one", 1, "two", 2, "three", 3);

    public static int contains(int which) {
        String[] probes = {"a", "b", "c", "d", ""};
        return NAMES.contains(probes[Math.floorMod(which, probes.length)]) ? 1 : 0;
    }

    public static int lookup(int which) {
        String[] keys = {"one", "two", "three", "four"};
        Integer found = SIZES.get(keys[Math.floorMod(which, keys.length)]);
        return found == null ? -1 : found + SIZES.size() * 10 + NAMES.size() * 100;
    }

    /** 0 built, 1 `NullPointerException`, 2 `IllegalArgumentException`. */
    public static int refused(int which) {
        String x = (which & 1) == 0 ? "x" : null;
        String y = (which & 2) == 0 ? "y" : "x";
        try {
            return (which & 4) == 0 ? Set.of(x, y).size() * 0 : Map.of(y, 1, "x", 2).size() * 0;
        } catch (NullPointerException e) {
            return 1;
        } catch (IllegalArgumentException e) {
            return 2;
        }
    }
}
