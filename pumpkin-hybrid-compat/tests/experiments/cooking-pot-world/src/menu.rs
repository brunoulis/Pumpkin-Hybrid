use pumpkin_core::{
    block::entities::BlockEntity,
    entity::{experience_orb::ExperienceOrbEntity, player::Player},
};
use pumpkin_data::{item::Item, item_stack::ItemStack, packet::CURRENT_MC_VERSION};
use pumpkin_inventory::{
    inventory::{Clearable, Inventory},
    player::player_inventory::PlayerInventory,
    screen_handler::{
        InventoryPlayer, ScreenHandler, ScreenHandlerBehaviour, ScreenHandlerFactory,
        ScreenProperty, SharedScreenHandler,
    },
    slot::{NormalSlot, Slot},
    window_property::PropertyDelegate,
};
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use pumpkin_protocol::{
    java::{client::play::CCustomPayload, server::play::SlotActionType},
    ser::NetworkWriteExt,
};
use pumpkin_util::{math::position::BlockPos, text::TextComponent};

use std::sync::atomic::Ordering;
use std::{
    any::Any,
    sync::{Arc, Mutex, Weak},
};

use super::{
    COOKING, FixturePot, POT_ID,
    generator::{self, Generator},
};
use pumpkin_hybrid_compat::aot::{RebornPowerMode, TransferSlot};

const SLOTS: usize = 9;
const CONTAINER_SLOT: usize = 7;
const RESULT_SLOT: usize = 8;

pub(super) fn open(pot: Arc<FixturePot>, player: &Player) -> bool {
    let pos = pot.position;
    open_extended(player, &MenuFactory(pot), pos, POT_ID)
}

pub(super) fn open_extended(
    player: &Player,
    factory: &dyn ScreenHandlerFactory,
    pos: BlockPos,
    key: &str,
) -> bool {
    if player.as_java().is_none() || player.is_spectator() {
        return false;
    }
    player
        .open_handled_screen_with(factory, Some(pos), |id, _, title| {
            let mut data = Vec::new();
            data.write_string(key).ok()?;
            data.write_u8(id).ok()?;
            data.write_component(title, &CURRENT_MC_VERSION).ok()?;
            data.write_block_pos(&pos, &CURRENT_MC_VERSION).ok()?;
            player.try_send_client_packet(&CCustomPayload::new(
                "fabric-menu-api-v1:open_screen",
                &data,
            ));
            Some(())
        })
        .is_some()
}

struct MenuFactory(Arc<FixturePot>);

impl ScreenHandlerFactory for MenuFactory {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        _player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        let mut screen = ModScreen {
            behaviour: ScreenHandlerBehaviour::new(sync_id, None),
            entity: self.0.clone(),
            generator_sync: None,
        };
        for slot in 0..SLOTS {
            screen.add_slot(Arc::new(PotSlot(NormalSlot::new(self.0.clone(), slot))));
        }
        screen.behaviour.container_slots = SLOTS;
        let player_slots: Arc<dyn Inventory> = player_inventory.clone();
        screen.add_player_slots(&player_slots);
        screen.add_property(ScreenProperty::new(self.0.clone(), 0));
        screen.add_property(ScreenProperty::new(self.0.clone(), 1));
        Some(Arc::new(Mutex::new(screen)))
    }

    #[allow(deprecated)] // The translation key is defined in the mod's resources.
    fn get_display_name(&self) -> TextComponent {
        TextComponent::translate("container.farmersdelight.cooking_pot", [])
    }
}

pub(super) struct GeneratorMenu(pub Arc<Generator>);

impl ScreenHandlerFactory for GeneratorMenu {
    fn create_screen_handler(
        &self,
        sync_id: u8,
        player_inventory: &Arc<PlayerInventory>,
        player: &dyn InventoryPlayer,
    ) -> Option<SharedScreenHandler> {
        let player = player.as_any().downcast_ref::<Player>()?;
        let observer = player.world().get_player_by_uuid(player.gameprofile.id)?;
        let mut screen = ModScreen {
            behaviour: ScreenHandlerBehaviour::new(sync_id, None),
            entity: self.0.clone(),
            generator_sync: Some(GeneratorSync {
                player: Arc::downgrade(&observer),
                generator: self.0.clone(),
                previous: None,
            }),
        };
        let player_slots: Arc<dyn Inventory> = player_inventory.clone();
        screen.add_player_slots(&player_slots);
        for slot in 0..2 {
            screen.add_slot(Arc::new(GeneratorSlot(NormalSlot::new(
                self.0.clone(),
                slot,
            ))));
        }
        Some(Arc::new(Mutex::new(screen)))
    }

    #[allow(deprecated)]
    fn get_display_name(&self) -> TextComponent {
        TextComponent::translate("block.techreborn.solid_fuel_generator", [])
    }
}

struct GeneratorSync {
    player: Weak<Player>,
    generator: Arc<Generator>,
    previous: Option<(i64, i32, i32, Option<RebornPowerMode>)>,
}

impl GeneratorSync {
    fn send(&mut self) {
        let Some(player) = self.player.upgrade() else {
            return;
        };
        let pos = self.generator.get_position();
        if !player.can_interact_with_block_at(&pos, 1.0)
            || !player
                .world()
                .get_block_entity(&pos)
                .is_some_and(|current| {
                    current
                        .as_any()
                        .downcast_ref::<Generator>()
                        .is_some_and(|live| std::ptr::eq(live, self.generator.as_ref()))
                })
        {
            return;
        }
        let current = {
            let nbt = self.generator.nbt.lock().unwrap();
            (
                nbt.get_compound("PowerAcceptor")
                    .and_then(|power| power.get_long("energy"))
                    .unwrap_or(0),
                nbt.get_int("BurnTime").unwrap_or(0),
                nbt.get_int("TotalBurnTime").unwrap_or(0),
                generator::power_mode(&nbt),
            )
        };
        if self.previous == Some(current) {
            return;
        }
        self.previous = Some(current);
        let (energy, burn, total, mode) = current;
        let mut data = Vec::new();
        // RebornCore adds redstone configuration before the three energy fields.
        data.write_var_int(&4.into()).unwrap();
        data.write_string("reborncore:redstone_configuration")
            .unwrap();
        data.write_var_int(&1.into()).unwrap();
        data.write_var_int(&i32::from(mode.is_some()).into())
            .unwrap();
        if let Some(mode) = mode {
            data.write_string(generator::POWER_IO).unwrap();
            data.write_i32(mode as i32).unwrap();
        }
        data.write_string("reborncore:var_long").unwrap();
        data.write_var_int(&2.into()).unwrap();
        data.write_var_long(&energy.into()).unwrap();
        for (id, value) in [(5, burn), (6, total)] {
            data.write_string("reborncore:int").unwrap();
            data.write_var_int(&id.into()).unwrap();
            data.write_i32(value).unwrap();
        }
        player.try_send_client_packet(&CCustomPayload::new(
            "reborncore:screen_handler_update",
            &data,
        ));
    }
}

pub(super) fn set_generator_power_mode(player: &Player, position: BlockPos, mode: RebornPowerMode) {
    let screen = player.current_screen_handler.lock().unwrap().clone();
    let screen = screen.lock().unwrap();
    let Some(menu) = screen.as_any().downcast_ref::<ModScreen>() else {
        return;
    };
    let Some(sync) = &menu.generator_sync else {
        return;
    };
    if sync.generator.get_position() != position {
        return;
    }
    let _action = sync.generator.inventory_action.lock().unwrap();
    if !player.is_spectator() && menu.can_use(player) {
        sync.generator.set_power_mode(mode);
    }
}

struct ModScreen {
    behaviour: ScreenHandlerBehaviour,
    entity: Arc<dyn BlockEntity>,
    generator_sync: Option<GeneratorSync>,
}

impl ScreenHandler for ModScreen {
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn get_behaviour(&self) -> &ScreenHandlerBehaviour {
        &self.behaviour
    }
    fn get_behaviour_mut(&mut self) -> &mut ScreenHandlerBehaviour {
        &mut self.behaviour
    }

    fn send_extension_updates(&mut self) {
        if let Some(sync) = &mut self.generator_sync {
            sync.send();
        }
    }

    fn can_use(&self, player: &dyn InventoryPlayer) -> bool {
        let Some(player) = player.as_any().downcast_ref::<Player>() else {
            return false;
        };
        let pos = self.entity.get_position();
        player.can_interact_with_block_at(&pos, 1.0)
            && player.world().get_block(&pos).resource_location().as_ref()
                == self.entity.resource_location()
            && player
                .world()
                .get_block_entity(&pos)
                .is_some_and(|current| Arc::ptr_eq(&current, &self.entity))
    }

    fn on_slot_click(
        &mut self,
        slot: i32,
        button: i32,
        action: SlotActionType,
        player: &dyn InventoryPlayer,
    ) {
        let entity = self.entity.clone();
        let generator = entity.as_any().downcast_ref::<Generator>();
        let action_guard = entity
            .as_any()
            .downcast_ref::<FixturePot>()
            .map(|pot| pot.inventory_action.lock().unwrap())
            .or_else(|| generator.map(|generator| generator.inventory_action.lock().unwrap()));
        if action_guard.is_some()
            && (!self.can_use(player)
                || generator.is_some_and(|generator| !generator.has_writable_inventory()))
        {
            return;
        }
        self.internal_on_slot_click(slot, button, action, player);
    }

    fn quick_move(&mut self, player: &dyn InventoryPlayer, slot_index: i32) -> ItemStack {
        let Some(slot) = usize::try_from(slot_index)
            .ok()
            .and_then(|i| self.behaviour.slots.get(i))
            .cloned()
        else {
            return ItemStack::EMPTY.clone();
        };
        let original = slot.get_stack();
        if original.is_empty() || !slot.can_take_items(player) {
            return ItemStack::EMPTY.clone();
        }
        if self.generator_sync.is_some() {
            return self.shift_generator(slot_index as usize, slot.as_ref(), original, player);
        }
        let Some(pot) = self.entity.as_any().downcast_ref::<FixturePot>() else {
            return ItemStack::EMPTY.clone();
        };
        let (start, end, reverse) = COOKING
            .get()
            .unwrap()
            .pot
            .quick_move_route(slot_index, pot.is_serving_container(&original));
        let mut remaining = original.clone();
        if !self.insert_item(&mut remaining, start, end, reverse) {
            return ItemStack::EMPTY.clone();
        }
        let mut taken = original.clone();
        taken.set_count(original.item_count - remaining.item_count);
        let result = if remaining.is_empty() {
            ItemStack::EMPTY.clone()
        } else {
            remaining
        };
        slot.set_stack(result);
        slot.on_take_item(player, &taken);
        original
    }
}

impl ModScreen {
    fn shift_generator(
        &self,
        source_index: usize,
        source: &dyn Slot,
        original: ItemStack,
        player: &dyn InventoryPlayer,
    ) -> ItemStack {
        const PLAYER_SLOTS: usize = 36;
        let range = if source_index < PLAYER_SLOTS {
            PLAYER_SLOTS..self.behaviour.slots.len()
        } else {
            0..PLAYER_SLOTS
        };
        let slots = &self.behaviour.slots[range];
        let mut before = Vec::with_capacity(slots.len());
        let mut plan = Vec::with_capacity(slots.len());
        for slot in slots {
            let stack = slot.get_stack();
            let allowed = slot.can_insert(&original)
                && (stack.is_empty() || stack.are_items_and_components_equal(&original));
            let count = if stack.is_empty() {
                0
            } else {
                stack.item_count
            };
            plan.push(TransferSlot::new(count, slot.get_max_item_count(), allowed));
            before.push(stack);
        }
        let remaining = generator::MODULE.get().unwrap().shift_stack(
            original.item_count,
            original.get_max_stack_size(),
            &mut plan,
        );
        if remaining == original.item_count {
            return ItemStack::EMPTY.clone();
        }
        for ((slot, mut stack), entry) in slots.iter().zip(before).zip(plan) {
            let moved = entry.moved();
            if moved == 0 {
                continue;
            }
            if stack.is_empty() {
                stack = original.clone();
                stack.set_count(moved);
            } else {
                stack.set_count(stack.item_count + moved);
            }
            slot.set_stack(stack);
            slot.mark_dirty();
        }
        let mut rest = original.clone();
        rest.set_count(remaining);
        source.set_stack(rest.clone());
        source.on_take_item(player, &rest);
        original
    }
}

struct GeneratorSlot(NormalSlot);

impl Slot for GeneratorSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.0.get_inventory()
    }
    fn get_index(&self) -> usize {
        self.0.get_index()
    }
    fn set_id(&self, id: usize) {
        self.0.set_id(id);
    }
    fn mark_dirty(&self) {
        self.0.mark_dirty();
    }
    fn can_insert(&self, stack: &ItemStack) -> bool {
        self.0.inventory.is_valid_slot_for(self.0.index, stack)
    }
    fn get_max_item_count(&self) -> u8 {
        // RebornCore's FilteredSlot caps both generator slots at 64.
        64
    }
}

struct PotSlot(NormalSlot);

impl Slot for PotSlot {
    fn get_inventory(&self) -> Arc<dyn Inventory> {
        self.0.get_inventory()
    }
    fn get_index(&self) -> usize {
        self.0.get_index()
    }
    fn set_id(&self, id: usize) {
        self.0.set_id(id);
    }
    fn mark_dirty(&self) {
        self.0.mark_dirty();
    }

    fn can_insert(&self, stack: &ItemStack) -> bool {
        self.0.inventory.is_valid_slot_for(self.0.index, stack)
    }

    fn can_take_items(&self, _player: &dyn InventoryPlayer) -> bool {
        self.0.index != 6
    }

    fn on_take_item(&self, player: &dyn InventoryPlayer, stack: &ItemStack) {
        self.mark_dirty();
        if self.0.index != RESULT_SLOT || stack.is_empty() {
            return;
        }
        let Some(player) = player.as_any().downcast_ref::<Player>() else {
            return;
        };
        let Some(pot) = self.0.inventory.as_any().downcast_ref::<FixturePot>() else {
            return;
        };
        let runtime = COOKING.get().unwrap();
        let awards = runtime.pot.take_experience(
            &mut pot.nbt.lock().unwrap(),
            &runtime.recipes,
            rand::random::<f64>,
        );
        match awards {
            Ok(awards) if !awards.is_empty() => {
                let world = player.world();
                let position = player.position();
                for amount in awards {
                    ExperienceOrbEntity::spawn(&world, position, amount);
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("No se pudo conceder experiencia de la olla: {error}"),
        }
    }
}

impl PropertyDelegate for FixturePot {
    fn get_property(&self, index: i32) -> i32 {
        let nbt = self.nbt.lock().unwrap();
        match index {
            0 => nbt.get_int("CookTime").unwrap_or(0),
            1 => nbt.get_int("CookTimeTotal").unwrap_or(0),
            _ => 0,
        }
    }
    fn set_property(&self, _index: i32, _value: i32) {}
    fn get_properties_size(&self) -> i32 {
        2
    }
}

impl FixturePot {
    fn is_serving_container(&self, stack: &ItemStack) -> bool {
        let key = stack.item.resource_location();
        COOKING
            .get()
            .unwrap()
            .serving_containers
            .iter()
            .any(|id| id == key.as_ref())
            || self
                .nbt
                .lock()
                .unwrap()
                .get_compound("Container")
                .and_then(|nbt| nbt.get_string("id"))
                == Some(key.as_ref())
    }
}

impl Inventory for FixturePot {
    fn size(&self) -> usize {
        SLOTS
    }
    fn is_empty(&self) -> bool {
        self.nbt
            .lock()
            .unwrap()
            .get_compound("Inventory")
            .and_then(|inventory| inventory.get_list("Items"))
            .is_none_or(<[_]>::is_empty)
    }

    fn get_stack(&self, slot: usize) -> ItemStack {
        get_slot(&self.nbt.lock().unwrap(), "Inventory", slot)
    }

    fn remove_stack(&self, slot: usize) -> ItemStack {
        self.remove_stack_specific(slot, u8::MAX)
    }

    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        let removed = update_slot(&self.nbt, "Inventory", SLOTS, slot, |stack| {
            stack.split(amount)
        });
        if !removed.is_empty() {
            self.comparator_dirty.store(true, Ordering::Relaxed);
        }
        removed
    }

    fn set_stack(&self, slot: usize, stack: ItemStack) {
        update_slot(&self.nbt, "Inventory", SLOTS, slot, |previous| {
            std::mem::replace(previous, stack)
        });
        self.comparator_dirty.store(true, Ordering::Relaxed);
    }

    fn is_valid_slot_for(&self, slot: usize, stack: &ItemStack) -> bool {
        stack.patch.is_empty()
            && match slot {
                0..=5 => {
                    let runtime = COOKING.get().unwrap();
                    runtime.recipes.has_ingredient(
                        stack.item.resource_location().as_ref(),
                        |tag, id| runtime.in_tag(tag, id),
                        |recipe| Item::from_registry_key(&recipe.result.id).is_some(),
                    )
                }
                CONTAINER_SLOT => self.is_serving_container(stack),
                _ => false,
            }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Clearable for FixturePot {
    fn clear(&self) {
        if let Some(items) = inventory_items(&mut self.nbt.lock().unwrap(), "Inventory") {
            items.clear();
            self.comparator_dirty.store(true, Ordering::Relaxed);
        }
    }
}

pub(super) fn comparator_slots(nbt: &NbtCompound) -> [[i32; 2]; SLOTS] {
    let mut slots = [[0, 0]; SLOTS];
    if let Some(items) = nbt
        .get_compound("Inventory")
        .and_then(|tag| tag.get_list("Items"))
    {
        for tag in items.iter().filter_map(NbtTag::extract_compound) {
            if let Some(slot) = slots.get_mut(slot_index(tag))
                && let Some(stack) = read_stack(tag).filter(|stack| !stack.is_empty())
            {
                *slot = [
                    i32::from(stack.item_count),
                    i32::from(stack.get_max_stack_size()),
                ];
            }
        }
    }
    slots
}

pub(super) fn get_slot(nbt: &NbtCompound, key: &str, slot: usize) -> ItemStack {
    nbt.get_compound(key)
        .and_then(|inventory| inventory.get_list("Items"))
        .and_then(|items| {
            items
                .iter()
                .filter_map(NbtTag::extract_compound)
                .find(|stack| slot_index(stack) == slot)
        })
        .and_then(read_stack)
        .unwrap_or_else(|| ItemStack::EMPTY.clone())
}

pub(super) fn update_slot(
    nbt: &Mutex<NbtCompound>,
    key: &str,
    size: usize,
    slot: usize,
    update: impl FnOnce(&mut ItemStack) -> ItemStack,
) -> ItemStack {
    if slot >= size {
        return ItemStack::EMPTY.clone();
    }
    let mut nbt = nbt.lock().unwrap();
    let Some(items) = inventory_items(&mut nbt, key) else {
        return ItemStack::EMPTY.clone();
    };
    let existing = items.iter().position(|tag| {
        tag.extract_compound()
            .is_some_and(|stack| slot_index(stack) == slot)
    });
    let mut stack = existing
        .and_then(|index| items[index].extract_compound().and_then(read_stack))
        .unwrap_or_else(|| ItemStack::EMPTY.clone());
    let result = update(&mut stack);
    if stack.is_empty() {
        if let Some(index) = existing {
            items.remove(index);
        }
    } else {
        let mut item = NbtCompound::new();
        stack.write_item_stack(&mut item);
        item.put_byte("Slot", slot as i8);
        if let Some(index) = existing {
            items[index] = NbtTag::Compound(item);
        } else {
            items.push(NbtTag::Compound(item));
        }
    }
    result
}

pub(super) fn inventory_items<'a>(
    nbt: &'a mut NbtCompound,
    key: &str,
) -> Option<&'a mut Vec<NbtTag>> {
    let NbtTag::Compound(inventory) = nbt
        .child_tags
        .entry(key.into())
        .or_insert_with(|| NbtTag::Compound(NbtCompound::new()))
    else {
        return None;
    };
    match inventory
        .child_tags
        .entry("Items".into())
        .or_insert_with(|| NbtTag::List(Vec::new()))
    {
        NbtTag::List(items) => Some(items),
        _ => None,
    }
}

fn slot_index(nbt: &NbtCompound) -> usize {
    nbt.get_byte("Slot").unwrap_or(0) as usize
}

pub(super) fn read_stack(nbt: &NbtCompound) -> Option<ItemStack> {
    if nbt.get("count").is_none() {
        let mut nbt = nbt.clone();
        nbt.put_int("count", 1);
        return ItemStack::read_item_stack(&nbt);
    }
    ItemStack::read_item_stack(nbt)
}
