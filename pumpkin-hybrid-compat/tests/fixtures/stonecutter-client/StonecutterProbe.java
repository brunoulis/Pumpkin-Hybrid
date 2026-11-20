package proof;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.message.v1.ClientReceiveMessageEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.inventory.StonecutterMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.crafting.display.SlotDisplayContext;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

public final class StonecutterProbe implements ClientModInitializer {
    private static final BlockPos CUTTER = new BlockPos(8, 101, 8);
    private boolean ready;

    private static String key(ItemStack stack) {
        return BuiltInRegistries.ITEM.getKey(stack.getItem()).toString();
    }

    @Override public void onInitializeClient() {
        var action = Path.of(System.getProperty("pumpkin.flight.action"));
        ClientReceiveMessageEvents.GAME.register((message, overlay) ->
            System.out.println("STONECUTTER_MESSAGE " + message.getString()));
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (player == null || client.gameMode == null || client.level == null) return;
            if (!ready) {
                ready = true;
                System.out.println("STONECUTTER_READY");
            }
            if (!Files.isRegularFile(action) || player.tickCount % 5 != 0) return;
            try {
                var parts = Files.readString(action).strip().split(" ");
                if (parts[0].equals("open")) {
                    if (player.distanceToSqr(Vec3.atCenterOf(CUTTER)) > 16
                        || !client.level.getBlockState(CUTTER).is(Blocks.STONECUTTER)) return;
                    Files.delete(action);
                    player.connection.send(new ServerboundPlayerLoadedPacket());
                    client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND,
                        new BlockHitResult(Vec3.atCenterOf(CUTTER).add(0, 0, 0.49), Direction.SOUTH, CUTTER, false));
                    System.out.println("STONECUTTER_OPEN");
                    return;
                }
                if (!(player.containerMenu instanceof StonecutterMenu menu)) return;
                if (parts[0].equals("insert") && key(player.getInventory().getItem(0)).equals(parts[1])) {
                    Files.delete(action);
                    client.gameMode.handleContainerInput(menu.containerId, 29, 0, ContainerInput.QUICK_MOVE, player);
                    System.out.println("STONECUTTER_INSERT " + parts[1]);
                } else if (parts[0].equals("choose") && key(menu.getSlot(0).getItem()).equals(parts[1])) {
                    var recipes = menu.getVisibleRecipes().entries();
                    var context = SlotDisplayContext.fromLevel(client.level);
                    var options = new ArrayList<String>();
                    int chosen = -1;
                    for (int index = 0; index < recipes.size(); index++) {
                        var stacks = recipes.get(index).recipe().optionDisplay().resolveForStacks(context);
                        for (var stack : stacks) {
                            options.add(key(stack) + "=" + stack.getCount());
                            if (key(stack).equals(parts[2])) chosen = index;
                        }
                    }
                    if (chosen < 0) return;
                    Files.delete(action);
                    client.gameMode.handleInventoryButtonClick(menu.containerId, chosen);
                    System.out.println("STONECUTTER_OPTIONS " + parts[1] + " " + String.join(",", options));
                } else if (parts[0].equals("take") && key(menu.getSlot(1).getItem()).equals(parts[1])) {
                    var count = menu.getSlot(1).getItem().getCount();
                    Files.delete(action);
                    client.gameMode.handleContainerInput(menu.containerId, 1, 0, ContainerInput.QUICK_MOVE, player);
                    System.out.println("STONECUTTER_TAKE " + parts[1] + " " + count);
                }
            } catch (IOException error) {
                throw new IllegalStateException(error);
            }
        });
    }
}
