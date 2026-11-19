use pumpkin_data::{
    data_component::DataComponent,
    data_component_impl::{CookingPotContainerImpl, CookingPotMealImpl},
    item::Item,
    item_stack::ItemStack,
};
use pumpkin_protocol::{
    codec::{
        data_component::{component_wire_id, install_fabric_component_ids},
        item_stack_seralizer::ItemStackSerializer,
    },
    ser::NetworkReadExt,
};
use std::io::Cursor;

#[test]
fn farmer_only_uses_the_advertised_contiguous_component_ids() {
    install_fabric_component_ids(false, true).unwrap();
    let first = DataComponent::TeamRebornEnergy.to_id();
    assert_eq!(component_wire_id(DataComponent::TeamRebornEnergy), None);
    assert_eq!(
        component_wire_id(DataComponent::CookingPotMeal),
        Some(first)
    );
    assert_eq!(
        component_wire_id(DataComponent::CookingPotContainer),
        Some(first + 1)
    );

    let mut stack = ItemStack::new(1, &Item::POTATO);
    stack.set_data_component(
        CookingPotMealImpl::new(ItemStack::new(2, &Item::MUSHROOM_STEW)).unwrap(),
    );
    stack.set_data_component(CookingPotContainerImpl::new(ItemStack::new(1, &Item::BOWL)).unwrap());
    let mut bytes = Vec::new();
    ItemStackSerializer::from(stack.clone())
        .write(&mut bytes)
        .unwrap();
    let mut packet = Cursor::new(bytes.as_slice());
    assert_eq!(packet.get_var_int().unwrap().0, 1);
    assert_eq!(packet.get_var_int().unwrap().0, i32::from(Item::POTATO.id));
    assert_eq!(packet.get_var_int().unwrap().0, 2);
    assert_eq!(packet.get_var_int().unwrap().0, 0);
    assert_eq!(packet.get_var_int().unwrap().0, i32::from(first));
    let decoded = ItemStackSerializer::read(&mut Cursor::new(bytes))
        .unwrap()
        .to_stack();
    assert!(decoded.are_equal(&stack));
}
