use junqi_core::{
    movegen::{generate_moves, MoverClass, Occupant},
    Board, RulesConfig,
};
use std::collections::BTreeMap;
#[test]
fn reported_145_and_legacy_129_profiles_both_validate() {
    let board = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    board.validate_for_play().unwrap();
    assert!(!board.synthetic);
    assert_eq!(board.nodes.len(), 145);
    assert_eq!(board.nodes.iter().filter(|n| n.seat.is_none()).count(), 25);
    assert_eq!(
        board.nodes.iter().map(|n| n.rails.len()).sum::<usize>(),
        208
    );
    assert!(board.nodes.iter().all(|n| n.rail_turns.is_some()));
    Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_board_valid.json"
    ))
    .unwrap();
    let mut bad = board.clone();
    bad.nodes.pop();
    assert!(bad.validate_standard().is_err());
    let mut bad = board.clone();
    bad.schema_version = 1;
    assert!(bad.validate_standard().is_err());
}

#[test]
fn explicit_arcs_allow_ordinary_travel_without_free_right_angle_turns() {
    let board = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let id = |x, y| {
        board
            .nodes
            .iter()
            .find(|n| n.x == x && n.y == y)
            .unwrap()
            .id
    };
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let ordinary = |seat| Occupant {
        seat,
        class: MoverClass::Ordinary,
        defeated: false,
    };
    for (a, b) in [
        ((4, 6), (6, 4)),
        ((10, 4), (12, 6)),
        ((4, 10), (6, 12)),
        ((10, 12), (12, 10)),
    ] {
        for (source, target) in [(a, b), (b, a)] {
            let from = id(source.0, source.1);
            let to = id(target.0, target.1);
            let occupancy = BTreeMap::from([(from, ordinary(0)), (to, ordinary(1))]);
            assert!(generate_moves(&board, &rules, &occupancy, 0)
                .unwrap()
                .iter()
                .any(|m| m.from == from && m.to == to));
        }
    }
    let from = id(6, 4);
    let to = id(8, 6);
    let mut occupancy = BTreeMap::from([(from, ordinary(0))]);
    assert!(!generate_moves(&board, &rules, &occupancy, 0)
        .unwrap()
        .iter()
        .any(|m| m.to == to));
    occupancy.get_mut(&from).unwrap().class = MoverClass::Engineer;
    assert!(generate_moves(&board, &rules, &occupancy, 0)
        .unwrap()
        .iter()
        .any(|m| m.to == to));
    let from = id(4, 10);
    let to = id(6, 11);
    let mut occupancy = BTreeMap::from([
        (from, ordinary(2)),
        (id(6, 10), ordinary(2)),
        (id(5, 9), ordinary(2)),
        (id(3, 10), ordinary(2)),
        (to, ordinary(3)),
    ]);
    assert!(generate_moves(&board, &rules, &occupancy, 2)
        .unwrap()
        .iter()
        .any(|m| m.from == from && m.to == to));
    occupancy.insert(id(5, 10), ordinary(2));
    assert!(!generate_moves(&board, &rules, &occupancy, 2)
        .unwrap()
        .iter()
        .any(|m| m.from == from && m.to == to));
    occupancy.remove(&id(5, 10));
    occupancy.insert(to, ordinary(2));
    assert!(!generate_moves(&board, &rules, &occupancy, 2)
        .unwrap()
        .iter()
        .any(|m| m.from == from && m.to == to));
}
#[test]
fn single_arc_limit_uses_metadata_and_engineers_ignore_it() {
    let mut board: Board = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap();
    for node in &mut board.nodes {
        node.rail_turns = Some(Vec::new());
    }
    board.nodes[1].rail_turns = Some(vec![[0, 2], [2, 0]]);
    board.nodes[2].rail_turns = Some(vec![[1, 5], [5, 1]]);
    board.validate_structure().unwrap();
    let mut occupancy = BTreeMap::from([(
        0,
        Occupant {
            seat: 0,
            class: MoverClass::Ordinary,
            defeated: false,
        },
    )]);
    let mut rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let moves = generate_moves(&board, &rules, &occupancy, 0).unwrap();
    assert!(moves.iter().any(|m| m.to == 2));
    assert!(!moves.iter().any(|m| m.to == 5));
    rules.allow_multiple_arcs = true;
    assert!(generate_moves(&board, &rules, &occupancy, 0)
        .unwrap()
        .iter()
        .any(|m| m.to == 5));
    rules.arc_continues_straight = false;
    assert_eq!(
        generate_moves(&board, &rules, &occupancy, 0),
        Err(junqi_core::RuleError::Unsupported("arc_continues_straight"))
    );
    rules.arc_continues_straight = true;
    rules.allow_multiple_arcs = false;
    occupancy.get_mut(&0).unwrap().class = MoverClass::Engineer;
    assert!(generate_moves(&board, &rules, &occupancy, 0)
        .unwrap()
        .iter()
        .any(|m| m.to == 5));
}
#[test]
fn unknown_turn_classification_and_invalid_turn_pairs_are_rejected() {
    let mut board: Board = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap();
    let occupancy = BTreeMap::from([(
        0,
        Occupant {
            seat: 0,
            class: MoverClass::Ordinary,
            defeated: false,
        },
    )]);
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    assert!(generate_moves(&board, &rules, &occupancy, 0).is_err());
    board.nodes[1].rail_turns = Some(vec![[0, 4]]);
    assert!(board.validate_structure().is_err());
}
