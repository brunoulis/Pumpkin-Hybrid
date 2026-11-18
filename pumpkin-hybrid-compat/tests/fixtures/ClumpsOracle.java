package compat.oracle;

import com.blamejared.clumps.helper.IClumpedOrb;
import java.util.LinkedHashMap;
import java.util.Map;
import net.fabricmc.api.DedicatedServerModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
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
        });
    }

    private static void check(ExperienceOrb orb, IClumpedOrb clumps,
                              String name, Map<Integer, Integer> input) {
        clumps.clumps$setClumpedMap(input);
        boolean positive = clumps.clumps$resolve();
        System.out.printf("CLUMPS_ORACLE %s:%d:%b%n", name, orb.getValue(), positive);
    }
}
