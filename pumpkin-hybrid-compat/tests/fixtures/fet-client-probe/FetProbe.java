package probe.fet;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.fabricmc.fabric.api.client.message.v1.ClientReceiveMessageEvents;
import net.minecraft.client.Minecraft;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ServerboundClientCommandPacket;
import net.minecraft.network.protocol.game.ServerboundPlayerActionPacket;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.AnvilMenu;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * Player hooks with a real client: on request, drops the held item, eats it to the end,
 * brushes a block, breaks or mines a block, respawns, or repairs the held item in an anvil with the second hotbar slot's,
 * and reports what the client saw. Requests come one per file, at `pumpkin.fet.action`.
 * `command <line>` sends a command as the player, `chat <text>` a chat message. Every system message the client shows is
 * printed as `FET_CHAT`, its text with each colour as `[colour]`.
 */
public final class FetProbe implements ClientModInitializer {
    private boolean ready;
    private String[] request;
    private int stage;
    private int wait;

    @Override public void onInitializeClient() {
        Path action = Path.of(System.getProperty("pumpkin.fet.action"));
        ClientReceiveMessageEvents.GAME.register((message, overlay) -> print(overlay ? "FET_ACTIONBAR " : "FET_CHAT ", message));
        // A player's chat message, as the client shows it.
        ClientReceiveMessageEvents.CHAT.register((message, signed, sender, params, time) -> print("FET_CHAT ", message));
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (player == null || client.level == null) {
                return;
            }
            if (!ready) {
                ready = true;
                player.connection.send(new ServerboundPlayerLoadedPacket());
                System.out.println("FET_READY");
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

    private static final String COLOURS = "0123456789abcdef";
    private static final String[] NAMES = {"black", "dark_blue", "dark_green", "dark_aqua", "dark_red", "dark_purple",
        "gold", "gray", "dark_gray", "blue", "green", "aqua", "red", "light_purple", "yellow", "white"};

    /**
     * A message as `FET_CHAT` lines: its text with the style it shows, written as `[colour]` or
     * `[colour,bold,...]` where it changes, whether a component's style or a legacy `§` code in
     * the text gives it (a colour code clears the formats, as the client draws it), and a line
     * break starting another line, as a second message would.
     */
    private static void print(String prefix, net.minecraft.network.chat.Component message) {
        StringBuilder line = new StringBuilder(prefix);
        String[] shown = {""};
        message.visit((style, text) -> {
            String colour = style.getColor() == null ? "" : style.getColor().serialize();
            java.util.TreeSet<String> formats = new java.util.TreeSet<>();
            if (style.isBold()) formats.add("bold");
            if (style.isItalic()) formats.add("italic");
            if (style.isUnderlined()) formats.add("underlined");
            if (style.isStrikethrough()) formats.add("strikethrough");
            if (style.isObfuscated()) formats.add("obfuscated");
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if (c == '\n') {
                    System.out.println(line);
                    line.setLength(0);
                    line.append(prefix);
                    shown[0] = "";
                    continue;
                }
                if (c == '\u00a7' && i + 13 < text.length() && Character.toLowerCase(text.charAt(i + 1)) == 'x') {
                    StringBuilder hex = new StringBuilder("#");
                    for (int digit = 0; digit < 6; digit++) {
                        hex.append(Character.toUpperCase(text.charAt(i + 3 + digit * 2)));
                    }
                    colour = hex.toString();
                    formats.clear();
                    i += 13;
                    continue;
                }
                if (c == '\u00a7' && i + 1 < text.length()) {
                    char code = Character.toLowerCase(text.charAt(++i));
                    int at = COLOURS.indexOf(code);
                    if (at >= 0) {
                        colour = NAMES[at];
                        formats.clear();
                    } else if (code == 'r') {
                        colour = "";
                        formats.clear();
                    } else {
                        String format = switch (code) {
                            case 'k' -> "obfuscated";
                            case 'l' -> "bold";
                            case 'm' -> "strikethrough";
                            case 'n' -> "underlined";
                            case 'o' -> "italic";
                            default -> null;
                        };
                        if (format != null) formats.add(format);
                    }
                    continue;
                }
                String style2 = colour + (formats.isEmpty() ? "" : (colour.isEmpty() ? "" : ",") + String.join(",", formats));
                if (!style2.equals(shown[0])) {
                    line.append('[').append(style2).append(']');
                    shown[0] = style2;
                }
                line.append(c);
            }
            return java.util.Optional.empty();
        }, net.minecraft.network.chat.Style.EMPTY);
        System.out.println(line);
    }

    private void done(String line) {
        System.out.println(line);
        request = null;
    }

    private static BlockPos at(String[] request) {
        return new BlockPos(Integer.parseInt(request[1]), Integer.parseInt(request[2]), Integer.parseInt(request[3]));
    }

    private void step(Minecraft client) {
        var player = client.player;
        switch (request[0]) {
            // As the drop key: one of the held stack.
            case "drop" -> {
                player.connection.send(new ServerboundPlayerActionPacket(ServerboundPlayerActionPacket.Action.DROP_ITEM, BlockPos.ZERO, Direction.DOWN));
                done("FET_DROPPED");
            }
            // Holds use until the item is used up, as a player eating.
            case "eat" -> {
                if (stage == 0) {
                    client.gameMode.useItem(player, InteractionHand.MAIN_HAND);
                    client.options.keyUse.setDown(true);
                    stage = 1;
                    wait = 60;
                } else {
                    client.options.keyUse.setDown(false);
                    client.gameMode.releaseUsingItem(player);
                    done("FET_ATE " + BuiltInRegistries.ITEM.getKey(player.getMainHandItem().getItem()) + "x" + player.getMainHandItem().getCount());
                }
            }
            // brush x y z: the player looks at the block; uses the brush on it and holds.
            case "brush" -> {
                BlockPos target = at(request);
                if (stage == 0) {
                    client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND, new BlockHitResult(Vec3.atCenterOf(target), Direction.UP, target, false));
                    client.options.keyUse.setDown(true);
                    stage = 1;
                    wait = 160;
                } else {
                    client.options.keyUse.setDown(false);
                    client.gameMode.releaseUsingItem(player);
                    done("FET_BRUSHED " + BuiltInRegistries.BLOCK.getKey(client.level.getBlockState(target).getBlock()));
                }
            }
            // repair x y z: opens the anvil, puts the held item in its first slot and the second
            // hotbar slot's in its second, and reports the result.
            case "repair" -> {
                if (stage == 0) {
                    BlockPos target = at(request);
                    client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND, new BlockHitResult(Vec3.atCenterOf(target), Direction.UP, target, false));
                    stage = 1;
                    wait = 40;
                } else if (stage == 1) {
                    if (!(player.containerMenu instanceof AnvilMenu menu)) {
                        done("FET_ANVIL none");
                        return;
                    }
                    int hotbar = menu.slots.size() - 9;
                    client.gameMode.handleContainerInput(menu.containerId, hotbar, 0, ContainerInput.PICKUP, player);
                    client.gameMode.handleContainerInput(menu.containerId, AnvilMenu.INPUT_SLOT, 0, ContainerInput.PICKUP, player);
                    client.gameMode.handleContainerInput(menu.containerId, hotbar + 1, 0, ContainerInput.PICKUP, player);
                    client.gameMode.handleContainerInput(menu.containerId, AnvilMenu.ADDITIONAL_SLOT, 0, ContainerInput.PICKUP, player);
                    stage = 2;
                    wait = 20;
                } else {
                    AnvilMenu menu = (AnvilMenu) player.containerMenu;
                    var result = menu.getSlot(AnvilMenu.RESULT_SLOT).getItem();
                    String line = "FET_ANVIL result=" + BuiltInRegistries.ITEM.getKey(result.getItem()) + "x" + result.getCount()
                        + " damage=" + result.getDamageValue() + " cost=" + menu.getCost();
                    player.closeContainer();
                    done(line);
                }
            }
            // break x y z: starts breaking the block, which a creative player breaks at once,
            // and reports the block the client sees once the server answered.
            case "break" -> {
                BlockPos target = at(request);
                if (stage == 0) {
                    client.gameMode.startDestroyBlock(target, Direction.UP);
                    stage = 1;
                    wait = 20;
                } else {
                    done("FET_BROKE " + BuiltInRegistries.BLOCK.getKey(client.level.getBlockState(target).getBlock()));
                }
            }
            // mine x y z: holds attack on the block, as a survival player mining it, until it
            // goes or 200 ticks pass, and reports what the client then sees there.
            case "mine" -> {
                BlockPos target = at(request);
                if (stage == 0) {
                    client.gameMode.startDestroyBlock(target, Direction.UP);
                    stage = 1;
                } else if (stage < 200 && !client.level.getBlockState(target).isAir()) {
                    client.gameMode.continueDestroyBlock(target, Direction.UP);
                    stage++;
                } else {
                    client.gameMode.stopDestroyBlock();
                    done("FET_MINED " + BuiltInRegistries.BLOCK.getKey(client.level.getBlockState(target).getBlock()) + " ticks=" + stage);
                }
            }
            // As the death screen's respawn button.
            case "respawn" -> {
                player.connection.send(new ServerboundClientCommandPacket(ServerboundClientCommandPacket.Action.PERFORM_RESPAWN));
                done("FET_RESPAWNED");
            }
            case "chat" -> {
                player.connection.sendChat(String.join(" ", java.util.Arrays.copyOfRange(request, 1, request.length)));
                done("FET_SENT");
            }
            case "command" -> {
                player.connection.sendCommand(String.join(" ", java.util.Arrays.copyOfRange(request, 1, request.length)));
                done("FET_SENT");
            }
            default -> done("FET_UNKNOWN " + String.join(" ", request));
        }
    }
}
