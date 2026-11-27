// The collection models as the frontend compiles them for a mod: this class names a Minecraft
// class, so the models of src/aot/jdk join and the rewrites apply. Run like NumbersCheck, with
// models.py writing the cases, against Minecraft's JAR on the class path.
import java.util.*;

public class ModelsCheck {
    /** Keeps the JAR compiled against the server's classes. */
    public static int server(net.minecraft.core.BlockPos pos) {
        return pos.getX();
    }

    /** An identity set of `n` objects: added twice, probed, then copied in with `addAll`. */
    public static int identitySet(int n, int probes) {
        n = Math.floorMod(n, 40);
        Set<int[]> set = Collections.newSetFromMap(new IdentityHashMap<>());
        List<int[]> objects = new ArrayList<>();
        for (int i = 0; i < n; i++) objects.add(new int[] {i});
        int added = 0;
        for (int[] o : objects) if (set.add(o)) added++;
        for (int[] o : objects) if (set.add(o)) added += 100;
        Set<int[]> copy = Collections.newSetFromMap(new IdentityHashMap<>());
        copy.addAll(objects);
        int found = 0;
        for (int k = 0; k < Math.floorMod(probes, 50); k++) {
            if (!objects.isEmpty() && copy.contains(objects.get(k % objects.size()))) found++;
            if (copy.contains(new int[] {k})) found += 1000;
        }
        return added * 1_000_000 + set.size() * 10_000 + copy.size() * 100 + found;
    }

    /** Shuffles, filters and sorts a list of numbers, as the city's growth does. */
    public static long lists(int seed, int n) {
        Random random = new Random(seed);
        List<int[]> list = new ArrayList<>();
        for (int i = 0; i < Math.floorMod(n, 60); i++) list.add(new int[] {random.nextInt(20), i});
        List<int[]> copy = new ArrayList<>(list);
        for (int i = copy.size() - 1; i > 0; i--) Collections.swap(copy, i, random.nextInt(i + 1));
        copy.removeIf(e -> e[0] % 3 == 0);
        copy.sort(Comparator.comparingDouble(e -> e[0] * 0.5));
        List<int[]> all = new ArrayList<>();
        all.addAll(copy);
        all.addAll(list);
        long hash = all.size();
        for (int[] e : all) hash = hash * 31 + e[0] * 100 + e[1];
        return hash;
    }

    public static int sum(int n) {
        Map<String, Integer> weights = new LinkedHashMap<>();
        for (int i = 0; i < Math.floorMod(n, 30); i++) weights.put("w" + i, i * 7 - 3);
        return weights.values().stream().mapToInt(Integer::intValue).sum();
    }
}
