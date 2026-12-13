use junqi_core::{random_layout, Board, NodeKind, Piece};
use junqi_play::{App, VisualLayout, VplayBoard};
use junqi_sim::PlacedPiece;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Value};

const V3: &str = include_str!("../../../data/vplay-board.json");

fn reject(change: impl FnOnce(&mut Value), expected_error: &str) {
    let mut data: Value = serde_json::from_str(V3).unwrap();
    change(&mut data);
    let error = VplayBoard::from_json(&data.to_string()).unwrap_err();
    assert!(error.to_string().contains(expected_error), "{error}");
}

#[test]
fn board_v3_preserves_the_approved_runtime_board() {
    let source = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let v3 = VplayBoard::from_json(V3).unwrap();
    assert_eq!(v3.runtime_board(), layout.runtime_board(&source).unwrap());
    assert_eq!(v3.landing_nodes(), layout.landing_nodes());
}

#[test]
fn board_v3_counts_player_rows_and_shared_landing_positions() {
    let board = VplayBoard::from_json(V3).unwrap();
    for seat in 0..4 {
        let mut rows = [0; 6];
        let mut camps = 0;
        for node in board
            .nodes
            .iter()
            .filter(|node| node.landing && node.seat == Some(seat))
        {
            if node.kind == NodeKind::Camp {
                camps += 1;
            } else {
                rows[usize::from(node.layout_slot.unwrap()) / 5] += 1;
            }
        }
        assert_eq!(rows, [5, 3, 4, 3, 5, 5]);
        assert_eq!(camps, 5);
    }
    assert_eq!(
        board
            .nodes
            .iter()
            .filter(|node| node.landing && node.seat.is_none())
            .count(),
        9
    );
    assert_eq!(board.landing_nodes().len(), 129);
}

#[test]
fn board_v3_rejects_nine_rotationally_symmetric_landings_outside_a_three_by_three_grid() {
    reject(
        |data| {
            // Exchange two complete rotation orbits without changing the graphs.
            for (outer, inner) in [(36, 54), (40, 56), (108, 90), (104, 88)] {
                for axis in ["x", "y"] {
                    let coordinate = data["nodes"][inner][axis].clone();
                    data["nodes"][inner][axis] =
                        std::mem::replace(&mut data["nodes"][outer][axis], coordinate);
                }
            }
        },
        "中央落点",
    );
}

#[test]
fn board_v3_rejects_unpaired_roads_and_rails() {
    reject(
        |data| data["nodes"][0]["roads"] = json!([5]),
        "asymmetric road",
    );
    reject(
        |data| data["nodes"][6]["rails"] = json!([]),
        "asymmetric rail",
    );
}

#[test]
fn board_v3_rejects_disconnected_rail_continuations() {
    reject(
        |data| data["nodes"][25]["rail_through"] = json!([[35, 0]]),
        "invalid/duplicate rail_through",
    );
}

#[test]
fn board_v3_rejects_incorrect_seat_counts_and_asymmetric_topology() {
    reject(
        |data| data["nodes"][1]["kind"] = json!("station"),
        "seat 1 needs 30 nodes",
    );
    reject(
        |data| {
            data["nodes"][0]["roads"] = json!([5]);
            data["nodes"][1]["roads"] = json!([2, 6]);
        },
        "90°",
    );
}

#[test]
fn app_applies_deployment_slots_from_board_data_when_validating_a_full_opening() {
    let mut board = VplayBoard::from_json(V3).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let opening = random_layout(&mut ChaCha8Rng::seed_from_u64(17));
    let pieces: Vec<_> = board
        .nodes
        .iter()
        .filter_map(|node| {
            Some(PlacedPiece {
                node: node.id,
                seat: node.seat?,
                piece: opening.cells[usize::from(node.layout_slot?)]?,
            })
        })
        .collect();
    assert_eq!(pieces.len(), 100);
    let validate = json!({"op":"validate_opening","pieces":pieces});
    App::with_board_v3(board.clone(), layout.clone())
        .unwrap()
        .command(validate.clone())
        .unwrap();

    let bomb = opening
        .cells
        .iter()
        .position(|piece| *piece == Some(Piece::Bomb))
        .unwrap();
    board
        .deployment
        .bomb_slots
        .retain(|&slot| usize::from(slot) != bomb);
    let mut app = App::with_board_v3(board, layout).unwrap();
    app.command(json!({"op":"check_position","pieces":pieces}))
        .unwrap();
    let error = app.command(validate).unwrap_err();
    assert!(error.to_string().contains("bomb not allowed"), "{error}");
}
