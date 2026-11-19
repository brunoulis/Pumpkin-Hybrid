import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.fabric.api.client.event.lifecycle.v1.ClientTickEvents;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.inventory.ContainerInput;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

public final class MenuProbe implements ClientModInitializer {
    private static final boolean QUICK_MOVE = Boolean.getBoolean("pumpkin.probe.quickmove");
    private static final BlockPos POS = new BlockPos(QUICK_MOVE ? 5 : 1, 150, 1);
    private static final Identifier POT = Identifier.parse("farmersdelight:cooking_pot");
    private static final Identifier RICE = Identifier.parse("farmersdelight:cooked_rice");
    private static final Identifier RAW_RICE = Identifier.parse("farmersdelight:rice");
    private static final Identifier BOWL = Identifier.parse("minecraft:bowl");
    private static final BlockPos GENERATOR_POS = new BlockPos(9, 150, 1);
    private static final Identifier GENERATOR = Identifier.parse("techreborn:solid_fuel_generator");
    private static final BlockPos STORAGE_POS = new BlockPos(2, 150, 7);
    private static final Identifier STORAGE = Identifier.parse("techreborn:low_voltage_su");
    private static final BlockPos CABLE_POS = new BlockPos(14, 150, 2);
    private static final Identifier TIN_CABLE = Identifier.parse("techreborn:tin_cable");
    private static final Identifier CABLE_ENTITY = Identifier.parse("techreborn:cable");
    private static final BlockPos FUEL_TEST_POS = new BlockPos(4, 150, 4);
    private static final Identifier COAL = Identifier.parse("minecraft:coal");
    private static final Identifier BATTERY = Identifier.parse("techreborn:red_cell_battery");
    private static final Identifier ENERGY = Identifier.parse("team_reborn_energy:energy");
    private static final String BATTERY_MODE = System.getProperty("pumpkin.probe.battery", "");
    private int stage;
    private int ticks;
    private int quickMovePause;
    private boolean sawGenerator;
    private boolean sawStorage;
    private boolean sawCable;
    private boolean loadedLocalChunk;
    private int fuelStage;
    private int fuelTicks;
    private int batterySlot;
    private long removedCharge;
    private boolean sawSavedBattery;
    private static final boolean BENCHMARK = Boolean.getBoolean("pumpkin.probe.benchmark");
    private static final boolean BENCHMARK_MOVING = Boolean.getBoolean("pumpkin.probe.benchmark.moving");
    private static final String BENCHMARK_PEER = System.getProperty("pumpkin.probe.benchmark.peer", "");
    private boolean benchmarkViewReady;
    private boolean benchmarkWalking;
    private boolean benchmarkPeerVisible;
    private boolean benchmarkPeerMoved;

    public void onInitializeClient() {
        ClientTickEvents.END_CLIENT_TICK.register(client -> {
            var player = client.player;
            if (!loadedLocalChunk && player != null && client.level != null
                && client.level.hasChunkAt(player.blockPosition())) {
                System.out.println("PUMPKIN_PROBE_CHUNK_READY");
                loadedLocalChunk = true;
            }
            if (BENCHMARK) {
                if (!benchmarkViewReady && loadedLocalChunk) {
                    checkBenchmarkView(client);
                }
                if (benchmarkViewReady) checkBenchmarkPeer(client);
                if (BENCHMARK_MOVING && benchmarkViewReady && player != null) {
                    if (player.blockPosition().getZ() == 10) benchmarkWalking = true;
                    client.options.keyUp.setDown(benchmarkWalking && player.blockPosition().getZ() < 80);
                }
                return;
            }
            if (BATTERY_MODE.equals("reload") && loadedLocalChunk && !sawSavedBattery && player != null) {
                for (int i = 0; i < 36; i++) {
                    var stack = player.getInventory().getItem(i);
                    if (isBattery(stack) && charge(stack) > 0) {
                        System.out.println("TECH_REBORN_BATTERY_RELOADED " + charge(stack));
                        sawSavedBattery = true;
                        break;
                    }
                }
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
            if (player != null && client.level != null && client.gameMode != null
                && player.distanceToSqr(Vec3.atCenterOf(FUEL_TEST_POS)) < 5) {
                checkFuelMenu(client);
            }
            if (stage == (QUICK_MOVE ? 8 : 3) || player == null || client.level == null || client.gameMode == null
                || player.distanceToSqr(Vec3.atCenterOf(POS)) > 16) return;
            if (stage <= 1 && player.containerMenu == player.inventoryMenu && ++ticks % 20 == 0 && POT.equals(BuiltInRegistries.BLOCK.getKey(client.level.getBlockState(POS).getBlock()))) {
                var result = client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND,
                    new BlockHitResult(Vec3.atCenterOf(POS).add(0, 0.1, 0.49), Direction.SOUTH, POS, false));
                System.out.println("COOKING_MENU_USE " + player.blockPosition() + " " + result);
                stage = 1;
                return;
            }
            if (player.containerMenu == player.inventoryMenu || !POT.equals(BuiltInRegistries.MENU.getKey(player.containerMenu.getType()))) return;
            var menu = player.containerMenu;
            if (QUICK_MOVE) {
                checkQuickMove(client);
                return;
            }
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

    private void checkQuickMove(net.minecraft.client.Minecraft client) {
        if (quickMovePause > 0) {
            quickMovePause--;
            return;
        }
        var player = client.player;
        var menu = player.containerMenu;
        int riceSlot = findPlayerSlot(menu, RAW_RICE);
        int bowlSlot = findPlayerSlot(menu, BOWL);
        int target = -1;
        if (stage == 1 && riceSlot >= 0 && bowlSlot >= 0
            && RICE.equals(itemId(menu.getSlot(8).getItem()))
            && menu.getSlot(8).getItem().getCount() == 2) {
            target = 8;
        } else if (stage == 2 && riceSlot >= 0 && menu.getSlot(8).getItem().isEmpty()
            && RICE.equals(itemId(menu.getSlot(44).getItem())) && menu.getCarried().isEmpty()
            && menu.getSlot(44).getItem().getCount() == 2) {
            System.out.println("POT_QUICK_MOVE_OUTPUT 2");
            target = riceSlot;
        } else if (stage == 3 && bowlSlot >= 0 && riceSlot < 0
            && menu.getSlot(0).getItem().getCount() == 64
            && RAW_RICE.equals(itemId(menu.getSlot(1).getItem()))
            && menu.getSlot(1).getItem().getCount() == 1) {
            System.out.println("POT_QUICK_MOVE_INPUT 64 1");
            target = bowlSlot;
        } else if ((stage == 4 || stage == 5) && bowlSlot >= 0
            && BOWL.equals(itemId(menu.getSlot(7).getItem()))
            && menu.getSlot(7).getItem().getCount() == 64
            && menu.getSlot(bowlSlot).getItem().getCount() == 2) {
            if (stage == 4) {
                System.out.println("POT_QUICK_MOVE_CONTAINER 64 2");
                target = bowlSlot;
            } else {
                System.out.println("POT_QUICK_MOVE_CONTAINER_FULL 64 2");
                target = 1;
            }
        } else if (stage == 6 && menu.getSlot(1).getItem().isEmpty()
            && RAW_RICE.equals(itemId(menu.getSlot(9).getItem()))
            && menu.getSlot(9).getItem().getCount() == 1) {
            System.out.println("POT_QUICK_MOVE_BACK 1");
            target = 6;
        } else if (stage == 7 && RICE.equals(itemId(menu.getSlot(6).getItem()))
            && menu.getSlot(6).getItem().getCount() == 1 && menu.getSlot(44).getItem().getCount() == 2) {
            System.out.println("POT_QUICK_MOVE_PROTECTED 1");
            stage = 8;
            player.closeContainer();
        }
        if (target >= 0) {
            System.out.println("POT_QUICK_MOVE_CLICK " + target);
            client.gameMode.handleContainerInput(menu.containerId, target, 0, ContainerInput.QUICK_MOVE, player);
            stage++;
            quickMovePause = 10;
        }
    }

    private static int findPlayerSlot(net.minecraft.world.inventory.AbstractContainerMenu menu, Identifier id) {
        for (int slot = 9; slot < 45; slot++) {
            if (id.equals(itemId(menu.getSlot(slot).getItem()))) return slot;
        }
        return -1;
    }

    private static Identifier itemId(ItemStack stack) {
        return BuiltInRegistries.ITEM.getKey(stack.getItem());
    }

    private void checkBenchmarkView(net.minecraft.client.Minecraft client) {
        if (client.player == null || client.level == null) return;
        BlockPos pos = client.player.blockPosition();
        if (pos.getY() != 150 || pos.getZ() != 8 || (pos.getX() != 8 && pos.getX() != 12)) return;
        for (int x = -3; x <= 3; x++) {
            for (int z = -3; z <= 3; z++) {
                if (!client.level.hasChunkAt(new BlockPos(x * 16, 150, z * 16))) return;
            }
        }
        benchmarkViewReady = true;
        System.out.println("PUMPKIN_BENCHMARK_VIEW_READY 49");
    }

    private void checkBenchmarkPeer(net.minecraft.client.Minecraft client) {
        if (client.level == null || BENCHMARK_PEER.isEmpty()
            || (benchmarkPeerVisible && (!BENCHMARK_MOVING || benchmarkPeerMoved))) return;
        for (var other : client.level.players()) {
            if (other == client.player || !BENCHMARK_PEER.equals(other.getScoreboardName())) continue;
            if (!benchmarkPeerVisible) {
                benchmarkPeerVisible = true;
                System.out.println("PUMPKIN_BENCHMARK_PEER_VISIBLE " + BENCHMARK_PEER);
            }
            if (BENCHMARK_MOVING && benchmarkWalking && other.blockPosition().getZ() >= 32) {
                benchmarkPeerMoved = true;
                System.out.println("PUMPKIN_BENCHMARK_PEER_MOVED " + BENCHMARK_PEER);
            }
            return;
        }
    }

    private void checkFuelMenu(net.minecraft.client.Minecraft client) {
        var player = client.player;
        var menu = player.containerMenu;
        if (fuelStage == 0 && menu == player.inventoryMenu && ++fuelTicks % 20 == 0
            && GENERATOR.equals(BuiltInRegistries.BLOCK.getKey(
                client.level.getBlockState(FUEL_TEST_POS).getBlock()))) {
            client.gameMode.useItemOn(player, InteractionHand.MAIN_HAND,
                new BlockHitResult(new Vec3(4.5, 150.6, 4.99), Direction.SOUTH, FUEL_TEST_POS, false));
            return;
        }
        var screen = client.gui.screen();
        if (menu == player.inventoryMenu || screen == null
            || !screen.getClass().getName().equals("techreborn.client.gui.GuiGenerator")) return;
        if (fuelStage == 0 && menu.slots.size() == 38) {
            for (int slot = 0; slot < 36; slot++) {
                var stack = menu.getSlot(slot).getItem();
                if (COAL.equals(BuiltInRegistries.ITEM.getKey(stack.getItem())) && stack.getCount() == 2) {
                    System.out.println("TECH_REBORN_MENU_READY " + menu.slots.size() + " " + slot);
                    client.gameMode.handleContainerInput(menu.containerId, slot, 0, ContainerInput.PICKUP, player);
                    fuelStage = 1;
                    break;
                }
            }
        } else if (fuelStage == 1 && menu.getCarried().getCount() == 2) {
            client.gameMode.handleContainerInput(menu.containerId, 36, 0, ContainerInput.PICKUP, player);
            fuelStage = 2;
        } else if (fuelStage == 2 && menu.getCarried().isEmpty()
            && COAL.equals(BuiltInRegistries.ITEM.getKey(menu.getSlot(36).getItem().getItem()))) {
            System.out.println("TECH_REBORN_FUEL_INSERTED " + menu.getSlot(36).getItem().getCount());
            fuelStage = 3;
        } else if (fuelStage == 3) {
            var entity = client.level.getBlockEntity(FUEL_TEST_POS);
            if (entity == null) return;
            try {
                long energy = (long) entity.getClass().getMethod("getEnergy").invoke(entity);
                int burn = entity.getClass().getField("burnTime").getInt(entity);
                if (energy > 0 && burn > 0) {
                    System.out.println("TECH_REBORN_MENU_SYNC " + energy + " " + burn);
                    fuelStage = 4;
                }
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException("Generator fields unavailable", error);
            }
        } else if (fuelStage >= 4 && BATTERY_MODE.equals("charge")) {
            checkBattery(client);
        }
    }

    private void checkBattery(net.minecraft.client.Minecraft client) {
        var player = client.player;
        var menu = player.containerMenu;
        var machineSlot = menu.getSlot(37);
        if (fuelStage == 4) {
            for (int slot = 0; slot < 36; slot++) {
                var stack = menu.getSlot(slot).getItem();
                if (isBattery(stack) && charge(stack) == 0 && stack.getCount() == 1) {
                    batterySlot = slot;
                    client.gameMode.handleContainerInput(menu.containerId, slot, 0, ContainerInput.PICKUP, player);
                    fuelStage = 5;
                    break;
                }
            }
        } else if (fuelStage == 5 && isBattery(menu.getCarried())) {
            client.gameMode.handleContainerInput(menu.containerId, 37, 0, ContainerInput.PICKUP, player);
            fuelStage = 6;
        } else if (fuelStage == 6 && menu.getCarried().isEmpty() && isBattery(machineSlot.getItem())
            && charge(machineSlot.getItem()) > 0) {
            System.out.println("TECH_REBORN_BATTERY_CHARGED " + charge(machineSlot.getItem()));
            client.gameMode.handleContainerInput(menu.containerId, 37, 0, ContainerInput.PICKUP, player);
            fuelStage = 7;
        } else if (fuelStage == 7 && isBattery(menu.getCarried()) && charge(menu.getCarried()) > 0) {
            removedCharge = charge(menu.getCarried());
            client.gameMode.handleContainerInput(menu.containerId, batterySlot, 0, ContainerInput.PICKUP, player);
            fuelStage = 8;
        } else if (fuelStage == 8 && menu.getCarried().isEmpty() && machineSlot.getItem().isEmpty()) {
            var stack = menu.getSlot(batterySlot).getItem();
            if (isBattery(stack) && charge(stack) == removedCharge) {
                System.out.println("TECH_REBORN_BATTERY_RETRIEVED " + removedCharge);
                player.closeContainer();
                fuelStage = 9;
            }
        }
    }

    private static boolean isBattery(ItemStack stack) {
        return BATTERY.equals(BuiltInRegistries.ITEM.getKey(stack.getItem()));
    }

    private static long charge(ItemStack stack) {
        var energy = BuiltInRegistries.DATA_COMPONENT_TYPE.getValue(ENERGY);
        return energy != null && stack.get(energy) instanceof Long charge ? charge : 0;
    }
}
