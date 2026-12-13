use junqi_core::{Board, Piece};
use junqi_sim::{ManualPosition, PlacedPiece};

fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn placed(node: u16, seat: u8, piece: Piece) -> PlacedPiece {
    PlacedPiece { node, seat, piece }
}

#[test]
fn partial_positions_are_allowed_but_not_claimed_to_be_opening_layouts() {
    let b = board();
    let pieces = vec![placed(b.nodes[0].id, 0, Piece::General)];
    let p = ManualPosition::new(&b, pieces.clone()).unwrap();
    assert_eq!(p.pieces(), pieces);
    assert!(ManualPosition::new(&b, vec![]).is_ok());
}

#[test]
fn rejects_overlap_unknown_nodes_seats_and_excess_inventory() {
    let b = board();
    let a = b.nodes[0].id;
    assert!(ManualPosition::new(
        &b,
        vec![placed(a, 0, Piece::General), placed(a, 1, Piece::Mine)]
    )
    .is_err());
    assert!(ManualPosition::new(&b, vec![placed(u16::MAX, 0, Piece::General)]).is_err());
    assert!(ManualPosition::new(&b, vec![placed(a, 4, Piece::General)]).is_err());
    assert!(ManualPosition::new(
        &b,
        vec![
            placed(a, 0, Piece::Flag),
            placed(b.nodes[1].id, 0, Piece::Flag)
        ]
    )
    .is_err());
}
