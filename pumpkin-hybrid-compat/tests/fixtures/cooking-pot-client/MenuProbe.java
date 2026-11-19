import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

public final class MenuProbe implements ClientModInitializer {
    private static final BlockPos POS = new BlockPos(1, 150, 1);
    private static final Identifier POT = Identifier.parse("farmersdelight:cooking_pot");
    private static final Identifier RICE = Identifier.parse("farmersdelight:cooked_rice");
    private static final BlockPos GENERATOR_POS = new BlockPos(9, 150, 1);
    private static final Identifier GENERATOR = Identifier.parse("techreborn:solid_fuel_generator");
    private static final BlockPos STORAGE_POS = new BlockPos(2, 150, 7);
    private static final Identifier STORAGE = Identifier.parse("techreborn:low_voltage_su");
    private static final BlockPos CABLE_POS = new BlockPos(14, 150, 2);
    private static final Identifier TIN_CABLE = Identifier.parse("techreborn:tin_cable");
    private static final Identifier CABLE_ENTITY = Identifier.parse("techreborn:cable");
    private int stage;
    private int ticks;
    private boolean sawGenerator;
    private boolean sawStorage;
    private boolean sawCable;
    private boolean loadedLocalChunk;

    public void onInitializeClient() {
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (!loadedLocalChunk && player != null && client.level != null
                && client.level.hasChunkAt(player.blockPosition())) {
                System.out.println("PUMPKIN_PROBE_CHUNK_READY");
                loadedLocalChunk = true;
            }
            if (!sawGenerator && client.level != null) {
                var state = client.level.getBlockState(GENERATOR_POS);
                var entity = client.level.getBlockEntity(GENERATOR_POS);
                if (GENERATOR.equals(BuiltInRegistries.BLOCK.getKey(state.getBlock()))
                    && state.toString().contains("active=true") && entity != null
                    && GENERATOR.equals(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(entity.getType()))) {
                    System.out.println("TECH_REBORN_GENERATOR_CLIENT_READY " + state);
                    sawGenerator = true;
                }
            }
            if (!sawStorage && client.level != null) {
                var state = client.level.getBlockState(STORAGE_POS);
                var entity = client.level.getBlockEntity(STORAGE_POS);
                if (STORAGE.equals(BuiltInRegistries.BLOCK.getKey(state.getBlock()))
                    && state.toString().contains("facing=east") && entity != null
                    && STORAGE.equals(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(entity.getType()))) {
                    System.out.println("TECH_REBORN_STORAGE_CLIENT_READY " + state);
                    sawStorage = true;
                }
            }
            if (!sawCable && client.level != null) {
                var state = client.level.getBlockState(CABLE_POS);
                var entity = client.level.getBlockEntity(CABLE_POS);
                if (TIN_CABLE.equals(BuiltInRegistries.BLOCK.getKey(state.getBlock()))
                    && state.toString().contains("east=true") && state.toString().contains("west=true")
                    && entity != null
                    && CABLE_ENTITY.equals(BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(entity.getType()))) {
                    System.out.println("TECH_REBORN_CABLE_CLIENT_READY " + state);
                    sawCable = true;
                }
            }
            if (stage == 3 || player == null || client.level == null || client.gameMode == null
                || player.distanceToSqr(Vec3.atCenterOf(POS)) > 16) return;
            if (stage <= 1 && player.containerMenu == player.inventoryMenu && ++ticks % 20 == 0 && POT.equals(BuiltInRegistries.BLOCK.getKey(client.level.getBlockState(POS).getBlock()))) {
                var result = client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND,
                    new BlockHitResult(new Vec3(1.5, 150.6, 1.99), Direction.SOUTH, POS, false));
                System.out.println("COOKING_MENU_USE " + player.blockPosition() + " " + result);
                stage = 1;
                return;
            }
            if (player.containerMenu == player.inventoryMenu || !POT.equals(BuiltInRegistries.MENU.getKey(player.containerMenu.getType()))) return;
            var menu = player.containerMenu;
            if (stage == 1) {
                var output = menu.getSlot(8).getItem();
                if (RICE.equals(BuiltInRegistries.ITEM.getKey(output.getItem()))) {
                    System.out.println("COOKING_MENU_CLIENT_READY " + menu.slots.size() + " " + output.getCount());
                    client.gameMode.handleContainerInput(menu.containerId, 8, 0, ContainerInput.PICKUP, player);
                    stage = 2;
                }
            } else if (stage == 2 && RICE.equals(BuiltInRegistries.ITEM.getKey(menu.getCarried().getItem()))) {
                System.out.println("COOKING_MENU_CLIENT_PICKUP " + menu.getCarried().getCount());
                stage = 3;
            }
        });
    }
}
