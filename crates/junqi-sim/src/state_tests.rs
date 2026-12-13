use super::*;

fn tactical(rules: RulesConfig, entries: &[(u8, u8, u16, Piece)]) -> GameState {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    let mut game = GameState::new(board, rules, true).unwrap();
    game.p.setup_mask = 15;
    game.p.tokens = entries
        .iter()
        .map(|&(seat, slot, node, piece)| SimToken {
            token_id: seat as u16 * 30 + slot as u16,
            owner_seat: seat,
            initial_slot: slot,
            node,
            piece,
            moved: false,
            entered_hq: false,
            captured: false,
            revealed_to: 0,
        })
        .collect();
    game.p.tokens.sort_by_key(|t| t.token_id);
    game.p.hash = game.recompute_hash();
    game
}
#[test]
fn commander_flag_reveal_and_unresolved_battle_are_atomic() {
    let entries = [
        (0, 5, 0, Piece::Bomb),
        (1, 0, 30, Piece::Commander),
        (1, 26, 56, Piece::Flag),
        (1, 1, 31, Piece::Engineer),
        (2, 0, 60, Piece::Engineer),
        (3, 0, 90, Piece::Engineer),
    ];
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.commander_death_reveals_flag = None;
    let mut game = tactical(rules, &entries);
    let before = game.hash();
    assert!(matches!(
        game.apply_move(0, 30),
        Err(RuleError::UnresolvedRule("commander_death_reveals_flag"))
    ));
    assert_eq!(before, game.hash());
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.commander_death_reveals_flag = Some(true);
    let mut game = tactical(rules, &entries);
    let events = game.apply_move(0, 30).unwrap();
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::CommanderDied { seat: 1, .. })));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::FlagRevealed {
            seat: 1,
            node: 56,
            ..
        }
    )));
    assert_eq!(game.piece_at(56).unwrap().revealed_to, 15);
    assert_eq!(game.hash(), game.recompute_hash());
}
#[test]
fn mine_clear_capture_headquarters_and_defeated_removal() {
    let entries = [
        (0, 0, 55, Piece::General),
        (1, 26, 56, Piece::Flag),
        (1, 20, 50, Piece::Mine),
        (1, 1, 31, Piece::Engineer),
        (2, 0, 60, Piece::Engineer),
        (3, 0, 90, Piece::Engineer),
    ];
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.flag_capture_requires_cleared_mines = Some(true);
    assert!(tactical(rules, &entries).apply_move(55, 56).is_err());
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.defeated_pieces_remain = Some(false);
    let mut game = tactical(rules, &entries);
    let events = game.apply_move(55, 56).unwrap();
    assert!(events
        .iter()
        .any(|e| matches!(e, Event::FlagCaptured { seat: 1, .. })));
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Defeated {
            seat: 1,
            reason: DefeatReason::FlagCaptured,
            ..
        }
    )));
    assert!(game
        .tokens()
        .iter()
        .filter(|t| t.owner_seat == 1)
        .all(|t| t.captured));
    assert_eq!(game.piece_at(56).unwrap().class(), MoverClass::Immobile);
    assert_eq!(game.turn(), 2);
}
#[test]
fn no_legal_move_and_surrender_are_explicit_events() {
    let entries = [
        (0, 0, 0, Piece::Engineer),
        (1, 26, 56, Piece::Flag),
        (2, 0, 60, Piece::Engineer),
        (3, 0, 90, Piece::Engineer),
    ];
    let mut game = tactical(RulesConfig::fully_resolved_for_tests(), &entries);
    let events = game.apply_move(0, 1).unwrap();
    assert!(events.iter().any(|e| matches!(
        e,
        Event::Defeated {
            seat: 1,
            reason: DefeatReason::NoLegalMove,
            ..
        }
    )));
    let mut rules = RulesConfig::fully_resolved_for_tests();
    rules.surrender_min_steps = 0;
    let mut game = tactical(rules, &entries);
    let events = game.apply_surrender(0).unwrap();
    assert!(matches!(events[0], Event::Surrender { seat: 0, .. }));
    assert_eq!(game.winner_team(), Some(1));
}
#[test]
fn incorrect_battle_result_and_derived_record_are_rejected_without_mutation() {
    let entries = [
        (0, 0, 0, Piece::Commander),
        (1, 0, 30, Piece::Engineer),
        (1, 1, 31, Piece::Engineer),
        (2, 0, 60, Piece::Engineer),
        (3, 0, 90, Piece::Engineer),
    ];
    let mut game = tactical(RulesConfig::fully_resolved_for_tests(), &entries);
    let mut other = game.clone();
    let mut event = other.apply_move(0, 30).unwrap().remove(0);
    if let Event::Battle { result, .. } = &mut event {
        *result = BattleResult::DefenderWins;
    }
    let before = game.hash();
    assert!(game.apply_event(&event).is_err());
    assert_eq!(game.hash(), before);
    assert!(game
        .apply_event(&Event::FlagCaptured {
            protocol_version: 1,
            seat: 1
        })
        .is_err());
}
