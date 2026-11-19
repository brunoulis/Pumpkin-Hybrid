use super::{GeneratorTick, PreparedSolidFuel};
use crate::Result;
use pumpkin_nbt::{NbtCompound, tag::NbtTag};

const GENERATOR_ID: &str = "techreborn:solid_fuel_generator";

pub struct GeneratorFuel {
    /// Raw CookingFuel duration, before Tech Reborn applies its divisor.
    pub cooking_ticks: i32,
    /// The original slot contains a BucketItem or a lava bucket.
    pub returns_bucket: bool,
}

impl PreparedSolidFuel {
    /// Updates a saved Tech Reborn generator after discharge.
    /// The host resolves CookingFuel before the transition commits.
    pub fn tick_nbt(
        &self,
        nbt: &mut NbtCompound,
        capacity: i64,
        generation: i32,
        fuel: impl FnOnce(&NbtCompound) -> Result<GeneratorFuel>,
    ) -> Result<GeneratorTick> {
        if nbt.get_string("id") != Some(GENERATOR_ID) || capacity < 0 || generation < 0 {
            return Err("Generador: entidad o configuración fuera del perfil".into());
        }
        let power = section(nbt, "PowerAcceptor")?;
        let energy = number(power, "energy", NbtTag::extract_long)?;
        if !(0..=capacity).contains(&energy) {
            return Err("Generador: energía fuera de la capacidad del depósito".into());
        }
        let elapsed = number(Some(nbt), "BurnTime", NbtTag::extract_int)?;
        let duration = number(Some(nbt), "TotalBurnTime", NbtTag::extract_int)?;
        let free = capacity - energy;
        let mut result = self.tick(elapsed, duration, free, generation, 0);
        let mut new_inventory = None;

        if result.burn_time == 0
            && let Some(inventory) = section(nbt, "Items")?
            && let Some((index, stack)) = fuel_slot(inventory)?
        {
            let count = number(Some(stack), "count", NbtTag::extract_int)?;
            let count = if stack.has("count") { count } else { 1 };
            if !(1..=99).contains(&count) || stack.get_string("id").is_none() {
                return Err("Generador: pila de combustible inválida".into());
            }
            let fuel = fuel(stack)?;
            result = self.tick(
                elapsed,
                duration,
                free,
                generation,
                fuel.cooking_ticks / self.fuel_divisor,
            );
            if result.consume_fuel {
                let mut inventory = inventory.clone();
                let mut items = inventory.get_list("Items").unwrap().to_vec();
                if count > 1 {
                    let mut stack = stack.clone();
                    stack.put_int("count", count - 1);
                    items[index] = stack.into();
                } else if fuel.returns_bucket {
                    let mut bucket = NbtCompound::new();
                    bucket.put_byte("Slot", 0);
                    bucket.put_string("id", "minecraft:bucket".into());
                    bucket.put_int("count", 1);
                    items[index] = bucket.into();
                } else {
                    items.remove(index);
                }
                inventory.put_list("Items", items);
                new_inventory = Some(inventory);
            }
        }

        if result.produced != 0 || power.is_none_or(|power| !power.has("energy")) {
            let mut power = power.cloned().unwrap_or_default();
            power.put_long("energy", energy + i64::from(result.produced));
            nbt.put_compound("PowerAcceptor", power);
        }
        nbt.put_int("BurnTime", result.burn_time);
        nbt.put_int("TotalBurnTime", result.total_burn_time);
        if let Some(inventory) = new_inventory {
            nbt.put_compound("Items", inventory);
        }
        Ok(result)
    }
}

fn section<'a>(nbt: &'a NbtCompound, key: &str) -> Result<Option<&'a NbtCompound>> {
    match nbt.get(key) {
        None => Ok(None),
        Some(NbtTag::Compound(section)) => Ok(Some(section)),
        _ => Err(format!("Generador: {key} debe ser un compuesto").into()),
    }
}

fn number<T: Default>(
    nbt: Option<&NbtCompound>,
    key: &str,
    read: impl FnOnce(&NbtTag) -> Option<T>,
) -> Result<T> {
    match nbt.and_then(|nbt| nbt.get(key)) {
        None => Ok(T::default()),
        Some(tag) => {
            read(tag).ok_or_else(|| format!("Generador: valor NBT inválido en {key}").into())
        }
    }
}

fn fuel_slot(inventory: &NbtCompound) -> Result<Option<(usize, &NbtCompound)>> {
    let Some(tag) = inventory.get("Items") else {
        return Ok(None);
    };
    let NbtTag::List(items) = tag else {
        return Err("Generador: Items debe ser una lista".into());
    };
    let mut fuel = None;
    for (index, tag) in items.iter().enumerate() {
        let stack = tag
            .extract_compound()
            .ok_or("Generador: pila NBT inválida")?;
        if number(Some(stack), "Slot", NbtTag::extract_byte)? == 0
            && fuel.replace((index, stack)).is_some()
        {
            return Err("Generador: ranura de combustible duplicada".into());
        }
    }
    Ok(fuel)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    #[ignore = "set PUMPKIN_AOT_TECH_REBORN_JAR to Tech Reborn 6.2.1"]
    fn original_generator_nbt_consumes_fuel_and_retains_other_data() {
        let jar = PathBuf::from(std::env::var_os("PUMPKIN_AOT_TECH_REBORN_JAR").unwrap());
        let cache = tempfile::tempdir().unwrap();
        let generator = crate::aot::prepare_solid_fuel(&jar, cache.path()).unwrap();
        let mut machine = NbtCompound::new();
        machine.put_string("id", GENERATOR_ID.into());
        let mut fuel = NbtCompound::new();
        fuel.put_string("id", "minecraft:lava_bucket".into());
        let mut unrelated = NbtCompound::new();
        unrelated.put_byte("Slot", 1);
        unrelated.put_string("id", "techreborn:red_cell_battery".into());
        unrelated.put_int("count", 1);
        let mut inventory = NbtCompound::new();
        inventory.put_list("Items", vec![fuel.into(), unrelated.clone().into()]);
        inventory.put_int("test_metadata", 0);
        machine.put_compound("Items", inventory);
        let mut power = NbtCompound::new();
        power.put_long("energy", 0);
        power.put_int("test_metadata", 0);
        machine.put_compound("PowerAcceptor", power);
        let before = machine.clone();
        assert!(
            generator
                .tick_nbt(&mut machine, 10000, 10, |_| Err("unsupported fuel".into()))
                .is_err()
        );
        assert_eq!(machine, before);

        let tick = generator
            .tick_nbt(&mut machine, 10000, 10, |stack| {
                assert_eq!(stack.get_string("id"), Some("minecraft:lava_bucket"));
                Ok(GeneratorFuel {
                    cooking_ticks: 20000,
                    returns_bucket: true,
                })
            })
            .unwrap();
        assert_eq!(
            (tick.burn_time, tick.total_burn_time, tick.produced),
            (5000, 5000, 0)
        );
        assert!(tick.consume_fuel);
        assert_eq!(tick.active, Some(true));
        let inventory = machine.get_compound("Items").unwrap();
        assert_eq!(inventory.get_int("test_metadata"), Some(0));
        let items = inventory.get_list("Items").unwrap();
        assert_eq!(
            items[0].extract_compound().unwrap().get_string("id"),
            Some("minecraft:bucket")
        );
        assert_eq!(items[1].extract_compound(), Some(&unrelated));

        let tick = generator
            .tick_nbt(&mut machine, 10000, 10, |_| {
                panic!("burning doesn't resolve fuel")
            })
            .unwrap();
        assert_eq!(
            (tick.burn_time, tick.total_burn_time, tick.produced),
            (4999, 5000, 10)
        );
        assert_eq!(tick.active, None);
        let power = machine.get_compound("PowerAcceptor").unwrap();
        assert_eq!(power.get_long("energy"), Some(10));
        assert_eq!(power.get_int("test_metadata"), Some(0));
    }
}
