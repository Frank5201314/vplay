use junqi_core::{Board, RulesConfig};
use junqi_sim::run_simulation;
#[test]
fn seeded_games_verify_invariants_and_repeat_the_same_outcomes() {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    let a = run_simulation(
        board.clone(),
        RulesConfig::provisional_v1(),
        8,
        20261107,
        true,
    )
    .unwrap();
    let b = junqi_sim::run_simulation_with_workers(
        board,
        RulesConfig::provisional_v1(),
        8,
        20261107,
        true,
        1,
    )
    .unwrap();
    assert_eq!(a.invariant_violations, 0);
    assert_eq!(a.outcomes, b.outcomes);
    assert_eq!(a.total_plies, b.total_plies);
}
