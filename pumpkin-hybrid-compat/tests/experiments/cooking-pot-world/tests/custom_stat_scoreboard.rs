use pumpkin_core::world::scoreboard::{NoTarget, Scoreboard, ScoreboardObjective};
use pumpkin_data::statistic::CustomStatistic;
use pumpkin_protocol::java::client::play::RenderType;
use pumpkin_util::text::TextComponent;

fn add_objective(board: &mut Scoreboard, name: &str, criterion: &str) {
    board.add_objective(
        &NoTarget,
        ScoreboardObjective::new(
            name,
            TextComponent::text(name.to_owned()),
            RenderType::Integer,
            None,
            criterion,
        ),
    );
}

#[test]
fn custom_stat_increments_multiple_objectives_and_respects_reset_and_removal() {
    let mut board = Scoreboard::new();
    add_objective(&mut board, "time", "minecraft.custom:minecraft.play_time");
    add_objective(
        &mut board,
        "duplicate",
        "minecraft.custom:minecraft.play_time",
    );
    add_objective(
        &mut board,
        "leaves",
        "minecraft.custom:minecraft.leave_game",
    );
    add_objective(&mut board, "control", "dummy");
    add_objective(&mut board, "unknown", "minecraft.custom:example.play_time");
    board.set_score_value(&NoTarget, "player", "time", i32::MAX);
    board.set_score_value(&NoTarget, "other", "time", 1);
    board.set_score_value(&NoTarget, "player", "control", 0);

    board.add_custom_stat_scores(&NoTarget, "player", [CustomStatistic::PlayTime], 1);
    assert_eq!(board.get_score_value("player", "time"), Some(i32::MIN));
    assert_eq!(board.get_score_value("player", "duplicate"), Some(1));
    assert_eq!(board.get_score_value("player", "leaves"), None);
    assert_eq!(board.get_score_value("player", "unknown"), None);
    assert_eq!(board.get_score_value("other", "time"), Some(1));

    board.remove_score(&NoTarget, "player", "time");
    board.remove_objective(&NoTarget, "duplicate");
    add_objective(&mut board, "duplicate", "dummy");
    board.add_custom_stat_scores(
        &NoTarget,
        "player",
        [CustomStatistic::PlayTime, CustomStatistic::LeaveGame],
        1,
    );
    assert_eq!(board.get_score_value("player", "time"), Some(1));
    assert_eq!(board.get_score_value("player", "leaves"), Some(1));
    assert_eq!(board.get_score_value("player", "duplicate"), None);
    assert_eq!(board.get_score_value("player", "control"), Some(0));
}
