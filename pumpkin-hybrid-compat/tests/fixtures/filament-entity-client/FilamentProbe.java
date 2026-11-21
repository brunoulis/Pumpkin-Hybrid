package proof;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;

import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.protocol.game.ServerboundPlayerLoadedPacket;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.Display;

public final class FilamentProbe implements ClientModInitializer {
    private boolean ready;
    private int animationTicks;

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

            boolean snapshot = false;
            try {
                if (Files.isRegularFile(action)) {
                    if (Files.readString(action).equals("animation")) {
                        animationTicks = 80;
                    } else {
                        snapshot = true;
                    }
                    Files.delete(action);
                }
            } catch (IOException error) {
                throw new IllegalStateException(error);
            }
            if (!snapshot && animationTicks == 0) return;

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
            }
            if (snapshot) System.out.println("FILAMENT_END");
            if (animationTicks > 0 && --animationTicks == 0) {
                System.out.println("FILAMENT_ANIMATION_END");
            }
        });
    }
}
