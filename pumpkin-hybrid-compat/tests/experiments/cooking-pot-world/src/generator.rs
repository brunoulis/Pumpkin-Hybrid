use pumpkin_core::{
    block::entities::{BlockEntity, DynamicBlockEntityRegistration},
    world::{BlockFlags, World},
};
use pumpkin_data::{
    Block, BlockStateId,
    block_registry::{
        BlockDrops, BlockRegistration, PropertyDefinition, PropertyKind, ShapeDefinition,
    },
    data_component_impl::CookingFuelImpl,
    item::Item,
    item_registry::ItemRegistration,
    item_stack::ItemStack,
};
use pumpkin_hybrid_compat::{
    Result,
    aot::{GeneratorFuel, PreparedSolidFuel, RebornPowerMode, prepare_solid_fuel},
};
use pumpkin_inventory::inventory::{Clearable, Inventory};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_util::math::position::BlockPos;
use std::{
    path::Path,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use super::energy::{self, GENERATOR_OUTPUT, TRANSFER};
use super::menu::{GeneratorMenu, get_slot, inventory_items, open_extended, update_slot};

pub(super) const ID: &str = "techreborn:solid_fuel_generator";
pub(super) const CAPACITY: i64 = 10_000;
const GENERATION: i32 = 10;
pub(super) const BATTERY_ID: &str = "techreborn:red_cell_battery";
const BATTERY_COMPONENT: &str = "team_reborn_energy:energy";
const BATTERY_CAPACITY: i64 = 10_000;
const BATTERY_INPUT: i64 = 32;
const BATTERY_SLOT: i8 = 1;
const SLOTS: usize = 2;
const INVENTORY: &str = "Items";
const COAL: BlockPos = BlockPos::new(7, 150, 1);
const FULL: BlockPos = BlockPos::new(9, 150, 1);
const LAVA: BlockPos = BlockPos::new(11, 150, 1);
pub(super) static MODULE: OnceLock<PreparedSolidFuel> = OnceLock::new();
pub(super) const POWER_IO: &str = "power_io";

pub(super) fn power_mode(nbt: &NbtCompound) -> Option<RebornPowerMode> {
    let name = nbt
        .get_compound("redstoneConfig")?
        .get_compound("elements")?
        .get_string(POWER_IO)?;
    RebornPowerMode::from_name(name)
}

pub(super) fn power_active(nbt: &NbtCompound, world: &World, pos: &BlockPos) -> bool {
    let Some(mode) = power_mode(nbt) else {
        return true;
    };
    let powered = mode != RebornPowerMode::Ignored
        && pumpkin_core::block::blocks::redstone::block_receives_redstone_power(world, pos);
    MODULE.get().unwrap().power_active(mode, powered)
}

pub fn register(jar: &Path) -> Result<DynamicBlockEntityRegistration> {
    let generator = prepare_solid_fuel(jar, Path::new(".aot-cache"))?;
    println!(
        "Tech Reborn ELF: {} (cache hit: {})",
        generator.module.display(),
        generator.cache_hit
    );
    MODULE
        .set(generator)
        .map_err(|_| "Tech Reborn module already installed")?;
    Block::register_dynamic(BlockRegistration {
        key: ID.into(),
        properties: vec![
            PropertyDefinition {
                name: "active".into(),
                kind: PropertyKind::Bool,
            },
            PropertyDefinition {
                name: "facing".into(),
                kind: PropertyKind::Enum(
                    ["north", "south", "west", "east"]
                        .map(String::from)
                        .to_vec(),
                ),
            },
        ],
        default_state: vec![("active".into(), "false".into())],
        hardness: 1.0,
        blast_resistance: 1.0,
        requires_correct_tool: false,
        sound_type: "metal".into(),
        luminance: 0,
        can_occlude: true,
        replaceable: false,
        map_color: 0,
        collision_shape: ShapeDefinition::FullCube,
        selection_shape: ShapeDefinition::FullCube,
        connect_rules: Vec::new(),
        drops: BlockDrops::SelfItem,
        tags: Vec::new(),
    })?;
    let item = Item::register_dynamic(ItemRegistration {
        key: ID.into(),
        components: Vec::new(),
        max_stack_size: Some(64),
    })?;
    Item::register_dynamic(ItemRegistration {
        key: BATTERY_ID.into(),
        components: Vec::new(),
        max_stack_size: Some(1),
    })?;
    Ok(DynamicBlockEntityRegistration {
        block: Block::link_dynamic_item(ID, item.id)?,
        id: ID,
        create: |nbt, pos| Arc::new(Generator::from_nbt(nbt, pos)),
    })
}

pub(super) struct Generator {
    pos: BlockPos,
    pub(super) nbt: Mutex<NbtCompound>,
    pub(super) inventory_action: Mutex<()>,
    order: u64,
    reported_error: AtomicBool,
}

impl Generator {
    pub(super) fn set_power_mode(&self, mode: RebornPowerMode) {
        let mut nbt = self.nbt.lock().unwrap();
        // RebornCore opens an empty configuration when a saved section cannot be decoded.
        fn compound<'a>(parent: &'a mut NbtCompound, key: &str) -> &'a mut NbtCompound {
            let tag = parent
                .child_tags
                .entry(key.into())
                .or_insert_with(|| NbtTag::Compound(NbtCompound::new()));
            if !matches!(tag, NbtTag::Compound(_)) {
                *tag = NbtTag::Compound(NbtCompound::new());
            }
            let NbtTag::Compound(value) = tag else {
                unreachable!()
            };
            value
        }
        let config = compound(&mut nbt, "redstoneConfig");
        let elements = compound(config, "elements");
        elements.put_string(POWER_IO, mode.name().into());
    }

    pub(super) fn has_writable_inventory(&self) -> bool {
        match self.nbt.lock().unwrap().get(INVENTORY) {
            None => true,
            Some(NbtTag::Compound(items)) => match items.get("Items") {
                None => true,
                Some(NbtTag::List(entries)) => entries
                    .iter()
                    .all(|entry| matches!(entry, NbtTag::Compound(_))),
                _ => false,
            },
            _ => false,
        }
    }
}

impl BlockEntity for Generator {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn resource_location(&self) -> &'static str {
        ID
    }
    fn get_position(&self) -> BlockPos {
        self.pos
    }
    fn from_nbt(nbt: &NbtCompound, pos: BlockPos) -> Self {
        let mut nbt = nbt.clone();
        nbt.put_string("id", ID.into());
        Self {
            pos,
            nbt: Mutex::new(nbt),
            inventory_action: Mutex::default(),
            order: energy::register_tick(),
            reported_error: AtomicBool::new(false),
        }
    }

    fn write_nbt(&self, nbt: &mut NbtCompound) {
        nbt.child_tags
            .extend(self.nbt.lock().unwrap().child_tags.clone());
    }

    fn chunk_data_nbt(&self) -> Option<NbtCompound> {
        Some(NbtCompound::new())
    }

    fn on_use(self: Arc<Self>, player: &pumpkin_core::entity::player::Player) -> bool {
        let pos = self.pos;
        open_extended(player, &GeneratorMenu(self), pos, "techreborn:generator")
    }

    fn ordered_tick(&self) -> Option<u64> {
        Some(self.order)
    }

    fn tick(&self, world: &Arc<World>) {
        let (block, state) = world.get_block_and_state(&self.pos);
        if block.name != ID {
            return;
        }
        let result = {
            let _action = self.inventory_action.lock().unwrap();
            let mut nbt = self.nbt.lock().unwrap();
            if power_active(&nbt, world, &self.pos) {
                energy::discharge(world, self.pos, &mut nbt, CAPACITY);
                charge_battery(&mut nbt);
            }
            MODULE
                .get()
                .unwrap()
                .tick_nbt(&mut nbt, CAPACITY, GENERATION, get_fuel)
        };
        match result {
            Ok(update) => {
                if let Some(active) = update.active {
                    let next = active_state(block, state.id, active);
                    if next != state.id {
                        world.set_block_state(&self.pos, next, BlockFlags::NOTIFY_LISTENERS);
                    }
                }
            }
            Err(error) => {
                if !self.reported_error.swap(true, Ordering::Relaxed) {
                    eprintln!("{ID} {:?}: {error}", self.pos);
                }
            }
        }
    }
}

impl Inventory for Generator {
    fn size(&self) -> usize {
        SLOTS
    }

    fn is_empty(&self) -> bool {
        self.nbt
            .lock()
            .unwrap()
            .get_compound(INVENTORY)
            .and_then(|inventory| inventory.get_list("Items"))
            .is_none_or(<[_]>::is_empty)
    }

    fn get_stack(&self, slot: usize) -> ItemStack {
        get_slot(&self.nbt.lock().unwrap(), INVENTORY, slot)
    }

    fn remove_stack(&self, slot: usize) -> ItemStack {
        self.remove_stack_specific(slot, u8::MAX)
    }

    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        update_slot(&self.nbt, INVENTORY, SLOTS, slot, |stack| {
            stack.split(amount)
        })
    }

    fn set_stack(&self, slot: usize, stack: ItemStack) {
        update_slot(&self.nbt, INVENTORY, SLOTS, slot, |previous| {
            std::mem::replace(previous, stack)
        });
    }

    fn is_valid_slot_for(&self, slot: usize, stack: &ItemStack) -> bool {
        match slot {
            // shortcut: only plain vanilla fuels and the red cell battery are in this profile.
            0 => !stack.item.is_dynamic() && stack.patch.is_empty() && burn_ticks(stack) >= 4,
            slot if slot == BATTERY_SLOT as usize => stack.item.registry_key == BATTERY_ID,
            _ => false,
        }
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl Clearable for Generator {
    fn clear(&self) {
        if let Some(items) = inventory_items(&mut self.nbt.lock().unwrap(), INVENTORY) {
            items.clear();
        }
    }
}

fn charge_battery(nbt: &mut NbtCompound) {
    let Some(available) = energy::stored(nbt).filter(|amount| (1..=CAPACITY).contains(amount))
    else {
        return;
    };
    let Some(NbtTag::Compound(inventory)) = nbt.child_tags.get_mut(INVENTORY) else {
        return;
    };
    let Some(NbtTag::List(items)) = inventory.child_tags.get_mut("Items") else {
        return;
    };
    // Use the original stack compound so unrelated tags survive charging.
    let Some(battery) = items
        .iter_mut()
        .filter_map(|tag| match tag {
            NbtTag::Compound(stack) => Some(stack),
            _ => None,
        })
        .find(|stack| stack.get_byte("Slot") == Some(BATTERY_SLOT))
        .filter(|stack| {
            stack.get_string("id") == Some(BATTERY_ID)
                && matches!(
                    stack.get("count"),
                    None | Some(NbtTag::Int(1) | NbtTag::Byte(1))
                )
        })
    else {
        return;
    };
    let charge = match battery.get("components") {
        None => Some(0),
        Some(NbtTag::Compound(components)) => components
            .get(BATTERY_COMPONENT)
            .map_or(Some(0), NbtTag::extract_long),
        _ => None,
    };
    let Some(charge) = charge.filter(|amount| (0..BATTERY_CAPACITY).contains(amount)) else {
        return;
    };
    let moved = TRANSFER.get().unwrap().amount(
        available,
        GENERATOR_OUTPUT,
        BATTERY_CAPACITY - charge,
        BATTERY_INPUT,
        GENERATOR_OUTPUT,
    );
    if moved == 0 {
        return;
    }
    let NbtTag::Compound(components) = battery
        .child_tags
        .entry("components".into())
        .or_insert_with(|| NbtTag::Compound(NbtCompound::new()))
    else {
        unreachable!("the battery component tag was validated while locked");
    };
    components.child_tags.remove("!team_reborn_energy:energy");
    components.put_long(BATTERY_COMPONENT, charge + moved);
    energy::set_stored(nbt, available - moved);
}

fn get_fuel(stack: &NbtCompound) -> Result<GeneratorFuel> {
    let id = stack.get_string("id").ok_or("missing fuel ID")?;
    let item = Item::from_registry_key(id).ok_or("unknown fuel item")?;
    // shortcut: use Pumpkin's vanilla CookingFuel providers for plain stacks.
    if item.is_dynamic()
        || stack
            .get("components")
            .is_some_and(|tag| !tag.extract_compound().is_some_and(NbtCompound::is_empty))
    {
        return Err(format!("Combustible fuera del perfil: {id}").into());
    }
    Ok(GeneratorFuel {
        cooking_ticks: burn_ticks(&ItemStack::new(1, item)),
        returns_bucket: item == &Item::LAVA_BUCKET,
    })
}

fn burn_ticks(stack: &ItemStack) -> i32 {
    stack
        .get_data_component::<CookingFuelImpl>()
        .map_or(0, |fuel| i32::from(fuel.get_burn_ticks(false)))
}

fn active_state(block: &Block, current: BlockStateId, active: bool) -> BlockStateId {
    let info = block.dynamic_info().unwrap();
    let index = info.state_index(current).unwrap();
    let active = if active { "true" } else { "false" };
    block.states[usize::from(info.with_value(index, "active", active).unwrap())].id
}

pub fn seed(world: &Arc<World>, block: &Block) {
    for (pos, burn, duration, energy, fuel) in [
        (COAL, 0, 0, 0, Some("minecraft:coal")),
        (FULL, 2, 1600, 9995, None),
        (LAVA, 0, 0, 0, Some("minecraft:lava_bucket")),
    ] {
        place_seed(world, block, pos, burn, duration, energy, fuel);
    }
}

pub fn place_seed(
    world: &Arc<World>,
    block: &Block,
    pos: BlockPos,
    burn: i32,
    duration: i32,
    energy: i64,
    fuel: Option<&str>,
) {
    world.set_block_state(&pos, block.default_state.id, BlockFlags::NOTIFY_ALL);
    let entity = world.get_block_entity(&pos).expect("generator was created");
    let generator = entity.as_any().downcast_ref::<Generator>().unwrap();
    let mut nbt = generator.nbt.lock().unwrap();
    nbt.put_int("BurnTime", burn);
    nbt.put_int("TotalBurnTime", duration);
    let mut power = NbtCompound::new();
    power.put_long("energy", energy);
    nbt.put_compound("PowerAcceptor", power);
    let mut inventory = NbtCompound::new();
    let items = fuel.map(|id| {
        let mut item = NbtCompound::new();
        item.put_byte("Slot", 0);
        item.put_string("id", id.into());
        item.put_int("count", 1);
        item.into()
    });
    inventory.put_list("Items", items.into_iter().collect());
    nbt.put_compound("Items", inventory);
}

pub fn assert_tick(world: &World, block: &Block, tick: i32) {
    for (pos, burn, total, energy, fuel) in [
        (COAL, 401 - tick, 400, 10 * (tick - 1), None),
        (FULL, 2, 1600, 9995, None),
        (
            LAVA,
            5001 - tick,
            5000,
            10 * (tick - 1),
            Some("minecraft:bucket"),
        ),
    ] {
        let state = world.get_block_state(&pos);
        assert_eq!(state.id, active_state(block, block.default_state.id, true));
        let mut nbt = NbtCompound::new();
        world
            .get_block_entity(&pos)
            .unwrap()
            .write_internal(&mut nbt);
        assert_eq!(nbt.get_string("id"), Some(ID));
        assert_eq!(nbt.get_int("BurnTime"), Some(burn));
        assert_eq!(nbt.get_int("TotalBurnTime"), Some(total));
        assert_eq!(
            nbt.get_compound("PowerAcceptor")
                .unwrap()
                .get_long("energy"),
            Some(i64::from(energy))
        );
        let items = nbt
            .get_compound("Items")
            .unwrap()
            .get_list("Items")
            .unwrap();
        assert_eq!(items.len(), usize::from(fuel.is_some()));
        assert_eq!(
            items
                .first()
                .and_then(|item| item.extract_compound())
                .and_then(|item| item.get_string("id")),
            fuel
        );
    }
    println!("TECH_REBORN_WORLD_TICK_OK {tick}");
}

const BATTERY_NEIGHBOR: BlockPos = BlockPos::new(12, 152, 10);
const BATTERY_CASES: [(i32, i64, i64); 6] = [
    (1, 10, 0),
    (3, 80, 0),
    (5, 80, 9_997),
    (7, 80, 10_000),
    (9, 0, 0),
    (11, 44, 0),
];

pub fn seed_batteries(world: &Arc<World>, block: &Block) {
    for (x, source, charge) in BATTERY_CASES {
        let pos = BlockPos::new(x, 152, 10);
        let burn = if x == 9 { 20 } else { 0 };
        place_seed(world, block, pos, burn, burn, source, None);
        let entity = world.get_block_entity(&pos).unwrap();
        let generator = entity.as_any().downcast_ref::<Generator>().unwrap();
        let mut battery = NbtCompound::new();
        battery.put_string("id", BATTERY_ID.into());
        battery.put_int("count", 1);
        battery.put_byte("Slot", 1);
        if charge > 0 {
            let mut components = NbtCompound::new();
            components.put_long(BATTERY_COMPONENT, charge);
            battery.put_compound("components", components);
        }
        inventory_items(&mut generator.nbt.lock().unwrap(), INVENTORY)
            .unwrap()
            .push(battery.into());
    }
    energy::place_storage(
        world,
        BATTERY_NEIGHBOR,
        pumpkin_data::BlockDirection::East,
        0,
    );
}

pub fn assert_battery_tick(world: &World, tick: i32) {
    let expected = match tick {
        1 => [
            (0, 10),
            (48, 32),
            (77, 10_000),
            (80, 10_000),
            (10, 0),
            (0, 12),
        ],
        2 => [
            (0, 10),
            (16, 64),
            (77, 10_000),
            (80, 10_000),
            (10, 10),
            (0, 12),
        ],
        3 => [
            (0, 10),
            (0, 80),
            (77, 10_000),
            (80, 10_000),
            (10, 20),
            (0, 12),
        ],
        _ => unreachable!(),
    };
    let read = |pos| {
        let mut nbt = NbtCompound::new();
        world
            .get_block_entity(&pos)
            .unwrap()
            .write_internal(&mut nbt);
        nbt
    };
    for ((x, ..), (source, charge)) in BATTERY_CASES.into_iter().zip(expected) {
        let pos = BlockPos::new(x, 152, 10);
        let nbt = read(pos);
        let battery = nbt
            .get_compound(INVENTORY)
            .unwrap()
            .get_list("Items")
            .unwrap()[0]
            .extract_compound()
            .unwrap();
        assert_eq!(battery.get_string("id"), Some(BATTERY_ID));
        assert_eq!(battery.get_int("count"), Some(1));
        assert_eq!(battery.get_byte("Slot"), Some(1));
        assert_eq!(
            (
                energy::stored(&nbt).unwrap(),
                battery
                    .get_compound("components")
                    .and_then(|components| { components.get_long(BATTERY_COMPONENT) })
                    .unwrap_or_default(),
            ),
            (source, charge),
            "battery case {x}, tick {tick}",
        );
    }
    assert_eq!(energy::stored(&read(BATTERY_NEIGHBOR)), Some(32));
    println!("TECH_REBORN_BATTERY_TICK_OK {tick}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::data_component_impl::TeamRebornEnergyImpl;
    use pumpkin_protocol::codec::{item_stack_seralizer::ItemStackSerializer, var_long::VarLong};
    use pumpkin_protocol::ser::NetworkWriteExt;
    use pumpkin_util::version::JavaMinecraftVersion;
    use std::io::Cursor;

    #[test]
    fn setting_power_mode_repairs_invalid_sections_and_preserves_other_elements() {
        let pos = BlockPos::new(0, 150, 0);
        let mut original = NbtCompound::new();
        original.put_int("redstoneConfig", 7);
        original.put_int("BurnTime", 20);
        let machine = Generator::from_nbt(&original, pos);
        machine.set_power_mode(RebornPowerMode::EnabledOn);
        let nbt = machine.nbt.lock().unwrap();
        assert_eq!(power_mode(&nbt), Some(RebornPowerMode::EnabledOn));
        assert_eq!(nbt.get_int("BurnTime"), Some(20));
        let mut elements = NbtCompound::new();
        elements.put_string("item_io", "ENABLED_OFF".into());
        let mut config = NbtCompound::new();
        config.put_compound("elements", elements);
        original.put_compound("redstoneConfig", config);
        let machine = Generator::from_nbt(&original, pos);
        machine.set_power_mode(RebornPowerMode::EnabledOff);
        let nbt = machine.nbt.lock().unwrap();
        assert_eq!(power_mode(&nbt), Some(RebornPowerMode::EnabledOff));
        assert_eq!(
            nbt.get_compound("redstoneConfig")
                .unwrap()
                .get_compound("elements")
                .unwrap()
                .get_string("item_io"),
            Some("ENABLED_OFF")
        );
    }

    #[test]
    fn menu_inventory_rejects_unwritable_nbt() {
        let pos = BlockPos::new(0, 150, 0);
        let mut root = NbtCompound::new();
        assert!(Generator::from_nbt(&root, pos).has_writable_inventory());
        root.put_int(INVENTORY, 1);
        assert!(!Generator::from_nbt(&root, pos).has_writable_inventory());
        let mut inventory = NbtCompound::new();
        inventory.put_list("Items", vec![NbtTag::Int(1)]);
        root.put_compound(INVENTORY, inventory);
        assert!(!Generator::from_nbt(&root, pos).has_writable_inventory());
    }

    #[test]
    fn battery_stack_preserves_charge_in_nbt_and_packets() {
        let item = Item::register_dynamic(ItemRegistration {
            key: BATTERY_ID.into(),
            components: Vec::new(),
            max_stack_size: Some(1),
        })
        .unwrap();
        let mut raw = NbtCompound::new();
        let mut components = NbtCompound::new();
        raw.put_string("id", BATTERY_ID.into());
        raw.put_int("count", 1);
        components.put_long(BATTERY_COMPONENT, 257);
        raw.put_compound("components", components.clone());

        let assert_battery = |stack: &ItemStack| {
            assert_eq!(stack.item, item);
            assert_eq!(stack.item_count, 1);
            assert_eq!(
                stack
                    .get_data_component::<TeamRebornEnergyImpl>()
                    .unwrap()
                    .energy(),
                257
            );
            let mut round_trip = NbtCompound::new();
            stack.write_item_stack(&mut round_trip);
            assert_eq!(round_trip, raw);
        };
        let stack = ItemStack::read_item_stack(&raw).unwrap();
        assert_battery(&stack);
        let serializer = ItemStackSerializer::from(stack);
        let mut bytes = Vec::new();
        serializer.write(&mut bytes).unwrap();
        let decoder = ItemStackSerializer::read(&mut Cursor::new(&bytes)).unwrap();
        assert_battery(&decoder.to_stack());
        assert!(bytes.ends_with(&[0x81, 0x02]));
        bytes.truncate(bytes.len() - 2);
        bytes.write_var_long(&VarLong(-1)).unwrap();
        assert!(ItemStackSerializer::read(&mut Cursor::new(bytes)).is_err());

        let mut bytes = Vec::new();
        serializer
            .write_untrusted_with_version(&mut bytes, &JavaMinecraftVersion::V_26_3)
            .unwrap();
        let decoder = ItemStackSerializer::read_untrusted_with_version(
            &mut Cursor::new(bytes),
            &JavaMinecraftVersion::V_26_3,
        )
        .unwrap();
        assert_battery(&decoder.to_stack());
        components.put_long(BATTERY_COMPONENT, -1);
        raw.put_compound("components", components);
        assert!(ItemStack::read_item_stack(&raw).is_none());
    }
}
