package proof;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.protocol.game.ServerboundAttackPacket;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.resources.Identifier;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.effect.MobEffects;
import net.minecraft.world.entity.Display;
import net.minecraft.world.entity.Interaction;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.monster.cubemob.Slime;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

public final class FilamentProbe implements ClientModInitializer {
    private boolean ready;
    private int animationTicks;
    private int dyeTicks;
    private Integer attackedHitbox;
    private int lateAttackTicks;
    private int collisionTicks;
    private Integer observedCollider;
    private int drinkTicks;

    @Override
    public void onInitializeClient() {
        Path action = Path.of(System.getProperty("pumpkin.flight.action"));
        Identifier missing = Identifier.fromNamespaceAndPath("bil", "fixture_missing_model");
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            if (client.player == null || client.level == null) return;
            if (!ready) {
                ready = true;
                client.player.connection.send(new ServerboundPlayerLoadedPacket());
                System.out.println("FILAMENT_CLIENT_READY");
            }
            if (lateAttackTicks > 0 && --lateAttackTicks == 0) {
                System.out.println("FILAMENT_LATE_ATTACK_CONNECTED");
            }
            if (drinkTicks > 0 && (--drinkTicks == 0 || client.player.hasEffect(MobEffects.SLOWNESS))) {
                client.options.keyUse.setDown(false);
                drinkTicks = 0;
                var slowness = client.player.getEffect(MobEffects.SLOWNESS);
                int duration = slowness == null ? 0 : slowness.getDuration();
                System.out.printf("FILAMENT_DRANK %d %d%n", client.player.getMainHandItem().getCount(), duration);
            }

            boolean snapshot = false;
            try {
                if (Files.isRegularFile(action)) {
                    String request = Files.readString(action);
                    if (request.equals("animation")) {
                        animationTicks = 80;
                    } else if (request.equals("held")) {
                        var stack = client.player.getMainHandItem();
                        var model = stack.get(DataComponents.ITEM_MODEL);
                        var models = client.getModelManager();
                        boolean baked = model != null && models.getItemModel(model) != models.getItemModel(missing);
                        System.out.printf("FILAMENT_HELD %s %d %s %s %s %s %s %s%n",
                            stack.getItem(), stack.getCount(), model, baked, stack.getHoverName(),
                            stack.get(DataComponents.FOOD), stack.get(DataComponents.CONSUMABLE),
                            stack.get(DataComponents.LORE));
                    } else if (request.equals("drink")) {
                        client.options.keyUse.setDown(true);
                        client.gameMode.useItem(client.player, InteractionHand.MAIN_HAND);
                        drinkTicks = 80;
                    } else if (request.equals("vault")) {
                        var vault = new BlockPos(8, 201, 8);
                        var result = client.gameMode.useItemOn(client.player, InteractionHand.MAIN_HAND,
                            new BlockHitResult(new Vec3(8.5, 201.5, 8.99), Direction.SOUTH, vault, false));
                        System.out.printf("FILAMENT_VAULT_CLICK %s %s%n", client.player.getMainHandItem(), result);
                    } else if (request.equals("dye")) {
                        dyeTicks = 60;
                    } else if (request.equals("attack") || request.equals("hitbox")) {
                        for (var entity : client.level.entitiesForRendering()) {
                            if (!(entity instanceof Interaction target)
                                || target.distanceToSqr(9.5, 201, 8.5) > 0.01) continue;
                            var bounds = target.getBoundingBox();
                            System.out.printf(java.util.Locale.ROOT, "FILAMENT_HITBOX %.3f %.3f%n",
                                bounds.getXsize(), bounds.getYsize());
                            if (request.equals("attack")) {
                                attackedHitbox = target.getId();
                                client.gameMode.attack(client.player, target);
                            }
                            break;
                        }
                        System.out.println("FILAMENT_HITBOX_END");
                    } else if (request.equals("collision")) {
                        collisionTicks = 50;
                    } else if (request.equals("late-attack") && attackedHitbox != null) {
                        client.player.connection.send(new ServerboundAttackPacket(attackedHitbox));
                        lateAttackTicks = 20;
                    } else {
                        snapshot = true;
                    }
                    Files.delete(action);
                }
            } catch (IOException error) {
                throw new IllegalStateException(error);
            }
            if (collisionTicks > 0) {
                var player = client.player.position();
                System.out.printf(java.util.Locale.ROOT, "FILAMENT_COLLISION_PLAYER %.5f %.5f %.5f%n",
                    player.x, player.y, player.z);
                if (--collisionTicks == 0) {
                    for (var entity : client.level.entitiesForRendering()) {
                        if (!(entity instanceof Slime slime)
                            || slime.distanceToSqr(9.5, 201, 8.5) > 0.04) continue;
                        var bounds = slime.getBoundingBox();
                        var vehicle = slime.getVehicle();
                        observedCollider = slime.getId();
                        System.out.printf(java.util.Locale.ROOT,
                            "FILAMENT_COLLIDER %d %.5f %.5f %.5f %.5f %.5f %s %s %s %s %s%n",
                            slime.getSize(), slime.getAttributeValue(Attributes.SCALE),
                            bounds.getXsize(), bounds.getYsize(), slime.getX(), slime.getY(),
                            slime.isInvisible(), slime.isSilent(), slime.isNoGravity(),
                            slime.isPushable(), vehicle == null ? "none" : vehicle.getType());
                    }
                    System.out.println("FILAMENT_COLLISION_END");
                }
            }
            if (!snapshot && animationTicks == 0 && dyeTicks == 0) return;

            var models = client.getModelManager();
            for (var entity : client.level.entitiesForRendering()) {
                if (!(entity instanceof Display.ItemDisplay display)) continue;
                if (display.distanceToSqr(9.5, 201, 8.5) > 144.0) continue;
                var id = display.getSlot(0).get().get(DataComponents.ITEM_MODEL);
                if (id == null || !id.getNamespace().equals("bil")) continue;
                var pos = display.position();
                if (snapshot) {
                    boolean baked = models.getItemModel(id) != models.getItemModel(missing);
                    System.out.printf("FILAMENT_PART %s %s %s %s %s%n",
                        id, pos.x, pos.y, pos.z, baked);
                }
                if (animationTicks > 0 && display.renderState() != null) {
                    var pose = display.renderState().transformation().get(1.0F).getMatrix();
                    System.out.printf(java.util.Locale.ROOT, "FILAMENT_POSE %s %.5f %.5f %.5f %.5f%n",
                        id, pos.x, pos.z, pose.m31(), pose.m12());
                }
                if (dyeTicks > 0) {
                    var color = display.getSlot(0).get().get(DataComponents.DYED_COLOR);
                    System.out.printf("FILAMENT_DYE %d %s %s%n", dyeTicks, id,
                        color == null ? "none" : Integer.toHexString(color.rgb()));
                }
            }
            if (snapshot) {
                if ((attackedHitbox != null && client.level.getEntity(attackedHitbox) != null)
                    || (observedCollider != null && client.level.getEntity(observedCollider) != null)) {
                    System.out.println("FILAMENT_AUXILIARY_PRESENT");
                }
                System.out.println("FILAMENT_END");
            }
            if (animationTicks > 0 && --animationTicks == 0) {
                System.out.println("FILAMENT_ANIMATION_END");
            }
            if (dyeTicks > 0 && --dyeTicks == 0) {
                System.out.println("FILAMENT_DYE_END");
            }
        });
    }
}
