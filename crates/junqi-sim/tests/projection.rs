use junqi_core::{Board, RulesConfig};
use junqi_info::InfoState;
use junqi_sim::GameState;
#[test]
fn every_step_matches_projection_and_independent_event_reduction() {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    let layouts: Vec<junqi_core::Layout> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/sample_layout_only.expected-layouts.json"
    ))
    .unwrap();
    for (visible_allies, scope) in [
        (false, junqi_core::RevealScope::Participants),
        (true, junqi_core::RevealScope::Participants),
        (false, junqi_core::RevealScope::Everyone),
        (false, junqi_core::RevealScope::Nobody),
        (false, junqi_core::RevealScope::ParticipantsAndAllies),
    ] {
        let mut rules = RulesConfig::fully_resolved_for_tests();
        rules.ally_identities_visible = visible_allies;
        rules.battle_reveal_scope = scope;
        rules.defeated_piece_visibility = scope;
        rules.timeout_limit = 1;
        let mut game = GameState::new(board.clone(), rules.clone(), true).unwrap();
        for (seat, layout) in layouts.clone().into_iter().enumerate() {
            game.setup(seat as u8, layout).unwrap();
        }
        let mut views: Vec<_> = (0..4)
            .map(|s| InfoState::from_events(s, &board, &rules, game.events()).unwrap())
            .collect();
        let mut seed = 20261107_u64;
        for _ in 0..100 {
            for (seat, view) in views.iter().enumerate() {
                assert_eq!(&game.project(seat as u8, &rules).unwrap(), view);
            }
            if game.is_over() {
                break;
            }
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let moves = game.legal_moves().unwrap();
            let m = moves[(seed >> 32) as usize % moves.len()];
            let events = game.apply_move(m.from, m.to).unwrap();
            for view in &mut views {
                for event in &events {
                    view.apply_event(event, &board, &rules).unwrap();
                }
            }
        }
        if !game.is_over() {
            let events = game.apply_timeout(game.turn()).unwrap();
            for view in &mut views {
                for event in &events {
                    view.apply_event(event, &board, &rules).unwrap();
                }
            }
        }
        for seat in 0..4 {
            assert_eq!(
                game.project(seat as u8, &rules).unwrap(),
                InfoState::from_events(seat as u8, &board, &rules, game.events()).unwrap()
            );
        }
    }
}
