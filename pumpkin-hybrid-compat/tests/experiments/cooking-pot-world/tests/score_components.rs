use pumpkin_util::text::{TextComponent, TextContent};

#[test]
fn score_components_survive_parsing_and_nbt_round_trip() {
    let input =
        r#"[{"text":"Minutes: "},{"score":{"name":"@s","objective":"time"},"color":"gold"}]"#;
    let message: TextComponent = serde_json::from_str(input).unwrap();
    let TextContent::Score { score } = &*message.0.extra[0].content else {
        panic!("expected a score component");
    };
    assert_eq!(score.name, "@s");
    assert_eq!(score.objective, "time");
    let saved =
        message.to_nbt_tag_for_version(&pumpkin_util::version::JavaMinecraftVersion::V_26_3);
    assert_eq!(TextComponent::try_from_nbt(&saved).unwrap(), message);
}

#[test]
fn command_argument_accepts_snbt_score_components() {
    use pumpkin_command::{
        argument_types::{argument_type::ArgumentType, component::ComponentArgumentType},
        string_reader::StringReader,
    };
    use pumpkin_core::command::CommandSource;

    let input = "{score:{name:'@s',objective:'time'},color:'red'}";
    let mut reader = StringReader::new(input);
    let parsed = <ComponentArgumentType as ArgumentType<CommandSource>>::parse(
        &ComponentArgumentType,
        &mut reader,
    )
    .unwrap();
    let TextContent::Score { score } = &*parsed.0.content else {
        panic!("expected an SNBT score component");
    };
    assert_eq!(score.name, "@s");
    assert_eq!(score.objective, "time");
    assert!(reader.remaining_part().is_empty());
}

#[test]
fn storage_component_preserves_interpretation_and_separator_in_nbt() {
    let component: TextComponent = serde_json::from_str(
        r#"{"nbt":"pad.coords","storage":"example:text","interpret":true,"separator":{"text":" | "}}"#,
    )
    .unwrap();
    let TextContent::StorageNbt {
        nbt,
        storage,
        interpret,
        separator,
        ..
    } = &*component.0.content
    else {
        panic!("expected a storage component");
    };
    assert_eq!(nbt, "pad.coords");
    assert_eq!(storage, "example:text");
    assert_eq!(*interpret, Some(true));
    assert!(separator.is_some());
    let tag =
        component.to_nbt_tag_for_version(&pumpkin_util::version::JavaMinecraftVersion::V_26_3);
    assert_eq!(TextComponent::try_from_nbt(&tag).unwrap(), component);
}
