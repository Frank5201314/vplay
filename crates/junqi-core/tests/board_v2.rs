use junqi_core::Board;

#[test]
fn v1_defaults_and_layered_validation() {
    let old = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_board_valid.json"
    ))
    .unwrap();
    assert!(old
        .nodes
        .iter()
        .all(|n| n.layout_slot.is_none() && n.rail_through.is_empty()));
    old.validate_standard().unwrap();
    assert!(old.validate_for_play().is_err());
    let tiny: Board = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap();
    tiny.validate_structure().unwrap();
    assert!(tiny.validate_standard().is_err());
}

#[test]
fn standard_v2_slots_and_illegal_mutations() {
    let board = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_play_v2.json"
    ))
    .unwrap();
    board.validate_for_play().unwrap();
    let mutations: &[fn(&mut Board)] = &[
        |b| b.nodes[0].layout_slot = None,
        |b| b.nodes[0].layout_slot = Some(30),
        |b| b.nodes[0].layout_slot = b.nodes[1].layout_slot,
        |b| b.nodes[6].kind = junqi_core::NodeKind::Station,
        |b| b.nodes[120].layout_slot = Some(0),
        |b| b.nodes[0].rail_through.push([1, 2]),
    ];
    for mutate in mutations {
        let mut b = board.clone();
        mutate(&mut b);
        assert!(b.validate_for_play().is_err());
    }
}

#[test]
fn through_pairs_are_directed_unique_distinct_rail_neighbors() {
    let board: Board = serde_json::from_str(include_str!(
        "../../../tests/fixtures/synthetic_moves_v2.json"
    ))
    .unwrap();
    for pair in [[0, 0], [0, 99], [0, 3]] {
        let mut b = board.clone();
        b.nodes[1].rail_through = vec![pair];
        assert!(b.validate_structure().is_err());
    }
    let mut b = board.clone();
    b.nodes[1].rail_through.push([0, 2]);
    assert!(b.validate_structure().is_err());
}

#[test]
fn synthetic_file_load_requires_explicit_opt_in() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/synthetic_play_v2.json");
    assert!(Board::load(&path)
        .unwrap_err()
        .to_string()
        .contains("allow-synthetic"));
    Board::load_with_options(&path, true).unwrap();
}
