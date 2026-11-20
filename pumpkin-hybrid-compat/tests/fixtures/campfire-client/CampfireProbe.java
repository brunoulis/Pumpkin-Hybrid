package proof;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.message.v1.ClientReceiveMessageEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

public final class CampfireProbe implements ClientModInitializer {
    private static final BlockPos FIRE = new BlockPos(8, 101, 8);
    private boolean ready;

    @Override public void onInitializeClient() {
        Path action = Path.of(System.getProperty("pumpkin.flight.action"));
        ClientReceiveMessageEvents.GAME.register((message, overlay) ->
            System.out.println("CAMPFIRE_MESSAGE " + message.getString()));
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (player == null || client.gameMode == null || client.level == null) {
                return;
            }
            if (!ready) {
                ready = true;
                System.out.println("CAMPFIRE_READY");
            }
            if (player.distanceToSqr(Vec3.atCenterOf(FIRE)) > 16
                || !client.level.getBlockState(FIRE).is(Blocks.CAMPFIRE)
                || !Files.isRegularFile(action)) {
                return;
            }
            try {
                var ingredient = Files.readString(action).strip();
                if (!BuiltInRegistries.ITEM.getKey(player.getMainHandItem().getItem())
                    .toString().equals(ingredient)) {
                    return;
                }
                Files.delete(action);
                player.connection.send(new ServerboundPlayerLoadedPacket());
                client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND,
                    new BlockHitResult(Vec3.atCenterOf(FIRE).add(0, 0, 0.49),
                        Direction.SOUTH, FIRE, false));
                System.out.println("CAMPFIRE_CLICK " + ingredient);
            } catch (IOException error) {
                throw new IllegalStateException(error);
            }
        });
    }
}
