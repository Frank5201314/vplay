use junqi_core::{Board, RuleError, RulesConfig};
use junqi_sim::GameState;
fn board() -> Board {
    Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap()
}
fn layouts() -> Vec<junqi_core::Layout> {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/sample_layout_only.expected-layouts.json"
    ))
    .unwrap()
}
#[test]
fn unresolved_setup_and_synthetic_are_never_silent() {
    assert!(matches!(
        GameState::new(board(), RulesConfig::default(), true),
        Err(RuleError::UnresolvedRule("first_seat"))
    ));
    assert!(GameState::new(board(), RulesConfig::provisional_v1(), false).is_err());
    let preset = RulesConfig::provisional_v1();
    for field in [
        "first_seat",
        "turn_direction",
        "commander_death_reveals_flag",
        "no_capture_counting",
        "defeated_piece_visibility",
    ] {
        assert!(preset.assumptions().iter().any(|a| a.field == field));
    }
}
#[test]
fn moves_events_atomic_errors_and_replay_hashes() {
    let rules = RulesConfig::fully_resolved_for_tests();
    let mut game = GameState::new(board(), rules.clone(), true).unwrap();
    for (seat, layout) in layouts().into_iter().enumerate() {
        game.setup(seat as u8, layout).unwrap();
    }
    let before = game.hash();
    assert!(game.apply_move(0, 0).is_err());
    assert_eq!(game.hash(), before);
    for _ in 0..30 {
        if game.is_over() {
            break;
        }
        let moves = game.legal_moves().unwrap();
        let Some(m) = moves.first() else { break };
        game.apply_move(m.from, m.to).unwrap();
        assert_eq!(game.hash(), game.recompute_hash());
    }
    let replay = GameState::replay(board(), rules, game.events(), true).unwrap();
    assert_eq!(game.hash(), replay.hash());
    let lines = junqi_core::event::to_json_lines(game.events()).unwrap();
    assert_eq!(
        junqi_core::event::from_json_lines(&lines).unwrap(),
        game.events()
    );
}
#[test]
fn timeout_skips_defeated_and_both_opponents_end_the_game() {
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.timeout_limit = 1;
    let mut game = GameState::new(board(), rules, true).unwrap();
    for (seat, layout) in layouts().into_iter().enumerate() {
        game.setup(seat as u8, layout).unwrap();
    }
    let m = game.legal_moves().unwrap()[0];
    game.apply_move(m.from, m.to).unwrap();
    game.apply_timeout(1).unwrap();
    let m = game.legal_moves().unwrap()[0];
    game.apply_move(m.from, m.to).unwrap();
    game.apply_timeout(3).unwrap();
    assert!(game.is_over());
    assert_eq!(game.winner_team(), Some(0));
    assert_eq!(game.hash(), game.recompute_hash());
}
#[test]
fn quiet_draw_and_strict_event_keys() {
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.no_capture_draw_steps = 1;
    let mut game = GameState::new(board(), rules.clone(), true).unwrap();
    for (seat, layout) in layouts().into_iter().enumerate() {
        game.setup(seat as u8, layout).unwrap();
    }
    let m = game
        .legal_moves()
        .unwrap()
        .into_iter()
        .find(|m| game.piece_at(m.to).is_none())
        .unwrap();
    game.apply_move(m.from, m.to).unwrap();
    assert!(game.is_over());
    assert_eq!(game.winner_team(), None);
    assert!(junqi_core::event::from_json_lines(
        r#"{"protocol_version":1,"type":"timeout","seat":0,"secret":1}"#
    )
    .is_err());
}
