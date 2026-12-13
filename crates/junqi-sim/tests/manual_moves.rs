use junqi_core::{resolve_battle, BattleResult, Board, Piece, RuleError, RulesConfig};
use junqi_sim::{ManualPosition, PlacedPiece};
fn b() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn at(b: &Board, x: i32, y: i32) -> u16 {
    b.nodes.iter().find(|n| n.x == x && n.y == y).unwrap().id
}
fn p(b: &Board, xy: (i32, i32), seat: u8, piece: Piece) -> PlacedPiece {
    PlacedPiece {
        node: at(b, xy.0, xy.1),
        seat,
        piece,
    }
}

#[test]
fn battle_transactions_match_core_and_reject_illegal_moves_atomically() {
    let b = b();
    let r = RulesConfig::provisional_v1();
    for (a, d) in [
        (Piece::General, Piece::Company),
        (Piece::Platoon, Piece::Division),
        (Piece::Bomb, Piece::Division),
    ] {
        let mut pos =
            ManualPosition::new(&b, vec![p(&b, (6, 4), 0, a), p(&b, (6, 5), 1, d)]).unwrap();
        let before = pos.clone();
        assert!(pos.apply(&b, &r, 0, at(&b, 6, 4), at(&b, 15, 7)).is_err());
        assert_eq!(pos, before);
        let result = pos.apply(&b, &r, 0, at(&b, 6, 4), at(&b, 6, 5)).unwrap();
        assert_eq!(result.battle, Some(resolve_battle(a, d, &r)));
        assert_eq!(
            pos.pieces().len(),
            if result.battle == Some(BattleResult::BothDie) {
                0
            } else {
                1
            }
        );
    }
}

#[test]
fn unresolved_commander_or_flag_effects_do_not_commit_half_a_battle() {
    let b = b();
    for defender in [Piece::Commander, Piece::Flag] {
        let mut pos = ManualPosition::new(
            &b,
            vec![p(&b, (6, 4), 0, Piece::Bomb), p(&b, (6, 5), 1, defender)],
        )
        .unwrap();
        let before = pos.clone();
        assert!(matches!(
            pos.apply(&b, &RulesConfig::default(), 0, at(&b, 6, 4), at(&b, 6, 5)),
            Err(RuleError::UnresolvedRule(_))
        ));
        assert_eq!(pos, before);
    }
}

#[test]
fn movement_obeys_arcs_blockers_camps_hq_and_immobile_pieces() {
    let b = b();
    let r = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let legal = |items: Vec<PlacedPiece>, from: (i32, i32), to: (i32, i32)| {
        ManualPosition::new(&b, items)
            .unwrap()
            .legal_moves(&b, &r, 0)
            .unwrap()
            .iter()
            .any(|m| m.from == at(&b, from.0, from.1) && m.to == at(&b, to.0, to.1))
    };
    assert!(legal(
        vec![p(&b, (4, 10), 0, Piece::General)],
        (4, 10),
        (6, 11)
    ));
    assert!(!legal(
        vec![
            p(&b, (4, 10), 0, Piece::General),
            p(&b, (5, 10), 0, Piece::Mine)
        ],
        (4, 10),
        (6, 11)
    ));
    assert!(!legal(
        vec![p(&b, (6, 4), 0, Piece::General)],
        (6, 4),
        (8, 6)
    ));
    assert!(legal(
        vec![p(&b, (6, 4), 0, Piece::Engineer)],
        (6, 4),
        (8, 6)
    ));
    for piece in [Piece::Mine, Piece::Flag] {
        assert!(!legal(vec![p(&b, (6, 4), 0, piece)], (6, 4), (6, 5)));
    }
    let hq = b
        .nodes
        .iter()
        .find(|n| n.kind == junqi_core::NodeKind::Headquarters)
        .unwrap();
    assert!(ManualPosition::new(
        &b,
        vec![PlacedPiece {
            node: hq.id,
            seat: 0,
            piece: Piece::General
        }]
    )
    .unwrap()
    .legal_moves(&b, &r, 0)
    .unwrap()
    .is_empty());
    let camp = b
        .nodes
        .iter()
        .find(|n| n.kind == junqi_core::NodeKind::Camp)
        .unwrap();
    let from = camp.roads[0];
    let pos = ManualPosition::new(
        &b,
        vec![
            PlacedPiece {
                node: from,
                seat: 0,
                piece: Piece::General,
            },
            PlacedPiece {
                node: camp.id,
                seat: 1,
                piece: Piece::Company,
            },
        ],
    )
    .unwrap();
    assert!(!pos
        .legal_moves(&b, &r, 0)
        .unwrap()
        .iter()
        .any(|m| m.to == camp.id));
    for owner in [0, 2] {
        assert!(!legal(
            vec![
                p(&b, (6, 4), 0, Piece::General),
                p(&b, (6, 5), owner, Piece::Company)
            ],
            (6, 4),
            (6, 5)
        ));
    }
}
