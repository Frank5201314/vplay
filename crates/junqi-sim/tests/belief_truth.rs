use junqi_core::{random_layout, Board, RulesConfig};
use junqi_info::belief::{is_consistent, BeliefSampler, Determinization, UniformModel};
use junqi_sim::GameState;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
#[test]
fn true_world_remains_consistent_and_each_observed_step_has_1000_legal_samples() {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    for seed in [17, 20261107] {
        let rules = RulesConfig::fully_resolved_for_tests();
        let mut game = GameState::new(board.clone(), rules.clone(), true).unwrap();
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        for seat in 0..4 {
            game.setup(seat, random_layout(&mut rng)).unwrap();
        }
        // A short random trajectory; every moment, all four observer views.
        for _ in 0..5 {
            for viewer in 0..4 {
                let info = game.project(viewer, &rules).unwrap();
                let truth = Determinization {
                    assignment: game
                        .tokens()
                        .iter()
                        .filter(|t| t.owner_seat != viewer)
                        .map(|t| (t.token_id, t.piece))
                        .collect(),
                    log_weight: 0.0,
                };
                assert!(is_consistent(&info, &rules, &truth));
                let sampler = BeliefSampler::new(&info, &rules).unwrap();
                for _ in 0..1000 {
                    assert!(is_consistent(
                        &info,
                        &rules,
                        &sampler.sample(&mut rng, &UniformModel).unwrap()
                    ));
                }
            }
            if game.is_over() {
                break;
            }
            let moves = game.legal_moves().unwrap();
            let m = moves[rng.gen_range(0..moves.len())];
            game.apply_move(m.from, m.to).unwrap();
        }
    }
}
