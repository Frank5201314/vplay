use junqi_core::{Board, Piece, RulesConfig};
use junqi_play::VisualLayout;
use junqi_sim::{PlacedPiece, PlaySession};
fn source() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn layout() -> VisualLayout {
    VisualLayout::from_json(include_str!(
        "../../../tests/fixtures/vplay-central-only-layout.json"
    ))
    .unwrap()
}
fn id(b: &Board, x: i32, y: i32) -> u16 {
    b.nodes.iter().find(|n| n.x == x && n.y == y).unwrap().id
}
fn session(pieces: Vec<PlacedPiece>) -> PlaySession {
    let b = source();
    let l = layout();
    let runtime = l.runtime_board(&b).unwrap();
    PlaySession::with_policy(
        b,
        runtime,
        RulesConfig::provisional_v1(),
        pieces,
        l.landing_nodes(),
        "vplay-0.1.1-129-v1".into(),
    )
    .unwrap()
}
#[test]
fn authorized_profile_keeps_every_id_but_removes_eight_rails_and_internal_roads() {
    let b = source();
    let l = layout();
    let runtime = l.runtime_board(&b).unwrap();
    assert_eq!(b.nodes.len(), 145);
    assert_eq!(runtime.nodes.len(), 145);
    assert_eq!(b.nodes.iter().map(|n| n.rails.len()).sum::<usize>(), 208);
    assert_eq!(
        runtime.nodes.iter().map(|n| n.rails.len()).sum::<usize>(),
        192
    );
    assert_eq!(l.landing_nodes().len(), 129);
    for n in &l.internal_nodes {
        let r = runtime.node(n.node_id).unwrap();
        assert!(r.roads.is_empty());
        assert_eq!(
            r.rails.len(),
            if n.proposed_role == "rail_path_support_candidate" {
                2
            } else {
                0
            }
        );
    }
    for [a, b] in l.proposed_disabled_rail_edges {
        assert!(!runtime.node(a).unwrap().rails.iter().any(|e| e.to == b));
    }
}
#[test]
fn path_points_cannot_be_placed_or_stopped_on_and_legitimate_rail_crosses_them() {
    let b = source();
    let from = id(&b, 6, 6);
    let to = id(&b, 10, 6);
    let mut s = session(vec![PlacedPiece {
        node: from,
        seat: 0,
        piece: Piece::General,
    }]);
    assert!(s
        .legal_moves(0)
        .unwrap()
        .iter()
        .any(|m| m.from == from && m.to == to));
    assert!(s.play(0, from, id(&b, 7, 6)).is_err());
    assert_eq!(s.cursor(), 0);
    s.play(0, from, to).unwrap();
    assert_eq!(s.position().pieces()[0].node, to);
    let l = layout();
    assert!(PlaySession::with_policy(
        b.clone(),
        l.runtime_board(&b).unwrap(),
        RulesConfig::default(),
        vec![PlacedPiece {
            node: id(&b, 7, 6),
            seat: 0,
            piece: Piece::General
        }],
        l.landing_nodes(),
        "vplay-0.1.1-129-v1".into()
    )
    .is_err());
}
#[test]
fn ordinary_cannot_turn_but_engineer_can_and_both_respect_blockers() {
    let b = source();
    let from = id(&b, 6, 4);
    let to = id(&b, 8, 6);
    let can = |piece, block| {
        let mut pieces = vec![PlacedPiece {
            node: from,
            seat: 0,
            piece,
        }];
        if block {
            pieces.extend([
                PlacedPiece {
                    node: id(&b, 6, 5),
                    seat: 0,
                    piece: Piece::Mine,
                },
                PlacedPiece {
                    node: id(&b, 6, 3),
                    seat: 0,
                    piece: Piece::Mine,
                },
            ]);
        }
        session(pieces)
            .legal_moves(0)
            .unwrap()
            .iter()
            .any(|m| m.from == from && m.to == to)
    };
    assert!(!can(Piece::General, false));
    assert!(can(Piece::Engineer, false));
    assert!(!can(Piece::Engineer, true));
    let from = id(&b, 4, 10);
    let to = id(&b, 6, 11);
    let s = session(vec![PlacedPiece {
        node: from,
        seat: 0,
        piece: Piece::General,
    }]);
    assert!(s
        .legal_moves(0)
        .unwrap()
        .iter()
        .any(|m| m.from == from && m.to == to));
}

#[test]
fn compatible_v1_saves_upgrade_explicitly_but_hidden_nodes_or_required_disabled_routes_fail() {
    let b = source();
    let l = layout();
    let load = |json: &str| {
        PlaySession::load_with_policy(
            b.clone(),
            l.runtime_board(&b).unwrap(),
            l.landing_nodes(),
            "vplay-0.1.1-129-v1".into(),
            json,
        )
    };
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
    old.seek(0).unwrap();
    let mut loaded = load(&old.save_json().unwrap()).unwrap();
    loaded.seek(1).unwrap();
    assert_eq!(loaded.position().pieces()[0].node, id(&b, 6, 0));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&loaded.save_json().unwrap()).unwrap()
            ["schema_version"],
        2
    );
    let hidden = PlaySession::new(
        b.clone(),
        RulesConfig::default(),
        vec![PlacedPiece {
            node: id(&b, 7, 6),
            seat: 0,
            piece: Piece::General,
        }],
    )
    .unwrap();
    assert!(load(&hidden.save_json().unwrap()).is_err());
    let mut blocked = PlaySession::new(
        b.clone(),
        RulesConfig::provisional_v1(),
        vec![
            PlacedPiece {
                node: id(&b, 7, 5),
                seat: 0,
                piece: Piece::Engineer,
            },
            PlacedPiece {
                node: id(&b, 6, 5),
                seat: 0,
                piece: Piece::Mine,
            },
            PlacedPiece {
                node: id(&b, 8, 5),
                seat: 0,
                piece: Piece::Mine,
            },
        ],
    )
    .unwrap();
    blocked.play(0, id(&b, 7, 5), id(&b, 8, 6)).unwrap();
    assert!(load(&blocked.save_json().unwrap()).is_err());
}
