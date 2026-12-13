use junqi_core::{movegen::MoveKind, Board, Piece, RulesConfig};
use junqi_play::{Drawing, VisualLayout};
use junqi_sim::{PlacedPiece, PlaySession};
use std::collections::BTreeSet;
fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn layout() -> VisualLayout {
    VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap()
}
fn pair(a: u16, b: u16) -> (u16, u16) {
    (a.min(b), a.max(b))
}
fn rail_set(b: &Board) -> BTreeSet<(u16, u16)> {
    b.nodes
        .iter()
        .flat_map(|n| n.rails.iter().map(|e| pair(n.id, e.to)))
        .collect()
}
fn road_set(b: &Board) -> BTreeSet<(u16, u16)> {
    b.nodes
        .iter()
        .flat_map(|n| n.roads.iter().map(|to| pair(n.id, *to)))
        .collect()
}
fn id(b: &Board, x: i32, y: i32) -> u16 {
    b.nodes.iter().find(|n| n.x == x && n.y == y).unwrap().id
}
fn session(pieces: Vec<PlacedPiece>) -> PlaySession {
    let b = board();
    let l = layout();
    PlaySession::with_policy(
        b.clone(),
        l.runtime_board(&b).unwrap(),
        RulesConfig::provisional_v1(),
        pieces,
        l.landing_nodes(),
        "vplay-0.1.1-129-v1".into(),
    )
    .unwrap()
}
#[test]
fn all_24_approved_connections_have_exact_attributes_and_all_roads_are_preserved() {
    let source = board();
    let l = layout();
    let active = l.runtime_board(&source).unwrap();
    let central = VisualLayout::from_json(include_str!(
        "../../../tests/fixtures/vplay-central-only-layout.json"
    ))
    .unwrap()
    .runtime_board(&source)
    .unwrap();
    assert_eq!(road_set(&active), road_set(&central));
    let removed = [
        [0, 5],
        [4, 9],
        [140, 135],
        [144, 139],
        [30, 31],
        [98, 99],
        [46, 45],
        [114, 113],
    ];
    let lines = [
        [5, 6, 7, 8, 9],
        [135, 136, 137, 138, 139],
        [31, 48, 65, 82, 99],
        [45, 62, 79, 96, 113],
    ];
    let additions: BTreeSet<_> = lines
        .iter()
        .flat_map(|line| line.windows(2).map(|w| pair(w[0], w[1])))
        .collect();
    let old = rail_set(&central);
    let new = rail_set(&active);
    assert_eq!(
        old.difference(&new).copied().collect::<BTreeSet<_>>(),
        removed.iter().map(|[a, b]| pair(*a, *b)).collect()
    );
    assert_eq!(
        new.difference(&old).copied().collect::<BTreeSet<_>>(),
        additions
    );
    for [a, b] in removed {
        for (from, to) in [(a, b), (b, a)] {
            assert!(active.node(from).unwrap().roads.contains(&to));
            assert!(!active.node(from).unwrap().rails.iter().any(|e| e.to == to));
            let s = session(vec![PlacedPiece {
                node: from,
                seat: 0,
                piece: Piece::General,
            }]);
            let moves = s.legal_moves(0).unwrap();
            assert!(moves
                .iter()
                .any(|m| m.from == from && m.to == to && m.kind == MoveKind::Road));
            assert!(!moves
                .iter()
                .any(|m| m.from == from && m.to == to && m.kind == MoveKind::Rail));
        }
    }
    for (a, b) in additions {
        for (from, to) in [(a, b), (b, a)] {
            assert!(source.node(from).unwrap().roads.contains(&to));
            assert!(active.node(from).unwrap().roads.contains(&to));
            assert!(active
                .node(from)
                .unwrap()
                .rails
                .iter()
                .any(|e| e.to == to && !e.arc));
            let s = session(vec![PlacedPiece {
                node: from,
                seat: 0,
                piece: Piece::General,
            }]);
            let moves = s.legal_moves(0).unwrap();
            for kind in [MoveKind::Road, MoveKind::Rail] {
                assert!(moves
                    .iter()
                    .any(|m| m.from == from && m.to == to && m.kind == kind));
            }
        }
    }
}
#[test]
fn rear_closures_allow_straight_travel_but_only_engineers_turn_and_no_piece_passes_blockers() {
    let b = board();
    for (start, target, left, right) in [
        ((7, 1), (6, 3), (6, 1), (10, 1)),
        ((7, 15), (6, 13), (6, 15), (10, 15)),
        ((1, 7), (3, 6), (1, 6), (1, 10)),
        ((15, 7), (13, 6), (15, 6), (15, 10)),
    ] {
        let can = |piece, blocked| {
            let mut pieces = vec![PlacedPiece {
                node: id(&b, start.0, start.1),
                seat: 0,
                piece,
            }];
            if blocked {
                for p in [left, right] {
                    pieces.push(PlacedPiece {
                        node: id(&b, p.0, p.1),
                        seat: 0,
                        piece: Piece::Mine,
                    });
                }
            }
            session(pieces)
                .legal_moves(0)
                .unwrap()
                .iter()
                .any(|m| m.to == id(&b, target.0, target.1))
        };
        assert!(!can(Piece::General, false));
        assert!(can(Piece::Engineer, false));
        assert!(!can(Piece::Engineer, true));
        for piece in [Piece::General, Piece::Engineer] {
            let s = session(vec![PlacedPiece {
                node: id(&b, left.0, left.1),
                seat: 0,
                piece,
            }]);
            assert!(s
                .legal_moves(0)
                .unwrap()
                .iter()
                .any(|m| m.to == id(&b, right.0, right.1) && m.kind == MoveKind::Rail));
        }
    }
}
#[test]
fn active_drawing_covers_exactly_all_104_runtime_rail_segments() {
    let b = board();
    let l = layout();
    let active = l.runtime_board(&b).unwrap();
    let draw = Drawing::build(&b, &l).unwrap();
    let covered: Vec<_> = draw
        .rails
        .iter()
        .flat_map(|e| e.source_edges.iter().map(|[a, b]| pair(*a, *b)))
        .collect();
    assert_eq!(covered.len(), 104);
    assert_eq!(
        covered.iter().copied().collect::<BTreeSet<_>>(),
        rail_set(&active)
    );
    assert_eq!(draw.rails.iter().filter(|e| e.arc).count(), 4);
    assert_eq!(l.positions.len(), 129);
}

#[test]
fn ordinary_rear_rail_travel_is_stopped_by_a_middle_piece_in_each_army() {
    for line in [
        [5, 6, 7, 8, 9],
        [135, 136, 137, 138, 139],
        [31, 48, 65, 82, 99],
        [45, 62, 79, 96, 113],
    ] {
        let s = session(vec![
            PlacedPiece {
                node: line[0],
                seat: 0,
                piece: Piece::General,
            },
            PlacedPiece {
                node: line[2],
                seat: 0,
                piece: Piece::Mine,
            },
        ]);
        assert!(!s
            .legal_moves(0)
            .unwrap()
            .iter()
            .any(|m| m.from == line[0] && m.to == line[4]));
    }
}
#[test]
fn v1_save_that_used_wrong_back_row_rail_is_rejected_but_compatible_v1_still_loads() {
    let b = board();
    let l = layout();
    let mut old = PlaySession::new(
        b.clone(),
        RulesConfig::provisional_v1(),
        vec![PlacedPiece {
            node: id(&b, 6, 4),
            seat: 0,
            piece: Piece::General,
        }],
    )
    .unwrap();
    old.play(0, id(&b, 6, 4), id(&b, 6, 0)).unwrap();
    let load = |text: &str| {
        PlaySession::load_with_policy(
            b.clone(),
            l.runtime_board(&b).unwrap(),
            l.landing_nodes(),
            "vplay-0.1.1-129-v1".into(),
            text,
        )
    };
    assert!(load(&old.save_json().unwrap()).is_err());
    old.reset();
    old.play(0, id(&b, 6, 4), id(&b, 6, 1)).unwrap();
    assert!(load(&old.save_json().unwrap()).is_ok());
}
