package compat.oracle;

import com.blamejared.clumps.helper.IClumpedOrb;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.TreeMap;
import net.fabricmc.api.DedicatedServerModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.ExperienceOrb;

public final class ClumpsOracle implements DedicatedServerModInitializer {
    @Override
    public void onInitializeServer() {
        ServerLifecycleEvents.SERVER_STARTED.register(server -> {
            var orb = new ExperienceOrb(server.overworld(), 0, 100, 0, 1);
            var clumps = (IClumpedOrb) orb;
            check(orb, clumps, "empty", Map.of());
            check(orb, clumps, "normal", Map.of(3, 1, 7, 1));
            check(orb, clumps, "repeated", Map.of(3, 8, 7, 1));
            check(orb, clumps, "product-overflow", Map.of(Integer.MAX_VALUE, 2));
            check(orb, clumps, "sum-overflow", Map.of(Integer.MAX_VALUE, 1, 1, 1));
            check(orb, clumps, "positive-wrap", Map.of(Integer.MAX_VALUE, 2, 3, 1));
            check(orb, clumps, "cancellation", Map.of(1, -1, -1, -1));
            check(orb, clumps, "zero", Map.of(0, 10));
            for (int seed = 0; seed < 256; seed++) {
                var entries = new LinkedHashMap<Integer, Integer>();
                for (int index = 0; index < seed % 17; index++) {
                    int value = Integer.rotateLeft(0x9e3779b9 * (seed + 1), index * 3) ^ index;
                    int count = 1664525 * (seed + 1) + 1013904223 * (index + 1);
                    entries.put(value, count);
                }
                check(orb, clumps, Integer.toString(seed), entries);
            }
            merge(server.overworld(), "repeated", Map.of(3, 2, 7, 1), Map.of(3, 1), 42, 17);
            merge(server.overworld(), "wrapped", Map.of(7, Integer.MAX_VALUE), Map.of(7, 1), 4, 19);
        });
    }

    private static void check(ExperienceOrb orb, IClumpedOrb clumps,
                              String name, Map<Integer, Integer> input) {
        clumps.clumps$setClumpedMap(input);
        boolean positive = clumps.clumps$resolve();
        System.out.printf("CLUMPS_ORACLE %s:%d:%b%n", name, orb.getValue(), positive);
    }

    private static void merge(ServerLevel level, String name, Map<Integer, Integer> leftEntries,
                              Map<Integer, Integer> rightEntries, int leftAge, int rightAge) {
        try {
            var left = new ExperienceOrb(level, 0, 100, 0, 1);
            var right = new ExperienceOrb(level, 0, 100, 0, 1);
            var clumps = (IClumpedOrb) left;
            clumps.clumps$setClumpedMap(leftEntries);
            ((IClumpedOrb) right).clumps$setClumpedMap(rightEntries);
            var age = ExperienceOrb.class.getDeclaredField("age");
            age.setAccessible(true);
            age.setInt(left, leftAge);
            age.setInt(right, rightAge);
            var count = ExperienceOrb.class.getDeclaredField("count");
            count.setAccessible(true);
            var merge = ExperienceOrb.class.getDeclaredMethod("merge", ExperienceOrb.class);
            merge.setAccessible(true);
            merge.invoke(left, right);
            System.out.printf("CLUMPS_MERGE %s:%s:%d:%d:%d:%b%n", name,
                new TreeMap<>(clumps.clumps$getClumpedMap()), age.getInt(left), count.getInt(left),
                left.getValue(), right.isRemoved());
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException("Cannot inspect Clumps on Fabric 26.3", error);
        }
    }
}
