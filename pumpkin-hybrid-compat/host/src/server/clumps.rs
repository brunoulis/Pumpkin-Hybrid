use pumpkin_core::{
    entity::{
        Entity, EntityBase,
        experience_orb::ExperienceOrbEntity,
        living::LivingEntity,
        player::{MendingStep, Player},
    },
    server::Server,
    world::{World, entity_islands::AuditedReach},
};
use pumpkin_data::{damage::DamageType, entity::EntityType, tracked_data::experience_orb};
use pumpkin_hybrid_compat::{
    Result,
    aot::{PreparedClumps, prepare_clumps},
};
use pumpkin_nbt::{compound::NbtCompound, tag::NbtTag};
use pumpkin_util::math::{boundingbox::BoundingBox, get_section_cord, vector3::Vector3};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

const SCAN_PERIOD: i32 = 20;
const SCAN_RADIUS: f64 = 0.5;

pub fn install(jar: &Path, cache: &Path) -> Result<()> {
    let module = Arc::new(prepare_clumps(jar, cache)?);
    tracing::info!(
        "Módulo AOT {} en {} (Clumps)",
        if module.cache_hit {
            "reutilizado"
        } else {
            "compilado"
        },
        module.module.display()
    );
    if !ExperienceOrbEntity::install_decorator(
        move |orb| {
            Arc::new(ClumpsOrb {
                orb,
                module: module.clone(),
                data: Mutex::default(),
                claimed: AtomicBool::new(false),
            })
        },
        merge_spawn,
    ) {
        return Err("Clumps: ya existe un decorador de orbes".into());
    }
    Ok(())
}

struct ClumpsOrb {
    orb: ExperienceOrbEntity,
    module: Arc<PreparedClumps>,
    data: Mutex<Option<OrbData>>,
    claimed: AtomicBool,
}

struct OrbData {
    entries: Vec<[i32; 2]>,
    total: i32,
    count: i32,
}

fn numeric_int(tag: &NbtTag) -> Option<i32> {
    match *tag {
        NbtTag::Byte(value) => Some(value.into()),
        NbtTag::Short(value) => Some(value.into()),
        NbtTag::Int(value) => Some(value),
        NbtTag::Long(value) => Some(value as i32),
        NbtTag::Float(value) => Some(value.floor() as i32),
        NbtTag::Double(value) => Some(value.floor() as i32),
        _ => None,
    }
}

impl ClumpsOrb {
    fn data(&self) -> std::sync::MutexGuard<'_, Option<OrbData>> {
        self.data.lock().expect("Clumps orb data")
    }

    fn single(&self) -> OrbData {
        let value = self.orb.value() as i32;
        OrbData {
            entries: vec![[value, 1]],
            total: value,
            count: 1,
        }
    }

    fn merge_entries(&self, entries: impl IntoIterator<Item = [i32; 2]>, age: i32) {
        let mut state = self.data();
        let data = state.get_or_insert_with(|| self.single());
        data.count = data
            .entries
            .iter()
            .map(|pair| pair[1])
            .reduce(i32::wrapping_add)
            .unwrap_or(1);
        data.entries.extend(entries);
        self.orb.set_lifetime_ticks(self.module.merge(
            &mut data.entries,
            self.orb.lifetime_ticks(),
            age,
        ));
        data.total = self.module.resolve(&data.entries).0;
        self.get_entity()
            .set_synced_data(experience_orb::DATA_VALUE, data.total);
    }

    fn repair_and_collect(&self, player: &Player, entries: &[[i32; 2]]) -> i32 {
        let mut total = 0_i32;
        let mut exhausted = false;
        for &[value, count] in entries {
            if value <= 0 || count <= 0 {
                continue;
            }
            if exhausted {
                total = total.wrapping_add(value.wrapping_mul(count));
                continue;
            }
            for portion in 0..count {
                let mut xp = value;
                while xp > 0 {
                    match player.try_mending_from_xp(xp, |damage| self.module.mend_step(xp, damage))
                    {
                        MendingStep::NoTarget => {
                            exhausted = true;
                            break;
                        }
                        MendingStep::Cancelled => break,
                        MendingStep::Repaired(remaining) => xp = remaining,
                    }
                }
                total = total.wrapping_add(xp.max(0));
                if exhausted {
                    total = total.wrapping_add(value.wrapping_mul(count - portion - 1));
                    break;
                }
            }
        }
        total
    }

    fn scan(&self) {
        let entity = self.get_entity();
        if entity.is_removed() || entity.tick_count.load(Ordering::Relaxed) % SCAN_PERIOD != 1 {
            return;
        }
        let world = entity.world.load();
        let area = entity
            .bounding_box
            .load()
            .expand(SCAN_RADIUS, SCAN_RADIUS, SCAN_RADIUS);
        for hit in candidates(&world, &area) {
            let Some(other) = hit.cast_any().downcast_ref::<Self>() else {
                continue;
            };
            let target = other.get_entity();
            if target.entity_id == entity.entity_id {
                continue;
            }
            world.with_live_entities(&[entity.entity_id, target.entity_id], || {
                if self.claimed.load(Ordering::Acquire)
                    || other.claimed.swap(true, Ordering::AcqRel)
                {
                    return;
                }
                let entries = other
                    .data()
                    .as_ref()
                    .map(|data| data.entries.clone())
                    .unwrap_or_else(|| other.single().entries);
                self.merge_entries(entries, other.orb.lifetime_ticks());
                target.remove();
            });
        }
    }
}

fn candidates(world: &World, area: &BoundingBox) -> Vec<Arc<dyn EntityBase>> {
    let mut candidates =
        world.get_entities_of_type_at_box(area, |ty| ty == &EntityType::EXPERIENCE_ORB);
    // Vanilla walks X sections first, then their packed unsigned Z and Y coordinates.
    candidates.sort_by_key(|hit| {
        let pos = hit.get_entity().pos.load();
        let section = |coord: f64| get_section_cord(coord.floor() as i32);
        (
            section(pos.x),
            section(pos.z) & 0x3f_ffff,
            section(pos.y) & 0xf_ffff,
        )
    });
    candidates
}

fn merge_spawn(world: &World, position: Vector3<f64>, value: u32) -> bool {
    // The fixed 26.3.2 injection searches a unit cube and accepts any live orb.
    let area = BoundingBox::new(
        position.add_raw(-0.5, -0.5, -0.5),
        position.add_raw(0.5, 0.5, 0.5),
    );
    for hit in candidates(world, &area) {
        let Some(orb) = hit.cast_any().downcast_ref::<ClumpsOrb>() else {
            continue;
        };
        let entity = orb.get_entity();
        let mut merged = false;
        world.with_live_entities(&[entity.entity_id], || {
            if !orb.claimed.load(Ordering::Acquire) {
                orb.merge_entries([[value as i32, 1]], 0);
                orb.orb.set_lifetime_ticks(0);
                merged = true;
            }
        });
        if merged {
            return true;
        }
    }
    false
}

impl EntityBase for ClumpsOrb {
    fn get_living_entity(&self) -> Option<&LivingEntity> {
        self.orb.get_living_entity()
    }

    fn get_entity(&self) -> &Entity {
        self.orb.get_entity()
    }

    fn audited_reach(&self) -> Option<AuditedReach> {
        let mut reach = self.orb.audited_reach()?;
        if self.get_entity().tick_count.load(Ordering::Relaxed) % SCAN_PERIOD == 0 {
            reach.entities = reach.entities.max(SCAN_RADIUS);
        }
        Some(reach)
    }

    #[cfg(not(feature = "registry-draft"))]
    fn do_water_splash_effect(&self, caller: &dyn EntityBase) {
        self.orb.do_water_splash_effect(caller);
    }

    fn tick(&self, caller: &dyn EntityBase, server: &Server) {
        if !self.get_entity().is_removed() {
            self.orb
                .tick_with_before_motion(caller, server, || self.scan());
        }
    }

    fn damage_with_context(
        &self,
        caller: &dyn EntityBase,
        amount: f32,
        damage_type: DamageType,
        position: Option<Vector3<f64>>,
        source: Option<&dyn EntityBase>,
        cause: Option<&dyn EntityBase>,
    ) -> bool {
        self.orb
            .damage_with_context(caller, amount, damage_type, position, source, cause)
    }

    fn get_gravity(&self) -> f64 {
        self.orb.get_gravity()
    }

    #[cfg(not(feature = "registry-draft"))]
    fn receives_player_touch(&self) -> bool {
        self.orb.receives_player_touch()
    }

    fn read_custom_nbt(&self, nbt: &NbtCompound) {
        self.orb.read_custom_nbt(nbt);
        if let Some(age) = nbt.get_numeric_short("Age") {
            self.orb.set_lifetime_ticks(i32::from(age));
        }
        let count = nbt
            .get("Count")
            .and_then(numeric_int)
            .filter(|count| *count > 0)
            .unwrap_or(1);
        let mut entries = match nbt.get_compound("clumpedMap") {
            Some(map) => map
                .child_tags
                .iter()
                .filter_map(|(key, tag)| {
                    Some([key.parse::<i32>().ok()?, numeric_int(tag).unwrap_or(0)])
                })
                .collect(),
            None => vec![[
                nbt.get_numeric_short("Value")
                    .map_or(self.orb.value() as i32, i32::from),
                count,
            ]],
        };
        self.module.merge(&mut entries, 0, 0);
        let total = self.module.resolve(&entries).0;
        self.get_entity()
            .set_synced_data(experience_orb::DATA_VALUE, total);
        *self.data() = Some(OrbData {
            entries,
            total,
            count,
        });
    }

    fn write_custom_nbt(&self, nbt: &mut NbtCompound) {
        self.orb.write_custom_nbt(nbt);
        let state = self.data();
        nbt.put_short("Age", self.orb.lifetime_ticks() as i16);
        if let Some(data) = &*state {
            nbt.put_short("Value", data.total as i16);
            nbt.put_int("Count", data.count);
            let mut map = NbtCompound::new();
            for &[value, count] in &data.entries {
                map.put_int(&value.to_string(), count);
            }
            nbt.put_compound("clumpedMap", map);
        } else {
            nbt.put_short("Value", self.orb.value() as i16);
            nbt.put_int("Count", 1);
        }
    }

    fn cast_any(&self) -> &dyn std::any::Any {
        self
    }

    fn on_player_collision(&self, player: &Arc<Player>) {
        let entity = self.get_entity();
        if entity.is_removed() || self.claimed.swap(true, Ordering::AcqRel) {
            return;
        }
        if !player.living_entity.pickup(entity, 1) {
            self.claimed.store(false, Ordering::Release);
            return;
        }
        let world = entity.world.load();
        let mut collected = None;
        if !world.with_live_entities(&[entity.entity_id], || {
            collected = self.data().take();
            entity.remove();
        }) {
            self.claimed.store(false, Ordering::Release);
            return;
        }
        let single = [[self.orb.value() as i32, 1]];
        let entries = collected
            .as_ref()
            .map_or(single.as_slice(), |data| data.entries.as_slice());
        let xp = self.repair_and_collect(player, entries);
        if xp > 0 {
            player.add_experience_points(xp);
        }
    }
}
