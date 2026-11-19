use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{
        ConsumableImpl, ConsumeAnimation, ConsumeEffect, FoodImpl, IdOr, StatusEffectInstance,
        UseRemainderImpl,
    },
    item::Item,
    item_registry::ItemRegistration,
    item_stack::ItemStack,
    sound::Sound,
};
use pumpkin_hybrid_compat::{Result, aot::AppleCider};
use std::{borrow::Cow, path::Path};

pub(super) fn register(jar: &Path) -> Result<()> {
    let cider = AppleCider::load(jar)?;
    let absorption = StatusEffectInstance {
        effect_id: "minecraft:absorption".into(),
        amplifier: 0,
        duration: cider.absorption_ticks,
        ambient: false,
        show_particles: true,
        show_icon: true,
    };
    Item::register_dynamic(ItemRegistration {
        key: AppleCider::KEY.to_owned(),
        max_stack_size: Some(cider.stack_size),
        components: vec![
            (
                DataComponent::Food,
                Box::new(FoodImpl {
                    nutrition: 0,
                    saturation: 0.0,
                    can_always_eat: true,
                }),
            ),
            (
                DataComponent::Consumable,
                Box::new(ConsumableImpl::new(
                    1.6,
                    ConsumeAnimation::Drink,
                    IdOr::Id(Sound::EntityGenericDrink),
                    false,
                    Cow::Owned(vec![ConsumeEffect::ApplyEffects((
                        Cow::Owned(vec![absorption]),
                        1.0,
                    ))]),
                )),
            ),
            (
                DataComponent::UseRemainder,
                Box::new(UseRemainderImpl {
                    remainder: Some(ItemStack::new(1, &Item::GLASS_BOTTLE)),
                }),
            ),
        ],
    })?;
    Ok(())
}

pub(super) fn container_for(id: &str) -> Option<&'static str> {
    match id {
        "farmersdelight:cooked_rice" => Some("minecraft:bowl"),
        AppleCider::KEY => Some(AppleCider::CONTAINER),
        _ => None,
    }
}
