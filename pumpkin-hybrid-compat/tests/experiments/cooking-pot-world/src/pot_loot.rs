use pumpkin_core::{entity::experience_orb::ExperienceOrbEntity, world::World};
use pumpkin_data::{
    Block,
    data_component_impl::{CookingPotContainerImpl, CookingPotMealImpl, CustomNameImpl},
    item_stack::ItemStack,
    packet::CURRENT_MC_VERSION,
};
use pumpkin_inventory::inventory::Inventory;
use pumpkin_nbt::NbtCompound;
use pumpkin_util::{math::position::BlockPos, text::TextComponent};
use std::sync::Arc;

use super::{COOKING, FixturePot, POT_ID, menu};

const MEAL_SLOT: usize = 6;

pub(super) fn rice_remainder(id: &str) -> Option<&'static str> {
    (id == "farmersdelight:cooked_rice").then_some("minecraft:bowl")
}

pub(super) fn collect(pot: &FixturePot, item: &mut ItemStack) {
    let nbt = pot.nbt.lock().unwrap();
    let meal = menu::get_slot(&nbt, "Inventory", MEAL_SLOT);
    if !meal.is_empty()
        && let Some(component) = CookingPotMealImpl::new(meal.clone())
    {
        item.set_data_component(component);
        if let Some(container) = nbt
            .get_compound("Container")
            .and_then(menu::read_stack)
            .filter(|stack| !stack.is_empty())
            .or_else(|| {
                rice_remainder(meal.item.resource_location().as_ref())
                    .and_then(pumpkin_data::item::Item::from_registry_key)
                    .map(|item| ItemStack::new(1, item))
            })
            .and_then(CookingPotContainerImpl::new)
        {
            item.set_data_component(container);
        }
    }
    if let Some(name) = nbt.get("CustomName") {
        item.set_data_component(CustomNameImpl {
            name: TextComponent::from_nbt(name),
        });
    }
}

pub(super) fn apply(pot: &FixturePot, item: &ItemStack) {
    let _action = pot.inventory_action.lock().unwrap();
    if let Some(meal) = item.get_data_component::<CookingPotMealImpl>() {
        pot.set_stack(MEAL_SLOT, meal.stack().clone());
    }
    let mut nbt = pot.nbt.lock().unwrap();
    if let Some(container) = item.get_data_component::<CookingPotContainerImpl>() {
        let mut tag = NbtCompound::new();
        container.stack().write_item_stack(&mut tag);
        nbt.put_compound("Container", tag);
    }
    if let Some(name) = item.get_data_component::<CustomNameImpl>() {
        nbt.put(
            "CustomName",
            name.name.to_nbt_tag_for_version(&CURRENT_MC_VERSION),
        );
    }
}

pub(super) fn scatter(pot: &FixturePot, world: &Arc<World>, position: &BlockPos) {
    let (drops, experience) = {
        let _action = pot.inventory_action.lock().unwrap();
        let mut nbt = pot.nbt.lock().unwrap();
        let drops = (0..pot.size())
            .filter(|&slot| slot != MEAL_SLOT)
            .map(|slot| menu::get_slot(&nbt, "Inventory", slot))
            .filter(|stack| !stack.is_empty())
            .collect::<Vec<_>>();
        nbt.child_tags.remove("Inventory");
        let runtime = COOKING.get().unwrap();
        let experience =
            runtime
                .pot
                .take_experience(&mut nbt, &runtime.recipes, rand::random::<f64>);
        (drops, experience)
    };
    for stack in drops {
        world.drop_stack(position, stack);
    }
    match experience {
        Ok(awards) => {
            for amount in awards {
                ExperienceOrbEntity::spawn(world, position.to_centered_f64(), amount);
            }
        }
        Err(error) => tracing::warn!("No se pudo conceder experiencia de la olla: {error}"),
    }
    if let Some(block) = Block::from_registry_key(POT_ID) {
        world.update_neighbour_for_output_signal(position, block);
    }
}
