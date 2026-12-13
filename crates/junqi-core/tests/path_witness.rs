use junqi_core::{
    movegen::{
        generate_moves, generate_moves_with_paths, Move, MoveGenerator, MoveKind, MoverClass,
        Occupant,
    },
    Board, RuleError, RulesConfig,
};
use std::collections::BTreeMap;

fn small_board() -> Board {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap()
}
fn occupant(seat: u8, class: MoverClass) -> Occupant {
    Occupant {
        seat,
        class,
        defeated: false,
    }
}

#[test]
fn road_and_rail_paths_retain_every_verified_intermediate_node() {
    let board = small_board();
    let rules = RulesConfig::default();
    let occupancy = BTreeMap::from([(0, occupant(0, MoverClass::Ordinary))]);
    let witnessed = generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap();
    let path = |to, kind| {
        witnessed
            .iter()
            .find(|m| m.action == Move { from: 0, to, kind })
            .unwrap()
            .path
            .clone()
    };
    assert_eq!(path(3, MoveKind::Road), [0, 3]);
    assert_eq!(path(5, MoveKind::Rail), [0, 1, 2, 5]);
    for item in &witnessed {
        assert_eq!(item.path.first(), Some(&item.action.from));
        assert_eq!(item.path.last(), Some(&item.action.to));
        assert!(item.path.len() >= 2);
    }
}

#[test]
fn engineers_turn_but_attack_endpoints_do_not_become_pass_through_nodes() {
    let board = small_board();
    let rules = RulesConfig::default();
    let mut occupancy = BTreeMap::from([
        (0, occupant(0, MoverClass::Ordinary)),
        (4, occupant(1, MoverClass::Ordinary)),
    ]);
    assert!(!generate_moves_with_paths(&board, &rules, &occupancy, 0)
        .unwrap()
        .iter()
        .any(|m| m.action.to == 4));
    occupancy.get_mut(&0).unwrap().class = MoverClass::Engineer;
    let turn = generate_moves_with_paths(&board, &rules, &occupancy, 0)
        .unwrap()
        .into_iter()
        .find(|m| m.action.to == 4 && m.action.kind == MoveKind::Rail)
        .unwrap();
    assert_eq!(turn.path, [0, 1, 4]);
    occupancy.insert(1, occupant(1, MoverClass::Ordinary));
    let stopped = generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap();
    assert!(stopped.iter().any(|m| m.path == [0, 1]));
    assert!(!stopped.iter().any(|m| m.action.to == 2 || m.action.to == 4));
}

#[test]
fn legacy_and_witnessed_generation_have_identical_actions_for_classes_and_blockers() {
    let board = small_board();
    let rules = RulesConfig::default();
    for class in [
        MoverClass::Ordinary,
        MoverClass::Engineer,
        MoverClass::Immobile,
    ] {
        for blocker in [None, Some(0), Some(1), Some(2)] {
            let mut occupancy = BTreeMap::from([(0, occupant(0, class))]);
            if let Some(seat) = blocker {
                occupancy.insert(1, occupant(seat, MoverClass::Ordinary));
            }
            let witnessed = generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap();
            assert_eq!(
                generate_moves(&board, &rules, &occupancy, 0).unwrap(),
                witnessed.iter().map(|m| m.action).collect::<Vec<_>>()
            );
            assert_eq!(
                generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap(),
                witnessed
            );
        }
    }
}

#[test]
fn reused_lookup_keeps_paths_for_noncontiguous_nonordered_node_ids() {
    let dense = small_board();
    let mut sparse = dense.clone();
    let node_id = |old| old * 11 + 200;
    for node in &mut sparse.nodes {
        node.id = node_id(node.id);
        for to in &mut node.roads {
            *to = node_id(*to);
        }
        for edge in &mut node.rails {
            edge.to = node_id(edge.to);
        }
        for [from, to] in &mut node.rail_through {
            *from = node_id(*from);
            *to = node_id(*to);
        }
    }
    sparse.nodes.reverse();
    let sparse = MoveGenerator::new(&sparse);
    let rules = RulesConfig::default();
    for class in [MoverClass::Ordinary, MoverClass::Engineer] {
        let occupancy = BTreeMap::from([(0, occupant(0, class))]);
        let expected = generate_moves_with_paths(&dense, &rules, &occupancy, 0)
            .unwrap()
            .into_iter()
            .map(|mut move_| {
                move_.action.from = node_id(move_.action.from);
                move_.action.to = node_id(move_.action.to);
                move_.path = move_.path.into_iter().map(node_id).collect();
                move_
            })
            .collect::<Vec<_>>();
        let remapped = BTreeMap::from([(node_id(0), occupant(0, class))]);
        assert_eq!(
            sparse
                .generate_moves_with_paths(&rules, &remapped, 0)
                .unwrap(),
            expected,
        );
        assert_eq!(
            sparse.generate_moves(&rules, &remapped, 0).unwrap(),
            expected.iter().map(|m| m.action).collect::<Vec<_>>(),
        );
    }
}

#[test]
fn original_reported_graph_witnesses_four_explicit_arcs_and_keeps_rail_support_nodes() {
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
    for coords in [
        [(4, 6), (5, 6), (6, 5), (6, 4)],
        [(10, 4), (10, 5), (11, 6), (12, 6)],
        [(4, 10), (5, 10), (6, 11), (6, 12)],
        [(10, 12), (10, 11), (11, 10), (12, 10)],
    ] {
        let expected: Vec<_> = coords.iter().map(|&(x, y)| id(x, y)).collect();
        for path in [expected.clone(), expected.iter().rev().copied().collect()] {
            let from = path[0];
            let to = path[3];
            let occupancy = BTreeMap::from([
                (from, occupant(0, MoverClass::Ordinary)),
                (to, occupant(1, MoverClass::Ordinary)),
            ]);
            let result = generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap();
            assert_eq!(
                result
                    .iter()
                    .find(|m| m.action.from == from && m.action.to == to)
                    .unwrap()
                    .path,
                path
            );
        }
    }
    let occupancy = BTreeMap::from([(id(6, 6), occupant(0, MoverClass::Ordinary))]);
    let result = generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap();
    assert_eq!(
        result
            .iter()
            .find(|m| m.action.to == id(10, 6))
            .unwrap()
            .path,
        (6..=10).map(|x| id(x, 6)).collect::<Vec<_>>()
    );
}

#[test]
fn unresolved_and_unsupported_policies_return_the_original_error() {
    let board = small_board();
    let occupancy = BTreeMap::from([(0, occupant(0, MoverClass::Ordinary))]);
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    assert_eq!(
        generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap_err(),
        RuleError::UnresolvedRule("rail_turns")
    );
    assert_eq!(
        generate_moves(&board, &rules, &occupancy, 0).unwrap_err(),
        generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap_err()
    );
    let rules = RulesConfig {
        rail_blockers: junqi_core::RailBlockers::EnemiesOnly,
        ..RulesConfig::default()
    };
    assert_eq!(
        generate_moves(&board, &rules, &occupancy, 0).unwrap_err(),
        generate_moves_with_paths(&board, &rules, &occupancy, 0).unwrap_err()
    );
}
