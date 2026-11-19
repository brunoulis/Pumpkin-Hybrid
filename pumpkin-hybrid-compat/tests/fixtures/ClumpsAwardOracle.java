package compat.oracle;

import com.blamejared.clumps.helper.IClumpedOrb;
import java.util.TreeMap;
import net.fabricmc.api.DedicatedServerModInitializer;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerLifecycleEvents;
import net.fabricmc.fabric.api.event.lifecycle.v1.ServerTickEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.entity.ExperienceOrb;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;

public final class ClumpsAwardOracle implements DedicatedServerModInitializer {
    private boolean tested;

    @Override
    public void onInitializeServer() {
        ServerLifecycleEvents.SERVER_STARTED.register(server -> server.overworld().setChunkForced(0, 0, true));
        ServerTickEvents.END_SERVER_TICK.register(server -> {
            var level = server.overworld();
            if (tested || !level.isPositionEntityTicking(new BlockPos(3, 150, 5))) return;
            tested = true;
            var fresh = new Vec3(3.5, 150, 5.5);
            ExperienceOrb.award(level, fresh, 11);
            dump(level, "fresh", fresh);
            var existing = new Vec3(6.5, 150, 5.5);
            var orb = new ExperienceOrb(level, existing.x, existing.y, existing.z, 3);
            level.addFreshEntity(orb);
            try {
                var age = ExperienceOrb.class.getDeclaredField("age");
                age.setAccessible(true);
                age.setInt(orb, 42);
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
            ExperienceOrb.award(level, existing, 7);
            dump(level, "existing", existing);
            var far = new Vec3(9.5, 150, 5.5);
            level.addFreshEntity(new ExperienceOrb(level, far.x + 0.875, far.y, far.z, 3));
            ExperienceOrb.award(level, far, 1);
            dump(level, "far", far);
            var zero = new Vec3(13.5, 150, 5.5);
            ExperienceOrb.award(level, zero, 0);
            dump(level, "zero", zero);
        });
    }
    private static void dump(ServerLevel level, String label, Vec3 pos) {
        var orbs = level.getEntities(EntityTypeTest.forClass(ExperienceOrb.class),
            AABB.ofSize(pos, 2.5, 2, 2), ExperienceOrb::isAlive);
        for (var orb : orbs) {
            try {
                var age = ExperienceOrb.class.getDeclaredField("age");
                age.setAccessible(true);
                var count = ExperienceOrb.class.getDeclaredField("count");
                count.setAccessible(true);
                System.out.printf("CLUMPS_AWARD %s %s %d %d %d%n", label,
                    new TreeMap<>(((IClumpedOrb) orb).clumps$getClumpedMap()),
                    orb.getValue(), count.getInt(orb), age.getInt(orb));
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException(e);
            }
        }
        System.out.printf("CLUMPS_AWARD_ENTITIES %s %d%n", label, orbs.size());
    }
}
