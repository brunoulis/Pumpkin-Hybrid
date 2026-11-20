package proof;

import java.util.HashSet;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.FontDescription;
import net.minecraft.resources.Identifier;

public final class AdvancementProbe implements ClientModInitializer {
    private static final String[] IDS = {"d_m:root2", "d_m:blasting_copper_block"};
    private final HashSet<Identifier> reported = new HashSet<>();

    @Override public void onInitializeClient() {
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var connection = client.getConnection();
            if (connection == null) return;
            var advancements = connection.getAdvancements();
            for (String name : IDS) {
                var id = Identifier.parse(name);
                if (reported.contains(id)) continue;
                var holder = advancements.get(id);
                if (holder == null) continue;
                var progress = advancements.progress().get(holder);
                var display = holder.value().display().orElse(null);
                if (progress == null || !progress.isDone() || display == null) continue;
                reported.add(id);
                System.out.println("ADVANCEMENT_DISPLAY " + id + " " + describe(display.title())
                    + " | " + describe(display.description()));
            }
        });
    }

    private static String describe(Component component) {
        var style = component.getStyle();
        var color = style.getColor();
        var font = style.getFont();
        return component.getString() + " / " + (color == null ? "none" : color.serialize())
            + " / " + (font instanceof FontDescription.Resource resource ? resource.id() : font);
    }
}
