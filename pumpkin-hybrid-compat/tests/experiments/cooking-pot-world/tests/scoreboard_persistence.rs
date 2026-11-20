use pumpkin_core::world::scoreboard::{NoTarget, Scoreboard, ScoreboardObjective, ScoreboardScore};
use pumpkin_data::scoreboard::ScoreboardDisplaySlot;
use pumpkin_nbt::{NbtCompound, nbt_compress::read_gzip_compound_tag, tag::NbtTag};
use pumpkin_protocol::{NumberFormat, codec::var_int::VarInt, java::client::play::RenderType};
use pumpkin_util::text::{TextComponent, color::NamedColor};

#[test]
fn scoreboard_round_trips_scores_and_rebuilds_statistic_index() {
    use pumpkin_data::statistic::CustomStatistic;

    let world = tempfile::tempdir().unwrap();
    let path = world.path();
    let mut board = Scoreboard::load_from_world(path).unwrap();
    let title = TextComponent::text("Time").color_named(NamedColor::Aqua);
    board.add_objective(
        &NoTarget,
        ScoreboardObjective::new(
            "time",
            title.clone(),
            RenderType::Hearts,
            Some(NumberFormat::Blank),
            "minecraft.custom:minecraft.play_time",
        ),
    );
    board.set_display_objective(
        &NoTarget,
        ScoreboardDisplaySlot::TeamDarkPurple,
        Some("time"),
    );
    let mut score = ScoreboardScore::new(
        "player",
        "time",
        VarInt(-29),
        Some(TextComponent::text("Holder")),
        Some(NumberFormat::Fixed(TextComponent::text("Units"))),
    );
    score.locked = false;
    board.update_score(&NoTarget, score.clone());
    board.save_to_world(path).unwrap();

    let mut loaded = Scoreboard::load_from_world(path).unwrap();
    assert_eq!(loaded.get_score("player", "time"), Some(&score));
    let objective = loaded.get_objective("time").unwrap();
    assert_eq!(objective.display_name, title);
    assert_eq!(objective.render_type, RenderType::Hearts);
    assert_eq!(objective.number_format, Some(NumberFormat::Blank));
    assert_eq!(
        loaded.get_display_objective(ScoreboardDisplaySlot::TeamDarkPurple),
        Some("time")
    );
    loaded.add_custom_stat_scores(&NoTarget, "player", [CustomStatistic::PlayTime], 1);
    assert_eq!(loaded.get_score_value("player", "time"), Some(-28));
    loaded.remove_objective(&NoTarget, "time");
    loaded.save_to_world(path).unwrap();
    let cleared = Scoreboard::load_from_world(path).unwrap();
    assert!(cleared.get_objectives().is_empty());
    assert!(cleared.get_scores().is_empty());
    assert!(cleared.get_display_slots().is_empty());
}

#[test]
fn increments_death_objectives_and_restores_the_styled_list() {
    let world = tempfile::tempdir().unwrap();
    let mut board = Scoreboard::new();
    let styled = TextComponent::empty().color_named(NamedColor::Red);
    let format = NumberFormat::Styled(*styled.0.style);
    for (name, criterion) in [
        ("deaths", "deathCount"),
        ("another", "deathCount"),
        ("dummy", "dummy"),
    ] {
        board.add_objective(
            &NoTarget,
            ScoreboardObjective::new(
                name,
                TextComponent::text(name),
                RenderType::Integer,
                None,
                criterion,
            ),
        );
    }
    let mut deaths = board.get_objective("deaths").unwrap().clone();
    deaths.number_format = Some(format.clone());
    board.update_objective(&NoTarget, deaths);
    board.set_display_objective(&NoTarget, ScoreboardDisplaySlot::List, Some("deaths"));
    board.set_score_value(&NoTarget, "holder", "dummy", 0);
    board.increment_criterion(&NoTarget, "holder", "deathCount");
    board.save_to_world(world.path()).unwrap();

    let mut loaded = Scoreboard::load_from_world(world.path()).unwrap();
    assert_eq!(
        loaded.get_display_objective(ScoreboardDisplaySlot::List),
        Some("deaths")
    );
    assert_eq!(
        loaded.get_objective("deaths").unwrap().number_format,
        Some(format)
    );
    assert_eq!(loaded.get_score_value("holder", "deaths"), Some(1));
    assert_eq!(loaded.get_score_value("holder", "another"), Some(1));
    loaded.increment_criterion(&NoTarget, "holder", "deathCount");
    assert_eq!(loaded.get_score_value("holder", "deaths"), Some(2));
    assert_eq!(loaded.get_score_value("holder", "another"), Some(2));
    assert_eq!(loaded.get_score_value("holder", "dummy"), Some(0));
}

#[test]
fn scoreboard_rejects_a_corrupt_existing_file() {
    let world = tempfile::tempdir().unwrap();
    let data = world.path().join("data/minecraft");
    std::fs::create_dir_all(&data).unwrap();
    let file = data.join("scoreboard.dat");
    std::fs::write(&file, b"invalid scoreboard").unwrap();
    assert!(Scoreboard::load_from_world(world.path()).is_err());
    assert_eq!(std::fs::read(file).unwrap(), b"invalid scoreboard");
}

#[test]
fn scoreboard_preserves_imported_text_fields_when_updating_a_score() {
    use pumpkin_world::world_info::{
        MAXIMUM_SUPPORTED_WORLD_DATA_VERSION,
        data_files::{scoreboard_path, write_scoreboard_data},
    };

    let world = tempfile::tempdir().unwrap();
    let mut translated = NbtCompound::new();
    translated.put_string("translate", "test.counter".into());
    translated.put_string("fallback", "Counter".into());
    let mut objective = NbtCompound::new();
    objective.put_string("Name", "counter".into());
    objective.put_compound("DisplayName", translated.clone());
    let mut contextual = NbtCompound::new();
    contextual.put_string("name", "holder".into());
    contextual.put_string("objective", "counter".into());
    let mut display = NbtCompound::new();
    display.put_compound("score", contextual);
    let mut score = NbtCompound::new();
    score.put_string("Name", "holder".into());
    score.put_string("Objective", "counter".into());
    score.put_compound("display", display.clone());
    let mut data = NbtCompound::new();
    data.put_list("Objectives", vec![NbtTag::Compound(objective)]);
    data.put_list("PlayerScores", vec![NbtTag::Compound(score)]);
    let mut root = NbtCompound::new();
    root.put_int("DataVersion", MAXIMUM_SUPPORTED_WORLD_DATA_VERSION);
    root.put_compound("data", data);
    write_scoreboard_data(world.path(), root).unwrap();

    let mut board = Scoreboard::load_from_world(world.path()).unwrap();
    board.set_score_value(&NoTarget, "holder", "counter", 17);
    board.save_to_world(world.path()).unwrap();
    let file = std::fs::File::open(scoreboard_path(world.path())).unwrap();
    let root = read_gzip_compound_tag(file).unwrap();
    let data = root.get_compound("data").unwrap();
    let objective = data.get_list("Objectives").unwrap()[0]
        .extract_compound()
        .unwrap();
    let score = data.get_list("PlayerScores").unwrap()[0]
        .extract_compound()
        .unwrap();
    assert_eq!(objective.get_compound("DisplayName"), Some(&translated));
    assert_eq!(score.get_compound("display"), Some(&display));
    assert_eq!(score.get_int("Score"), Some(17));
}
