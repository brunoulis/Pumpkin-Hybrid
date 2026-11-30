package probe.neo;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.commands.Commands;
import net.minecraft.network.chat.Component;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.bus.api.SubscribeEvent;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.event.lifecycle.FMLCommonSetupEvent;
import net.neoforged.fml.event.lifecycle.FMLLoadCompleteEvent;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import net.neoforged.neoforge.event.server.ServerStartedEvent;
import net.neoforged.neoforge.event.server.ServerStartingEvent;

/**
 * NeoForge's event bus, every way a mod uses it: the @Mod constructor with the mod bus and its
 * container, addListener with a method reference and with lambdas at two priorities, and
 * register of a class (static @SubscribeEvent methods, with priorities) and of an instance.
 * `/busprobe` answers the calls in the order they came.
 */
@Mod("busprobe")
public final class BusProbe {
    static final List<String> CALLS = new ArrayList<>();

    public BusProbe(IEventBus modBus, ModContainer container) {
        CALLS.add("ctor:" + container.getModId());
        modBus.addListener(this::setup);
        modBus.addListener((FMLLoadCompleteEvent event) -> CALLS.add("complete:normal"));
        modBus.addListener(EventPriority.HIGH, (FMLLoadCompleteEvent event) -> CALLS.add("complete:high"));
        NeoForge.EVENT_BUS.register(StaticListeners.class);
        NeoForge.EVENT_BUS.register(new InstanceListeners("inst"));
    }

    private void setup(FMLCommonSetupEvent event) {
        CALLS.add("setup");
    }

    public static final class StaticListeners {
        @SubscribeEvent(priority = EventPriority.LOWEST)
        public static void lowest(ServerStartingEvent event) {
            CALLS.add("starting:lowest");
        }

        @SubscribeEvent(priority = EventPriority.HIGHEST)
        public static void highest(ServerStartingEvent event) {
            CALLS.add("starting:highest:" + (event.getServer() != null));
        }

        @SubscribeEvent
        public static void commands(RegisterCommandsEvent event) {
            event.getDispatcher().register(Commands.literal("busprobe").executes(context -> {
                context.getSource().sendSuccess(() -> Component.literal(String.join(",", CALLS)), false);
                return CALLS.size();
            }));
        }
    }

    public static final class InstanceListeners {
        private final String name;

        InstanceListeners(String name) {
            this.name = name;
        }

        @SubscribeEvent
        public void starting(ServerStartingEvent event) {
            CALLS.add("starting:" + name);
        }

        @SubscribeEvent
        public void started(ServerStartedEvent event) {
            CALLS.add("started");
        }
    }
}
