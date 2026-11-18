use pumpkin_core::{block::entities::BlockEntity, entity::player::Player};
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
use pumpkin_protocol::{java::client::play::CCustomPayload, ser::NetworkWriteExt};
use pumpkin_util::text::TextComponent;

use std::{
    any::Any,
    sync::{Arc, Mutex},
};

use super::{FixturePot, POT_ID};

const SLOTS: usize = 9;
const CONTAINER_SLOT: usize = 7;

pub(super) fn open(pot: Arc<FixturePot>, player: &Player) -> bool {
    if player.as_java().is_none() || player.is_spectator() {
        return false;
    }
    let pos = pot.position;
    player
        .open_handled_screen_with(&MenuFactory(pot), Some(pos), |id, _, title| {
            let mut data = Vec::new();
            data.write_string(POT_ID).ok()?;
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
        let mut screen = CookingScreen {
            behaviour: ScreenHandlerBehaviour::new(sync_id, None),
            entity: self.0.clone(),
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

struct CookingScreen {
    behaviour: ScreenHandlerBehaviour,
    entity: Arc<dyn BlockEntity>,
}

impl ScreenHandler for CookingScreen {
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

    fn can_use(&self, player: &dyn InventoryPlayer) -> bool {
        let Some(player) = player.as_any().downcast_ref::<Player>() else {
            return false;
        };
        let pos = self.entity.get_position();
        player.can_interact_with_block_at(&pos, 1.0)
            && player
                .world()
                .get_block_entity(&pos)
                .is_some_and(|current| Arc::ptr_eq(&current, &self.entity))
    }

    fn quick_move(&mut self, _player: &dyn InventoryPlayer, _slot_index: i32) -> ItemStack {
        // shortcut: shift-click requires the original menu routing and output side effects.
        ItemStack::EMPTY.clone()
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
        let nbt = self.nbt.lock().unwrap();
        nbt.get_compound("Inventory")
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

    fn remove_stack(&self, slot: usize) -> ItemStack {
        self.remove_stack_specific(slot, u8::MAX)
    }

    fn remove_stack_specific(&self, slot: usize, amount: u8) -> ItemStack {
        self.update_slot(slot, |stack| stack.split(amount))
    }

    fn set_stack(&self, slot: usize, stack: ItemStack) {
        self.update_slot(slot, |previous| std::mem::replace(previous, stack));
    }

    fn is_valid_slot_for(&self, slot: usize, stack: &ItemStack) -> bool {
        stack.patch.is_empty()
            && match slot {
                0..=5 => matches!(
                    stack.item.resource_location().as_ref(),
                    "farmersdelight:rice" | "minecraft:red_mushroom" | "minecraft:brown_mushroom"
                ),
                CONTAINER_SLOT => stack.item == &Item::BOWL,
                _ => false,
            }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl Clearable for FixturePot {
    fn clear(&self) {
        inventory_items(&mut self.nbt.lock().unwrap()).clear();
    }
}

impl FixturePot {
    fn update_slot(
        &self,
        slot: usize,
        update: impl FnOnce(&mut ItemStack) -> ItemStack,
    ) -> ItemStack {
        if slot >= SLOTS {
            return ItemStack::EMPTY.clone();
        }
        let mut nbt = self.nbt.lock().unwrap();
        let items = inventory_items(&mut nbt);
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
}

fn inventory_items(nbt: &mut NbtCompound) -> &mut Vec<NbtTag> {
    let NbtTag::Compound(inventory) = nbt
        .child_tags
        .entry("Inventory".into())
        .or_insert_with(|| NbtTag::Compound(NbtCompound::new()))
    else {
        unreachable!("validated pot inventory");
    };
    let NbtTag::List(items) = inventory
        .child_tags
        .entry("Items".into())
        .or_insert_with(|| NbtTag::List(Vec::new()))
    else {
        unreachable!("validated pot item list");
    };
    items
}

fn slot_index(nbt: &NbtCompound) -> usize {
    nbt.get_byte("Slot").unwrap_or(0) as usize
}

fn read_stack(nbt: &NbtCompound) -> Option<ItemStack> {
    if nbt.get("count").is_none() {
        let mut nbt = nbt.clone();
        nbt.put_int("count", 1);
        return ItemStack::read_item_stack(&nbt);
    }
    ItemStack::read_item_stack(nbt)
}
