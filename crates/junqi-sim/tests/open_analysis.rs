use junqi_core::{
    movegen::{Move, MoveKind},
    BattleResult, Board, Piece, RuleError, RulesConfig,
};
use junqi_info::{
    open::{manual_open_info, open_pieces, ManualObservation},
    InfoState,
};
use junqi_sim::{ManualPosition, OpenDomain, PlacedPiece};
use std::collections::BTreeSet;

fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn landing() -> BTreeSet<u16> {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../../data/board-layout.json")).unwrap();
    config["positions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["node_id"].as_u64().unwrap() as u16)
        .collect()
}
fn id(x: i32, y: i32) -> u16 {
    board()
        .nodes
        .iter()
        .find(|n| n.x == x && n.y == y)
        .unwrap()
        .id
}
fn info(pieces: &[(u8, Piece, i32, i32)]) -> InfoState {
    let observations: Vec<_> = pieces
        .iter()
        .map(|&(seat, piece, x, y)| ManualObservation {
            node: id(x, y),
            seat,
            piece,
            moved: false,
            entered_hq: false,
        })
        .collect();
    manual_open_info(0, &board(), &observations).unwrap()
}
fn domain() -> OpenDomain {
    OpenDomain::new(board(), RulesConfig::provisional_v1(), landing()).unwrap()
}

#[test]
fn domain_root_rejects_unknown_identities_internal_occupancy_and_defeated_boundaries() {
    let domain = domain();
    let valid = info(&[(0, Piece::General, 6, 6), (1, Piece::Battalion, 10, 6)]);
    domain.validate_info(&valid).unwrap();
    let mut unknown = valid.clone();
    unknown.opponents[0].known = None;
    assert!(domain.validate_info(&unknown).is_err());
    let mut internal = valid.clone();
    internal.own[0].node = id(7, 6);
    assert!(domain.validate_info(&internal).is_err());
    let mut defeated = valid.clone();
    defeated.defeated = 1;
    assert_eq!(
        domain.validate_info(&defeated),
        Err(RuleError::UnresolvedRule("defeated_position_adjudication"))
    );
    let mut synthetic = board();
    synthetic.synthetic = true;
    assert!(OpenDomain::new(synthetic, RulesConfig::default(), landing()).is_err());
    let mut incomplete = landing();
    incomplete.pop_first();
    assert!(OpenDomain::new(board(), RulesConfig::default(), incomplete).is_err());
}

#[test]
fn actions_filter_landings_deduplicate_same_endpoints_and_retain_routing_nodes() {
    let domain = domain();
    let visible = info(&[(0, Piece::General, 4, 10)]);
    let actions = domain.actions(&visible, 0).unwrap();
    let adjacent: Vec<_> = actions
        .iter()
        .filter(|m| m.action.from == id(4, 10) && m.action.to == id(5, 10))
        .collect();
    assert_eq!(adjacent.len(), 1);
    assert_eq!(adjacent[0].action.kind, MoveKind::Road);
    let noncanonical = junqi_core::movegen::Move {
        kind: MoveKind::Rail,
        ..adjacent[0].action
    };
    assert!(domain.advance(&visible, 0, &noncanonical).is_err());
    assert!(domain.advance(&visible, 0, &adjacent[0].action).is_ok());
    assert!(actions.iter().all(|m| landing().contains(&m.action.to)));
    let central = info(&[(0, Piece::General, 6, 6)]);
    let witness = domain
        .actions(&central, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(10, 6))
        .unwrap();
    assert_eq!(witness.path, (6..=10).map(|x| id(x, 6)).collect::<Vec<_>>());
}

#[test]
fn confirmed_capture_preserves_ids_and_matches_the_existing_manual_transition() {
    let domain = domain();
    let before = info(&[(0, Piece::General, 6, 6), (1, Piece::Battalion, 10, 6)]);
    let witness = domain
        .actions(&before, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(10, 6))
        .unwrap();
    assert_eq!(
        domain.preview_battle(&before, 0, &witness.action).unwrap(),
        Some(BattleResult::AttackerWins)
    );
    let after = domain.advance(&before, 0, &witness.action).unwrap();
    assert_eq!(before.own[0].node, id(6, 6));
    assert_eq!(after.own[0].token_id, before.own[0].token_id);
    assert_eq!(after.own[0].node, id(10, 6));
    assert!(after.own[0].moved);
    assert!(!after.own[0].captured);
    assert!(after.opponents[0].captured);
    assert_eq!(after.opponents[0].token_id, before.opponents[0].token_id);
    domain.validate_info(&after).unwrap();
    let mut old = ManualPosition::new(
        &board(),
        vec![
            PlacedPiece {
                node: id(6, 6),
                seat: 0,
                piece: Piece::General,
            },
            PlacedPiece {
                node: id(10, 6),
                seat: 1,
                piece: Piece::Battalion,
            },
        ],
    )
    .unwrap();
    old.apply(
        &board(),
        &RulesConfig::provisional_v1(),
        0,
        id(6, 6),
        id(10, 6),
    )
    .unwrap();
    let projected: Vec<_> = open_pieces(&after)
        .unwrap()
        .into_iter()
        .map(|p| PlacedPiece {
            node: p.node,
            seat: p.seat,
            piece: p.piece,
        })
        .collect();
    assert_eq!(projected, old.pieces());
}

#[test]
fn prepared_previews_match_individual_contacts_and_keep_rule_errors() {
    let domain = domain();
    let info = info(&[
        (0, Piece::General, 6, 6),
        (1, Piece::Battalion, 10, 6),
        (1, Piece::General, 6, 10),
    ]);
    let (actions, previews) = domain.actions_with_previews(&info, 0).unwrap();
    assert_eq!(actions, domain.actions(&info, 0).unwrap());
    let mut quiet = false;
    let mut profitable = false;
    let mut blocked = false;
    for witnessed in actions {
        let action = witnessed.action;
        let prepared = previews.contact(0, &action);
        assert_eq!(prepared, domain.preview_contact(&info, 0, &action));
        assert_eq!(
            previews.advance(0, &action),
            domain.advance(&info, 0, &action)
        );
        assert!(previews.advance(1, &action).is_err());
        match prepared {
            Ok(None) => quiet = true,
            Ok(Some(c)) => profitable |= c.result == BattleResult::AttackerWins,
            Err(RuleError::UnresolvedRule("equal_rank_both_die")) => blocked = true,
            other => panic!("unexpected contact preview: {other:?}"),
        }
    }
    assert!(quiet && profitable && blocked);
    let fake = Move {
        from: id(6, 6),
        to: id(6, 6),
        kind: MoveKind::Road,
    };
    assert!(previews.advance(0, &fake).is_err());
}

#[test]
fn temporary_boolean_values_do_not_authorize_unconfirmed_contact_effects() {
    let domain = domain();
    for (attacker, defender, expected) in [
        (Piece::General, Piece::General, "equal_rank_both_die"),
        (
            Piece::Commander,
            Piece::Bomb,
            "commander_death_reveals_flag",
        ),
        (
            Piece::Bomb,
            Piece::Commander,
            "commander_death_reveals_flag",
        ),
    ] {
        let visible = info(&[(0, attacker, 6, 6), (1, defender, 10, 6)]);
        let action = domain
            .actions(&visible, 0)
            .unwrap()
            .into_iter()
            .find(|m| m.action.to == id(10, 6))
            .unwrap();
        assert_eq!(
            domain.advance(&visible, 0, &action.action),
            Err(RuleError::UnresolvedRule(expected))
        );
        assert!(!visible.own[0].captured);
    }
    let flag = info(&[(0, Piece::General, 6, 0), (1, Piece::Flag, 7, 0)]);
    let action = domain
        .actions(&flag, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(7, 0))
        .unwrap();
    assert_eq!(
        domain.advance(&flag, 0, &action.action),
        Err(RuleError::UnresolvedRule("flag_capture_adjudication"))
    );
}

#[test]
fn confirmed_bombs_and_mine_contacts_use_the_original_combat_table() {
    let domain = domain();
    for (attacker, defender, expected) in [
        (Piece::Engineer, Piece::Mine, BattleResult::AttackerWins),
        (Piece::General, Piece::Mine, BattleResult::DefenderWins),
        (Piece::Bomb, Piece::Bomb, BattleResult::BothDie),
        (Piece::Bomb, Piece::General, BattleResult::BothDie),
    ] {
        let visible = info(&[(0, attacker, 6, 6), (1, defender, 10, 6)]);
        let action = domain
            .actions(&visible, 0)
            .unwrap()
            .into_iter()
            .find(|m| m.action.to == id(10, 6))
            .unwrap();
        assert_eq!(
            domain.preview_battle(&visible, 0, &action.action).unwrap(),
            Some(expected)
        );
        let after = domain.advance(&visible, 0, &action.action).unwrap();
        assert_eq!(
            after.own[0].captured,
            expected != BattleResult::AttackerWins
        );
        assert_eq!(
            after.opponents[0].captured,
            expected != BattleResult::DefenderWins
        );
    }
}

#[test]
fn headquarters_stays_immobile_and_forged_moves_do_not_modify_the_input() {
    let domain = domain();
    let visible = info(&[(0, Piece::General, 6, 0)]);
    let before = visible.clone();
    let action = domain
        .actions(&visible, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(7, 0))
        .unwrap();
    let after = domain.advance(&visible, 0, &action.action).unwrap();
    assert!(after.own[0].entered_hq);
    assert!(domain.actions(&after, 0).unwrap().is_empty());
    let fake = junqi_core::movegen::Move {
        from: id(6, 0),
        to: id(10, 6),
        kind: MoveKind::Rail,
    };
    assert!(domain.advance(&visible, 0, &fake).is_err());
    assert_eq!(visible, before);
}

#[test]
fn mobility_counts_actual_four_generations_and_empty_targets_without_headquarters() {
    let domain = domain();
    let visible = info(&[
        (0, Piece::General, 6, 0),
        (1, Piece::Engineer, 10, 6),
        (2, Piece::Battalion, 6, 6),
        (3, Piece::Company, 8, 8),
    ]);
    let mobility = domain.mobility(&visible).unwrap();
    assert_eq!(mobility.movegen_calls, 4);
    let occupied: BTreeSet<_> = open_pieces(&visible)
        .unwrap()
        .iter()
        .map(|p| p.node)
        .collect();
    for seat in 0..4 {
        for target in mobility.rail_empty[seat]
            .iter()
            .chain(&mobility.common_empty[seat])
        {
            assert!(landing().contains(target));
            assert!(!occupied.contains(target));
        }
        assert!(mobility.common_empty[seat].iter().all(|node| {
            board().node(*node).unwrap().kind != junqi_core::NodeKind::Headquarters
        }));
    }
    assert!(!mobility.common_empty[0].contains(&id(7, 0)));
}

#[test]
fn explicit_local_contact_choices_allow_ties_and_known_commander_effects() {
    let rules = RulesConfig {
        equal_rank_both_die: false,
        commander_death_reveals_flag: None,
        ..RulesConfig::provisional_v1()
    };
    let domain = OpenDomain::new(board(), rules.clone(), landing())
        .unwrap()
        .using_configured_contacts();
    let tied = info(&[(0, Piece::General, 6, 6), (1, Piece::General, 10, 6)]);
    let action = domain
        .actions(&tied, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(10, 6))
        .unwrap()
        .action;
    let after = domain.advance(&tied, 0, &action).unwrap();
    assert!(after.own[0].captured);
    assert!(!after.opponents[0].captured);

    let commanders = info(&[(0, Piece::Commander, 6, 6), (1, Piece::Bomb, 10, 6)]);
    assert_eq!(
        domain.advance(&commanders, 0, &action),
        Err(RuleError::UnresolvedRule("commander_death_reveals_flag"))
    );
    let revealed_choice = OpenDomain::new(
        board(),
        RulesConfig {
            commander_death_reveals_flag: Some(true),
            ..rules
        },
        landing(),
    )
    .unwrap()
    .using_configured_contacts();
    assert_eq!(
        revealed_choice
            .preview_battle(&commanders, 0, &action)
            .unwrap(),
        Some(BattleResult::BothDie)
    );

    let flag = info(&[(0, Piece::General, 6, 0), (1, Piece::Flag, 7, 0)]);
    let action = revealed_choice
        .actions(&flag, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(7, 0))
        .unwrap()
        .action;
    assert_eq!(
        revealed_choice.advance(&flag, 0, &action),
        Err(RuleError::UnresolvedRule("flag_capture_adjudication"))
    );
}

#[test]
fn standard_flag_capture_clears_the_owners_pieces_even_with_mines_left() {
    let domain = domain().using_standard_rules();
    let before = info(&[
        (0, Piece::General, 6, 0),
        (1, Piece::Flag, 7, 0),
        (1, Piece::Mine, 8, 0),
        (2, Piece::Regiment, 6, 6),
        (3, Piece::Battalion, 10, 6),
    ]);
    let action = domain
        .actions(&before, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(7, 0))
        .unwrap()
        .action;
    let after = domain.advance(&before, 0, &action).unwrap();
    assert_eq!(after.defeated, 0b0010);
    assert_eq!(after.own[0].node, id(7, 0));
    assert!(open_pieces(&after).unwrap().iter().all(|p| p.seat != 1));
    assert!(domain.actions(&after, 1).unwrap().is_empty());
    domain.validate_info(&after).unwrap();

    let mut next_turn = after;
    assert_eq!(
        domain.normalize_standard_turn(&mut next_turn, 1).unwrap(),
        Some(2)
    );
}

#[test]
fn standard_turn_eliminates_immobile_seats_and_stops_at_the_team_win() {
    let domain = domain().using_standard_rules();
    let mut position = info(&[
        (0, Piece::General, 6, 6),
        (1, Piece::Flag, 7, 0),
        (1, Piece::Mine, 8, 0),
        (2, Piece::Engineer, 4, 10),
        (3, Piece::Mine, 10, 6),
    ]);
    assert!(domain.actions(&position, 1).unwrap().is_empty());
    assert_eq!(
        domain.normalize_standard_turn(&mut position, 1).unwrap(),
        Some(2)
    );
    assert_eq!(position.defeated, 0b0010);
    assert!(open_pieces(&position).unwrap().iter().all(|p| p.seat != 1));
    assert_eq!(
        domain.normalize_standard_turn(&mut position, 3).unwrap(),
        None
    );
    assert_eq!(position.defeated, 0b1010);
    assert!(open_pieces(&position)
        .unwrap()
        .iter()
        .all(|p| p.seat % 2 == 0));
}

#[test]
fn standard_rank_and_commander_effects_use_the_finalized_contact_table() {
    let domain = domain().using_standard_rules();
    for attacker in [Piece::General, Piece::Commander] {
        let position = info(&[
            (0, attacker, 6, 6),
            (1, attacker, 10, 6),
            (1, Piece::Flag, 7, 0),
        ]);
        let (actions, prepared) = domain.actions_with_previews(&position, 0).unwrap();
        let witnessed = actions.iter().find(|m| m.action.to == id(10, 6)).unwrap();
        let contact = prepared.contact(0, &witnessed.action).unwrap().unwrap();
        assert_eq!(contact.result, BattleResult::BothDie);
        let after = prepared.advance(0, &witnessed.action).unwrap();
        assert_eq!(
            after,
            domain.advance(&position, 0, &witnessed.action).unwrap()
        );
        let survivors = open_pieces(&after).unwrap();
        assert_eq!(survivors.len(), 1);
        assert_eq!(survivors[0].piece, Piece::Flag);
        assert_eq!(after.defeated, 0);
    }
}

#[test]
fn standard_turn_keeps_a_seat_with_only_rail_landings() {
    let domain = domain().using_standard_rules();
    let mut position = info(&[
        (0, Piece::General, 6, 6),
        (0, Piece::Mine, 6, 5),
        (0, Piece::Mine, 5, 6),
        (1, Piece::Battalion, 10, 6),
    ]);
    let legal = domain.actions(&position, 0).unwrap();
    assert!(!legal.is_empty());
    assert!(legal
        .iter()
        .all(|move_| move_.action.kind == MoveKind::Rail));
    assert_eq!(
        domain.normalize_standard_turn(&mut position, 0).unwrap(),
        Some(0)
    );
    assert_eq!(position.defeated, 0);
}
