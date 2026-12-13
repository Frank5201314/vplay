//! A2/A3 integration: the approved V-Play runtime and the existing manual rules
//! must agree. Fixed fixture answers are never inferred from the new engine.
use junqi_core::{
    movegen::{Move, MoveKind},
    Board, Piece, RuleError, RulesConfig,
};
use junqi_engine::open::AnalysisDomain;
use junqi_info::{
    open::{manual_open_info, open_pieces, ManualObservation},
    InfoState,
};
use junqi_play::{analysis::VisibleDomain, VisualLayout};
use junqi_sim::{ManualPosition, OpenDomain, PlacedPiece};
use serde_json::Value;
use std::collections::BTreeMap;

fn source() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn layout() -> VisualLayout {
    VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap()
}
fn rules() -> RulesConfig {
    RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    }
}
fn context() -> (Board, OpenDomain) {
    let active = layout().runtime_board(&source()).unwrap();
    let domain = OpenDomain::new(active.clone(), rules(), layout().landing_nodes()).unwrap();
    (active, domain)
}
fn visible(board: &Board, pieces: &[PlacedPiece]) -> InfoState {
    manual_open_info(
        0,
        board,
        &pieces
            .iter()
            .map(|p| ManualObservation {
                node: p.node,
                seat: p.seat,
                piece: p.piece,
                moved: false,
                entered_hq: false,
            })
            .collect::<Vec<_>>(),
    )
    .unwrap()
}
fn sorted(mut pieces: Vec<PlacedPiece>) -> Vec<PlacedPiece> {
    pieces.sort_by_key(|p| (p.node, p.seat, p.piece as u8));
    pieces
}

#[test]
fn pressure_reuses_move_generation_and_rewards_a_confirmed_rail_fork() {
    let (board, _) = context();
    let domain = VisibleDomain::new(board.clone(), rules(), layout().landing_nodes()).unwrap();
    let position = |attacker, enemies: [u16; 2]| {
        visible(
            &board,
            &[
                PlacedPiece {
                    node: attacker,
                    seat: 0,
                    piece: Piece::General,
                },
                PlacedPiece {
                    node: enemies[0],
                    seat: 1,
                    piece: Piece::Division,
                },
                PlacedPiece {
                    node: enemies[1],
                    seat: 1,
                    piece: Piece::Brigade,
                },
            ],
        )
    };

    let fork = position(7, [5, 9]);
    let pressure = domain.enhanced_mobility(&fork, 0, 0).unwrap();
    assert_eq!(pressure.movegen_calls, 4);
    assert_eq!(pressure.tactical_pressure, 600 + 450 / 2);
    let opposite = domain.enhanced_mobility(&fork, 1, 0).unwrap();
    assert_eq!(opposite.tactical_pressure, -pressure.tactical_pressure);
    assert_eq!(opposite.center_control, -pressure.center_control);
    let delayed = domain.enhanced_mobility(&fork, 0, 1).unwrap();
    assert!(delayed.tactical_pressure < pressure.tactical_pressure);

    for safe in [position(17, [5, 9]), position(7, [11, 13])] {
        assert_eq!(
            domain
                .enhanced_mobility(&safe, 0, 0)
                .unwrap()
                .tactical_pressure,
            0
        );
    }
    assert_eq!(domain.mobility(&fork, 0).unwrap().tactical_pressure, 0);
}

#[test]
fn all_ten_locked_fixtures_match_existing_manual_legal_actions_and_confirmed_results() {
    let (board, domain) = context();
    let fixture_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/open-analysis");
    let mut checked_contacts = 0;
    let mut blocked_contacts = 0;
    for number in 1..=10 {
        let fixture: Value = serde_json::from_str(
            &std::fs::read_to_string(fixture_dir.join(format!("f{number:02}.json"))).unwrap(),
        )
        .unwrap();
        let pieces: Vec<PlacedPiece> =
            serde_json::from_value(fixture["initial_pieces"].clone()).unwrap();
        let info = visible(&board, &pieces);
        domain.validate_info(&info).unwrap();
        let manual = ManualPosition::new(&board, pieces).unwrap();
        for seat in 0..4 {
            let actions = domain.actions(&info, seat).unwrap();
            let mut canonical = BTreeMap::new();
            for action in manual.legal_moves(&board, &rules(), seat).unwrap() {
                if layout().landing_nodes().contains(&action.to) {
                    canonical.entry((action.from, action.to)).or_insert(action);
                }
            }
            assert_eq!(
                actions.iter().map(|m| m.action).collect::<Vec<_>>(),
                canonical.into_values().collect::<Vec<_>>(),
                "F{number:02} seat {seat}"
            );
            for witnessed in actions {
                assert_eq!(witnessed.path.first(), Some(&witnessed.action.from));
                assert_eq!(witnessed.path.last(), Some(&witnessed.action.to));
                let original = info.clone();
                match domain.advance(&info, seat, &witnessed.action) {
                    Ok(next) => {
                        let mut existing = manual.clone();
                        let effect = existing
                            .apply(
                                &board,
                                &rules(),
                                seat,
                                witnessed.action.from,
                                witnessed.action.to,
                            )
                            .unwrap();
                        assert_eq!(
                            domain
                                .preview_battle(&info, seat, &witnessed.action)
                                .unwrap(),
                            effect.battle
                        );
                        let projected = open_pieces(&next)
                            .unwrap()
                            .into_iter()
                            .map(|p| PlacedPiece {
                                node: p.node,
                                seat: p.seat,
                                piece: p.piece,
                            })
                            .collect();
                        assert_eq!(
                            sorted(projected),
                            sorted(existing.pieces().to_vec()),
                            "F{number:02} seat {seat}: {:?}",
                            witnessed.action
                        );
                        domain.validate_info(&next).unwrap();
                        checked_contacts += 1;
                    }
                    Err(RuleError::UnresolvedRule(_)) => {
                        blocked_contacts += 1;
                    }
                    Err(other) => panic!("F{number:02} unexpectedly failed: {other}"),
                }
                assert_eq!(info, original, "analysis must not mutate its input");
            }
        }
    }
    assert!(
        checked_contacts > 100,
        "actual actions must have been checked"
    );
    // A0 deliberately uses confirmed contacts at its initial tactical positions;
    // unconfirmed contacts are exercised by the separate explicit gate test.
    assert_eq!(
        blocked_contacts, 0,
        "frozen initial fixture contacts are confirmed"
    );
}

#[test]
fn approved_rear_rails_support_arcs_and_nonlanding_helpers_have_real_paths() {
    let (board, domain) = context();
    let id = |x, y| {
        board
            .nodes
            .iter()
            .find(|n| n.x == x && n.y == y)
            .unwrap()
            .id
    };
    for line in [
        [(6, 1), (7, 1), (8, 1), (9, 1), (10, 1)],
        [(6, 15), (7, 15), (8, 15), (9, 15), (10, 15)],
        [(1, 6), (1, 7), (1, 8), (1, 9), (1, 10)],
        [(15, 6), (15, 7), (15, 8), (15, 9), (15, 10)],
    ] {
        let ids: Vec<_> = line.iter().map(|&(x, y)| id(x, y)).collect();
        let info = visible(
            &board,
            &[
                PlacedPiece {
                    node: ids[0],
                    seat: 0,
                    piece: Piece::General,
                },
                PlacedPiece {
                    node: ids[4],
                    seat: 1,
                    piece: Piece::Battalion,
                },
            ],
        );
        let action = domain
            .actions(&info, 0)
            .unwrap()
            .into_iter()
            .find(|m| m.action.to == ids[4])
            .unwrap();
        assert_eq!(action.action.kind, MoveKind::Rail);
        assert_eq!(action.path, ids);
        assert_eq!(
            open_pieces(&domain.advance(&info, 0, &action.action).unwrap())
                .unwrap()
                .len(),
            1
        );
    }
    let info = visible(
        &board,
        &[PlacedPiece {
            node: id(4, 10),
            seat: 0,
            piece: Piece::General,
        }],
    );
    let action = domain
        .actions(&info, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == id(6, 11))
        .unwrap();
    assert_eq!(action.path, [id(4, 10), id(5, 10), id(6, 11)]);
    let info = visible(
        &board,
        &[PlacedPiece {
            node: id(6, 6),
            seat: 0,
            piece: Piece::General,
        }],
    );
    let actions = domain.actions(&info, 0).unwrap();
    assert!(actions
        .iter()
        .all(|m| layout().landing_nodes().contains(&m.action.to)));
    assert_eq!(
        actions
            .iter()
            .find(|m| m.action.to == id(10, 6))
            .unwrap()
            .path,
        (6..=10).map(|x| id(x, 6)).collect::<Vec<_>>()
    );
}

#[test]
fn active_runtime_still_rejects_ordinary_right_angles_and_actual_blockers() {
    let (board, domain) = context();
    let id = |x, y| {
        board
            .nodes
            .iter()
            .find(|n| n.x == x && n.y == y)
            .unwrap()
            .id
    };
    for piece in [Piece::General, Piece::Engineer] {
        let pieces = vec![PlacedPiece {
            node: id(7, 1),
            seat: 0,
            piece,
        }];
        let info = visible(&board, &pieces);
        let allowed = domain
            .actions(&info, 0)
            .unwrap()
            .iter()
            .any(|m| m.action.to == id(6, 3));
        assert_eq!(allowed, piece == Piece::Engineer);
        let mut blocked = pieces;
        blocked.push(PlacedPiece {
            node: id(6, 1),
            seat: 0,
            piece: Piece::Mine,
        });
        blocked.push(PlacedPiece {
            node: id(10, 1),
            seat: 0,
            piece: Piece::Mine,
        });
        assert!(!domain
            .actions(&visible(&board, &blocked), 0)
            .unwrap()
            .iter()
            .any(|m| m.action.to == id(6, 3)));
    }
}

#[test]
fn pending_combat_remains_blocked_even_when_old_manual_experimental_switches_have_values() {
    let (board, _) = context();
    let domain = OpenDomain::new(
        board.clone(),
        RulesConfig {
            allow_multiple_arcs: false,
            ..RulesConfig::provisional_v1()
        },
        layout().landing_nodes(),
    )
    .unwrap();
    let id = |x, y| {
        board
            .nodes
            .iter()
            .find(|n| n.x == x && n.y == y)
            .unwrap()
            .id
    };
    for (attacker, defender, target, field) in [
        (
            Piece::General,
            Piece::General,
            id(10, 1),
            "equal_rank_both_die",
        ),
        (
            Piece::Bomb,
            Piece::Commander,
            id(10, 1),
            "commander_death_reveals_flag",
        ),
        (
            Piece::General,
            Piece::Flag,
            id(7, 0),
            "flag_capture_adjudication",
        ),
    ] {
        let from = if defender == Piece::Flag {
            id(6, 0)
        } else {
            id(6, 1)
        };
        let info = visible(
            &board,
            &[
                PlacedPiece {
                    node: from,
                    seat: 0,
                    piece: attacker,
                },
                PlacedPiece {
                    node: target,
                    seat: 1,
                    piece: defender,
                },
            ],
        );
        let original = info.clone();
        let action: Move = domain
            .actions(&info, 0)
            .unwrap()
            .into_iter()
            .find(|m| m.action.to == target)
            .unwrap()
            .action;
        assert_eq!(
            domain.advance(&info, 0, &action),
            Err(RuleError::UnresolvedRule(field))
        );
        assert_eq!(info, original);
    }
}
