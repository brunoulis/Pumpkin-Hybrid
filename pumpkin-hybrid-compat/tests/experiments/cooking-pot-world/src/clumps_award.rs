use pumpkin_core::{entity::experience_orb::ExperienceOrbEntity, world::World};
use pumpkin_data::entity::EntityType;
use pumpkin_nbt::NbtCompound;
use pumpkin_util::math::{boundingbox::BoundingBox, vector3::Vector3};
use std::sync::Arc;

const FRESH: Vector3<f64> = Vector3::new(3.5, 150.0, 5.5);
const EXISTING: Vector3<f64> = Vector3::new(6.5, 150.0, 5.5);
const FAR: Vector3<f64> = Vector3::new(9.5, 150.0, 5.5);
const ZERO: Vector3<f64> = Vector3::new(13.5, 150.0, 5.5);

pub fn run(world: &Arc<World>) {
    ExperienceOrbEntity::spawn(world, FRESH, 11);
    ExperienceOrbEntity::spawn(world, EXISTING, 3);
    let area = BoundingBox::new(
        EXISTING.add_raw(-0.5, -0.5, -0.5),
        EXISTING.add_raw(0.5, 0.5, 0.5),
    );
    let candidates = world.get_entities_of_type_at_box(&area, is_orb);
    let mut aged = NbtCompound::new();
    candidates[0].write_custom_nbt(&mut aged);
    aged.put_short("Age", 42);
    candidates[0].read_custom_nbt(&aged);
    ExperienceOrbEntity::spawn(world, EXISTING, 7);
    ExperienceOrbEntity::spawn(world, FAR.add_raw(0.875, 0.0, 0.0), 3);
    ExperienceOrbEntity::spawn(world, FAR, 1);
    ExperienceOrbEntity::spawn(world, ZERO, 0);
    assert_orbs(world, FRESH, &[(11, 2, &[("1", 1), ("3", 1), ("7", 1)])]);
    assert_orbs(world, EXISTING, &[(10, 1, &[("3", 1), ("7", 1)])]);
    assert_orbs(world, FAR, &[(1, 1, &[]), (3, 1, &[])]);
    assert_orbs(world, ZERO, &[]);
    println!("CLUMPS_WORLD_AWARD_OK");
}

fn is_orb(entity: &EntityType) -> bool {
    entity == &EntityType::EXPERIENCE_ORB
}

type Expected<'a> = (i16, i32, &'a [(&'a str, i32)]);

fn assert_orbs(world: &World, pos: Vector3<f64>, expected: &[Expected<'_>]) {
    let area = BoundingBox::new(pos.add_raw(-1.25, -1.0, -1.0), pos.add_raw(1.25, 1.0, 1.0));
    let candidates = world.get_entities_of_type_at_box(&area, is_orb);
    let mut actual: Vec<_> = candidates
        .iter()
        .map(|orb| {
            let mut nbt = NbtCompound::new();
            orb.write_custom_nbt(&mut nbt);
            nbt
        })
        .collect();
    assert_eq!(actual.len(), expected.len(), "orbs at {pos:?}");
    actual.sort_by_key(|nbt| nbt.get_short("Value"));
    for (nbt, &(value, count, entries)) in actual.iter().zip(expected) {
        assert_eq!(nbt.get_short("Value"), Some(value));
        assert_eq!(nbt.get_int("Count"), Some(count));
        assert_eq!(nbt.get_short("Age"), Some(0));
        let map = nbt.get_compound("clumpedMap");
        if !entries.is_empty() {
            assert_eq!(map.unwrap().child_tags.len(), entries.len());
            for (key, count) in entries {
                assert_eq!(map.unwrap().get_int(key), Some(*count));
            }
        }
    }
}
