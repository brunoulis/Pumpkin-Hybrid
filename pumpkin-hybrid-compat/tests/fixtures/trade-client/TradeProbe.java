package proof;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.npc.villager.AbstractVillager;
import net.minecraft.world.inventory.MerchantMenu;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.EntityHitResult;

/** Opens the nearest merchant on request and prints the offers the server sent. */
public final class TradeProbe implements ClientModInitializer {
    private boolean ready;
    private boolean waiting;

    private static String stack(ItemStack stack) {
        if (stack.isEmpty()) return "-";
        return BuiltInRegistries.ITEM.getKey(stack.getItem()) + "x" + stack.getCount() + stack.getComponentsPatch();
    }

    @Override public void onInitializeClient() {
        Path action = Path.of(System.getProperty("pumpkin.flight.action"));
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (player == null || client.level == null || client.gameMode == null) return;
            if (!ready) {
                ready = true;
                player.connection.send(new ServerboundPlayerLoadedPacket());
                System.out.println("TRADE_READY");
            }
            if (waiting && player.containerMenu instanceof MerchantMenu menu && !menu.getOffers().isEmpty()) {
                waiting = false;
                var offers = menu.getOffers();
                for (int i = 0; i < offers.size(); i++) {
                    var offer = offers.get(i);
                    System.out.println("TRADE_OFFER " + i + " a=" + stack(offer.getBaseCostA())
                        + " b=" + stack(offer.getCostB()) + " r=" + stack(offer.getResult())
                        + " max=" + offer.getMaxUses() + " xp=" + offer.getXp()
                        + " mult=" + offer.getPriceMultiplier() + " demand=" + offer.getDemand()
                        + " special=" + offer.getSpecialPriceDiff());
                }
                System.out.println("TRADE_DONE " + offers.size() + " level=" + menu.getTraderLevel());
                player.closeContainer();
                return;
            }
            if (!Files.isRegularFile(action)) return;
            try {
                String request = Files.readString(action).strip();
                if (!request.equals("trade")) return;
                Entity nearest = null;
                for (Entity entity : client.level.entitiesForRendering()) {
                    if (entity instanceof AbstractVillager && player.distanceTo(entity) < 6
                        && (nearest == null || player.distanceTo(entity) < player.distanceTo(nearest))) {
                        nearest = entity;
                    }
                }
                if (nearest == null) {
                    if (player.tickCount % 40 == 0) {
                        var seen = new StringBuilder();
                        for (Entity entity : client.level.entitiesForRendering()) {
                            if (entity != player && player.distanceTo(entity) < 32) {
                                seen.append(' ').append(BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()))
                                    .append('@').append(entity.blockPosition().toShortString());
                            }
                        }
                        System.out.println("TRADE_NONE player@" + player.blockPosition().toShortString() + seen);
                    }
                    return;
                }
                Files.delete(action);
                waiting = true;
                var result = client.gameMode.interact(player, nearest, new EntityHitResult(nearest), InteractionHand.MAIN_HAND);
                System.out.println("TRADE_INTERACT " + BuiltInRegistries.ENTITY_TYPE.getKey(nearest.getType()) + " " + result);
            } catch (IOException error) {
                throw new IllegalStateException(error);
            }
        });
    }
}
