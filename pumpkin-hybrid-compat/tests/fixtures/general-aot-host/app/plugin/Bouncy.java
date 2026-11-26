package plugin;

import srv.Block;
import srv.Entity;
import srv.Mob;
import srv.Vec;
import srv.World;

/** A plugin block over a server class: `this` and every object it touches are the server's. */
public final class Bouncy extends Block {
    public Bouncy() {
        super(1);
    }

    @Override
    public void fallOn(World world, Entity entity, double distance) {
        if (entity.isShiftKeyDown()) {
            super.fallOn(world, entity, distance);
            return;
        }
        entity.causeFallDamage(distance, 0.0F);
        Vec motion = entity.getDeltaMovement();
        if (motion.y < 0.0) {
            entity.setDeltaMovement(motion.x, Math.sqrt(distance * 2.0 * 0.08) * 0.6, motion.z);
        }
        if (entity instanceof Mob mob) {
            mob.fallDistance = 0.0;
        }
        Vec made = new Vec(1.0, 2.0, 3.0);
        entity.setDeltaMovement(made.x, made.y, World.OVERWORLD == world ? 1.0 : 0.0);
    }

    /** A server `Iterable` iterates on the server. */
    public static int count(World world) {
        int found = 0;
        for (Vec position : world.around()) {
            found += (int) position.x;
        }
        return found;
    }
}
