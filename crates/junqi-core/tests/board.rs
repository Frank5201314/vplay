use junqi_core::{Board, NodeKind, RailEdge};

const SYNTHETIC: &str = include_str!("../../../tests/fixtures/synthetic_board_valid.json");

fn fixture() -> Board {
    Board::from_json(SYNTHETIC).unwrap()
}

#[test]
fn explicit_synthetic_fixture_satisfies_structural_invariants() {
    let board = fixture();
    assert!(board.synthetic);
    assert_eq!(board.nodes.len(), 129);
    assert_eq!(
        Board::from_json(&serde_json::to_string(&board).unwrap()).unwrap(),
        board
    );
    for seat in 0..4 {
        assert_eq!(
            board.nodes.iter().filter(|n| n.seat == Some(seat)).count(),
            30
        );
    }
}

#[test]
fn hand_written_invalid_fixture_reports_node_count() {
    let error = Board::from_json(include_str!(
        "../../../tests/fixtures/synthetic_board_too_small.json"
    ))
    .unwrap_err();
    assert!(error.to_string().contains("129"));
}

#[test]
fn malformed_schema_is_rejected() {
    for json in [
        "{",
        r#"{"schema_version":2,"synthetic":true,"nodes":[]}"#,
        r#"{"schema_version":1,"synthetic":true,"nodes":[],"unexpected":true}"#,
    ] {
        assert!(Board::from_json(json).is_err());
    }
}

#[test]
fn each_invalid_board_shape_is_rejected() {
    let mutations: &[fn(&mut Board)] = &[
        |b| {
            b.nodes.pop();
        },
        |b| b.nodes[1].id = b.nodes[0].id,
        |b| {
            b.nodes[1].x = b.nodes[0].x;
            b.nodes[1].y = b.nodes[0].y;
        },
        |b| b.nodes[0].seat = Some(4),
        |b| b.nodes[0].seat = None,
        |b| b.nodes[0].kind = NodeKind::Station,
        |b| b.nodes[2].kind = NodeKind::Station,
        |b| b.nodes[120].kind = NodeKind::Camp,
        |b| b.nodes[0].roads.push(999),
        |b| b.nodes[0].roads.push(0),
        |b| b.nodes[0].roads.push(1),
        |b| b.nodes[1].roads.clear(),
        |b| {
            b.nodes[1].rails.push(RailEdge {
                to: 999,
                arc: false,
            })
        },
        |b| b.nodes[1].rails.push(RailEdge { to: 1, arc: false }),
        |b| {
            let edge = b.nodes[1].rails[0].clone();
            b.nodes[1].rails.push(edge);
        },
        |b| b.nodes[2].rails.retain(|edge| edge.to != 1),
        |b| b.nodes[2].rails[0].arc = false,
    ];
    for (index, mutate) in mutations.iter().enumerate() {
        let mut board = fixture();
        mutate(&mut board);
        assert!(board.validate().is_err(), "invalid case {index}");
    }
}

#[test]
fn missing_real_board_is_an_explicit_error_and_creates_nothing() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/missing/board.json");
    assert!(!path.exists(), "missing-file fixture must stay absent");
    let error = Board::load(&path).unwrap_err().to_string();
    assert!(error.contains("board.json"));
    assert!(error.contains("no default topology"));
    assert!(!path.exists());
}
