package probe.tome;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.network.protocol.game.ServerboundRenameItemPacket;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * XP Tome's client proof: on request, uses the held item, sneaking or not, or renames it in an
 * anvil and reports the anvil's result and cost. Requests come one per file, written to the
 * path of `pumpkin.tome.action`.
 */
public final class TomeProbe implements ClientModInitializer {
    private boolean ready;
    private String[] request;
    private int stage;
    private int wait;

    @Override public void onInitializeClient() {
        Path action = Path.of(System.getProperty("pumpkin.tome.action"));
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (player == null || client.level == null) {
                return;
            }
            if (!ready) {
                ready = true;
                player.connection.send(new ServerboundPlayerLoadedPacket());
                System.out.println("TOME_READY");
            }
            if (request == null) {
                if (!Files.isRegularFile(action)) {
                    return;
                }
                try {
                    request = Files.readString(action).strip().split(" ");
                    Files.delete(action);
                } catch (IOException error) {
                    throw new IllegalStateException(error);
                }
                stage = 0;
                wait = 0;
            }
            if (wait > 0) {
                wait--;
                return;
            }
            step(client);
        });
    }

    private void done(String line) {
        System.out.println(line);
        request = null;
    }

    private void step(Minecraft client) {
        var player = client.player;
        switch (request[0]) {
            case "use" -> done("TOME_USED " + client.gameMode.useItem(player, InteractionHand.MAIN_HAND));
            case "sneak_use" -> {
                // The sneak reaches the server with the player's input before the use.
                if (stage == 0) {
                    client.options.keyShift.setDown(true);
                    stage = 1;
                    wait = 5;
                } else if (stage == 1) {
                    System.out.println("TOME_USED " + client.gameMode.useItem(player, InteractionHand.MAIN_HAND));
                    stage = 2;
                    wait = 5;
                } else {
                    client.options.keyShift.setDown(false);
                    done("TOME_SNEAK_DONE");
                }
            }
            case "anvil" -> {
                // anvil x y z name: open it, put the held item in its first slot, rename it.
                if (stage == 0) {
                    BlockPos at = new BlockPos(Integer.parseInt(request[1]), Integer.parseInt(request[2]), Integer.parseInt(request[3]));
                    client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND, new BlockHitResult(Vec3.atCenterOf(at), Direction.UP, at, false));
                    stage = 1;
                    wait = 40;
                } else if (stage == 1) {
                    if (!(player.containerMenu instanceof AnvilMenu menu)) {
                        done("TOME_ANVIL none");
                        return;
                    }
                    int held = menu.slots.size() - 9 + player.getInventory().getSelectedSlot();
                    client.gameMode.handleContainerInput(menu.containerId, held, 0, ContainerInput.PICKUP, player);
                    client.gameMode.handleContainerInput(menu.containerId, AnvilMenu.INPUT_SLOT, 0, ContainerInput.PICKUP, player);
                    stage = 2;
                    wait = 10;
                } else if (stage == 2) {
                    AnvilMenu menu = (AnvilMenu) player.containerMenu;
                    menu.setItemName(request[4]);
                    player.connection.send(new ServerboundRenameItemPacket(request[4]));
                    stage = 3;
                    wait = 20;
                } else {
                    AnvilMenu menu = (AnvilMenu) player.containerMenu;
                    var result = menu.getSlot(AnvilMenu.RESULT_SLOT).getItem();
                    String line = "TOME_ANVIL result=" + BuiltInRegistries.ITEM.getKey(result.getItem()) + "x" + result.getCount()
                        + " name=" + result.getHoverName().getString() + " cost=" + menu.getCost();
                    player.closeContainer();
                    done(line);
                }
            }
            default -> done("TOME_UNKNOWN " + String.join(" ", request));
        }
    }
}
