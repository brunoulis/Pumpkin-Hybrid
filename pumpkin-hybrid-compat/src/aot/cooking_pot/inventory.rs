use super::{
    CookingProgress, CookingRecipes, CookingStack, CookingUpdate, MealOutput, PreparedCookingPot,
};
use crate::Result;
use pumpkin_nbt::{NbtCompound, tag::NbtTag};

const POT_ID: &str = "farmersdelight:cooking_pot";
const SLOT_COUNT: usize = 9;
const INVENTORY: &str = "Inventory";
const ITEMS: &str = "Items";
const COUNT: &str = "count";
const CONTAINER: &str = "Container";
const RECIPES: &str = "RecipesUsed";

/// Item facts supplied by the host registry.
pub struct PotItem<'a> {
    pub stack_limit: u8,
    pub remainder: Option<&'a str>,
}

impl PreparedCookingPot {
    /// Computes one award per known recipe and clears the counter after successful validation.
    pub fn take_experience(
        &self,
        nbt: &mut NbtCompound,
        recipes: &CookingRecipes,
        mut roll: impl FnMut() -> f64,
    ) -> Result<Vec<u32>> {
        let used = match nbt.get(RECIPES) {
            None => return Ok(Vec::new()),
            Some(NbtTag::Compound(used)) if used.child_tags.is_empty() => return Ok(Vec::new()),
            Some(NbtTag::Compound(used)) => used,
            _ => return Err(format!("Olla: {RECIPES} debe ser un compuesto NBT").into()),
        };
        let mut awards = Vec::new();
        for id in used.child_tags.keys() {
            let Some(recipe) = recipes.get(id) else {
                continue;
            };
            let count = integer(used, id)?;
            if count > 0 && recipe.experience > 0.0 {
                // SAFETY: The emitter exports a pure calculation with these three inputs.
                let award = unsafe { (self.experience)(count, recipe.experience, roll()) };
                if award > 0 {
                    awards.push(award as u32);
                }
            }
        }
        nbt.put_compound(RECIPES, NbtCompound::new());
        Ok(awards)
    }

    /// Applies one tick to a recognized cooking pot compound after validating its inputs.
    /// This profile accepts plain stacks and recipes without ingredient remainders.
    pub fn tick_nbt<'a>(
        &self,
        nbt: &mut NbtCompound,
        heated: bool,
        recipes: &CookingRecipes,
        in_tag: impl Fn(&str, &str) -> bool,
        item: impl Fn(&str) -> Option<PotItem<'a>>,
    ) -> Result<CookingUpdate> {
        if nbt.get_string("id") != Some(POT_ID) {
            return Err("Se esperaba una entidad farmersdelight:cooking_pot".into());
        }
        let [meal, container, output] = self.slots;
        let mut inventory = compound(nbt, INVENTORY)?;
        let mut slots = read_slots(&mut inventory)?;
        let mut used_recipes = compound(nbt, RECIPES)?;
        let mut meal_container = nbt.get_compound(CONTAINER).cloned();
        if nbt.get(CONTAINER).is_some() && meal_container.is_none() {
            return Err("Olla: Container debe ser un compuesto NBT".into());
        }
        let mut inputs = [""; 6];
        let mut count = 0;
        for stack in slots[..meal].iter().flatten() {
            inputs[count] = item_id(stack);
            count += 1;
        }

        let matched = if heated && count > 0 {
            recipes.matching(&inputs[..count], &in_tag)?
        } else {
            None
        };
        let eligible = if let Some((id, recipe)) = matched {
            for stack in slots[..meal].iter().flatten() {
                let id = item_id(stack);
                if facts(id, &item)?.remainder.is_some()
                    || self.remainder_overrides.contains_key(id)
                {
                    return Err(
                        "Olla: falta la entrega del recipiente sobrante del ingrediente".into(),
                    );
                }
            }
            let limit = i32::from(facts(&recipe.result.id, &item)?.stack_limit.max(64));
            let room = slots[meal].as_ref().is_none_or(|existing| {
                item_id(existing) == recipe.result.id
                    && amount(existing) + i32::from(recipe.result.count) <= limit
            });
            room.then_some((id, recipe))
        } else {
            None
        };
        let state = CookingProgress {
            elapsed: integer(nbt, "CookTime")?,
            duration: integer(nbt, "CookTimeTotal")?,
        };
        let mut update = self.progress(
            state,
            heated,
            count > 0,
            eligible.map(|(_, recipe)| recipe.duration),
        );
        if update.finish_recipe {
            update.inventory_changed = true;
            let (id, recipe) = eligible.ok_or("El ELF devolvió una finalización sin receta")?;
            for stack in &mut slots[..meal] {
                if stack.is_some() {
                    consume(stack, 1);
                }
            }
            let stack = new_stack(&recipe.result);
            merge(&mut slots[meal], &stack, amount(&stack));
            meal_container = if let Some(override_stack) = &recipe.container {
                Some(new_stack(override_stack))
            } else {
                facts(&recipe.result.id, &item)?
                    .remainder
                    .or_else(|| {
                        self.remainder_overrides
                            .get(&recipe.result.id)
                            .map(String::as_str)
                    })
                    .map(|id| {
                        new_stack(&CookingStack {
                            id: id.to_owned(),
                            count: 1,
                        })
                    })
            };
            let old_uses = integer(&used_recipes, id)?;
            used_recipes.put_int(id, old_uses.wrapping_add(1));
        }

        if let Some(stack) = &slots[meal] {
            let facts = facts(item_id(stack), &item)?;
            let required = meal_container.as_ref().map(item_id);
            let needs_container = required.is_some() || facts.remainder.is_some();
            let servings = match self.meal_output(true, needs_container, slots[container].is_some())
            {
                MealOutput::None => 0,
                MealOutput::MoveToOutput => amount(stack),
                MealOutput::UseStoredContainer => slots[container]
                    .as_ref()
                    .filter(|bowl| Some(item_id(bowl)) == required)
                    .map_or(0, |bowl| amount(bowl).min(amount(stack))),
            };
            if servings > 0
                && slots[output]
                    .as_ref()
                    .is_none_or(|existing| same_item(existing, stack))
            {
                let occupied = slots[output].as_ref().map_or(0, amount);
                let served = servings.min(i32::from(facts.stack_limit).saturating_sub(occupied));
                if served > 0 {
                    update.inventory_changed = true;
                    let serving = stack.clone();
                    merge(&mut slots[output], &serving, served);
                    consume(&mut slots[meal], served);
                    if needs_container {
                        consume(&mut slots[container], served);
                    }
                }
            }
        }
        // Publish progress, inventory and recipe counters together after all fallible operations.
        inventory.put_list(
            ITEMS,
            slots
                .into_iter()
                .enumerate()
                .filter_map(|(index, slot)| {
                    slot.map(|mut stack| {
                        stack.put_byte("Slot", index as i8);
                        NbtTag::Compound(stack)
                    })
                })
                .collect(),
        );
        nbt.put_int("CookTime", update.progress.elapsed);
        nbt.put_int("CookTimeTotal", update.progress.duration);
        nbt.put_compound(INVENTORY, inventory);
        if update.finish_recipe {
            nbt.put_compound(RECIPES, used_recipes);
        }
        if let Some(container) = meal_container {
            nbt.put_compound(CONTAINER, container);
        } else {
            nbt.child_tags.remove(CONTAINER);
        }
        Ok(update)
    }
}

fn compound(parent: &NbtCompound, key: &str) -> Result<NbtCompound> {
    match parent.get(key) {
        None => Ok(NbtCompound::new()),
        Some(NbtTag::Compound(section)) => Ok(section.clone()),
        _ => Err(format!("Olla: {key} debe ser un compuesto NBT").into()),
    }
}

fn integer(nbt: &NbtCompound, key: &str) -> Result<i32> {
    match nbt.get(key) {
        None => Ok(0),
        Some(NbtTag::Int(value)) => Ok(*value),
        _ => Err(format!("Olla: {key} debe ser un entero NBT").into()),
    }
}

fn read_slots(inventory: &mut NbtCompound) -> Result<[Option<NbtCompound>; SLOT_COUNT]> {
    let mut slots: [Option<NbtCompound>; SLOT_COUNT] = Default::default();
    if let Some(tag) = inventory.child_tags.remove(ITEMS) {
        let NbtTag::List(items) = tag else {
            return Err("Olla: Inventory.Items debe ser una lista NBT".into());
        };
        for tag in items {
            let NbtTag::Compound(mut stack) = tag else {
                return Err("Olla: cada ranura debe ser un compuesto NBT".into());
            };
            let index = stack
                .get("Slot")
                .map_or(Some(0), NbtTag::extract_byte)
                .and_then(|slot| usize::try_from(slot).ok())
                .and_then(|slot| slots.get_mut(slot))
                .ok_or("Olla: ranura fuera del inventario")?;
            let count = stack
                .get(COUNT)
                .map_or(Some(1), NbtTag::extract_int)
                .filter(|count| (1..=99).contains(count))
                .ok_or("Olla: cantidad de ítems inválida")?;
            if index.is_some()
                || stack.get_string("id").is_none()
                || stack.get("components").is_some_and(
                    |tag| !matches!(tag, NbtTag::Compound(payload) if payload.is_empty()),
                )
            {
                return Err(
                    "Olla: pila duplicada, inválida o con componentes fuera del perfil".into(),
                );
            }
            stack.put_int(COUNT, count);
            *index = Some(stack);
        }
    }
    Ok(slots)
}
fn new_stack(stack: &CookingStack) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    nbt.put_string("id", stack.id.clone());
    nbt.put_int(COUNT, i32::from(stack.count));
    nbt
}

fn item_id(stack: &NbtCompound) -> &str {
    stack.get_string("id").unwrap_or("")
}
fn amount(stack: &NbtCompound) -> i32 {
    stack.get_int(COUNT).unwrap_or(0)
}
fn same_item(left: &NbtCompound, right: &NbtCompound) -> bool {
    item_id(left) == item_id(right)
}

fn facts<'a>(id: &str, item: &impl Fn(&str) -> Option<PotItem<'a>>) -> Result<PotItem<'a>> {
    item(id)
        .filter(|info| (1..=99).contains(&info.stack_limit))
        .ok_or_else(|| format!("Olla: ítem sin registrar: {id}").into())
}

fn consume(slot: &mut Option<NbtCompound>, count: i32) {
    if let Some(stack) = slot {
        let left = amount(stack) - count;
        if left <= 0 {
            *slot = None;
        } else {
            stack.put_int(COUNT, left);
        }
    }
}

fn merge(slot: &mut Option<NbtCompound>, stack: &NbtCompound, count: i32) {
    let total = slot.as_ref().map_or(0, amount) + count;
    slot.get_or_insert_with(|| stack.clone())
        .put_int(COUNT, total);
}
