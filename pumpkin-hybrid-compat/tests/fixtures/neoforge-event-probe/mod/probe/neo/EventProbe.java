package probe.neo;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.commands.Commands;
import net.minecraft.core.BlockPos;
import net.minecraft.network.chat.Component;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.block.Blocks;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;
import net.neoforged.bus.api.SubscribeEvent;
import net.neoforged.fml.common.Mod;
import net.neoforged.neoforge.common.NeoForge;
import net.neoforged.neoforge.event.RegisterCommandsEvent;
import net.neoforged.neoforge.event.entity.EntityJoinLevelEvent;
import net.neoforged.neoforge.event.entity.player.PlayerEvent;
import net.neoforged.neoforge.event.level.BlockEvent;
import net.neoforged.neoforge.event.level.LevelEvent;
import net.neoforged.neoforge.event.level.block.BreakBlockEvent;
import net.neoforged.neoforge.event.server.ServerStartingEvent;
import net.neoforged.neoforge.event.tick.LevelTickEvent;
import net.neoforged.neoforge.event.tick.ServerTickEvent;

/**
 * NeoForge's game events a server mod listens to: level loads, the first server and level
 * ticks, a player's join, login, respawn and logout, a block a player breaks (cancelled for a
 * gold block, so the normal listener misses it and a `receiveCanceled` one sees it), and the
 * neighbour notification of a redstone block. `/eventprobe` answers them in the order they came.
 */
@Mod("eventprobe")
public final class EventProbe {
    static final List<String> CALLS = new ArrayList<>();
    static final List<String> ONCE = new ArrayList<>();

    public EventProbe(IEventBus modBus) {
        NeoForge.EVENT_BUS.register(EventProbe.class);
        NeoForge.EVENT_BUS.addListener(EventPriority.LOW, true, (BreakBlockEvent event) -> CALLS.add("break:seen:" + event.isCanceled()));
    }

    private static void once(String call) {
        if (!ONCE.contains(call)) {
            ONCE.add(call);
            CALLS.add(call);
        }
    }

    private static String at(BlockPos pos) {
        return pos.getX() + "," + pos.getY() + "," + pos.getZ();
    }

    @SubscribeEvent
    public static void load(LevelEvent.Load event) {
        CALLS.add("load");
    }

    @SubscribeEvent
    public static void unload(LevelEvent.Unload event) {
        System.out.println("EVENTPROBE unload");
    }

    @SubscribeEvent
    public static void starting(ServerStartingEvent event) {
        CALLS.add("starting");
    }

    @SubscribeEvent
    public static void serverPre(ServerTickEvent.Pre event) {
        once("stick:pre");
    }

    @SubscribeEvent
    public static void serverPost(ServerTickEvent.Post event) {
        once("stick:post:" + (event.getServer() != null));
    }

    @SubscribeEvent
    public static void levelPre(LevelTickEvent.Pre event) {
        once("ltick:pre");
    }

    @SubscribeEvent
    public static void levelPost(LevelTickEvent.Post event) {
        once("ltick:post:" + (event.getLevel() != null));
    }

    @SubscribeEvent
    public static void join(EntityJoinLevelEvent event) {
        if (event.getEntity() instanceof Player player) {
            CALLS.add("join:" + player.getScoreboardName() + ":" + event.loadedFromDisk());
        }
    }

    @SubscribeEvent
    public static void login(PlayerEvent.PlayerLoggedInEvent event) {
        CALLS.add("login:" + event.getEntity().getScoreboardName());
    }

    @SubscribeEvent
    public static void respawn(PlayerEvent.PlayerRespawnEvent event) {
        CALLS.add("respawn:" + event.isEndConquered());
    }

    @SubscribeEvent
    public static void logout(PlayerEvent.PlayerLoggedOutEvent event) {
        System.out.println("EVENTPROBE logout " + event.getEntity().getScoreboardName());
    }

    @SubscribeEvent(priority = EventPriority.HIGH)
    public static void breakFirst(BreakBlockEvent event) {
        CALLS.add("break:" + at(event.getPos()) + ":" + event.getPlayer().getScoreboardName());
        if (event.getState().is(Blocks.GOLD_BLOCK)) {
            event.setCanceled(true);
        }
    }

    @SubscribeEvent
    public static void breakNormal(BreakBlockEvent event) {
        CALLS.add("break:normal");
    }

    @SubscribeEvent
    public static void notify(BlockEvent.NeighborNotifyEvent event) {
        if (event.getState().is(Blocks.REDSTONE_BLOCK)) {
            CALLS.add("notify:" + at(event.getPos()) + ":" + event.getNotifiedSides().size());
        }
    }

    @SubscribeEvent
    public static void commands(RegisterCommandsEvent event) {
        event.getDispatcher().register(Commands.literal("eventprobe").executes(context -> {
            context.getSource().sendSuccess(() -> Component.literal("EVENTPROBE " + String.join(",", CALLS)), false);
            return CALLS.size();
        }));
    }
}
