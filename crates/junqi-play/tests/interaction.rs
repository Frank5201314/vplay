use junqi_core::{Board, Piece, RulesConfig};
use junqi_play::{App, VisualLayout};
use junqi_sim::{PlacedPiece, PlaySession};
use serde_json::json;
fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn app() -> App {
    App::with_layout(
        board(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap()
}
fn id(x: i32, y: i32) -> u16 {
    board()
        .nodes
        .iter()
        .find(|n| n.x == x && n.y == y)
        .unwrap()
        .id
}
#[test]
fn capture_undo_redo_and_file_reload_restore_exact_occupancy_and_outcomes() {
    for (attacker, defender, result, count) in [
        (Piece::General, Piece::Company, "attacker_wins", 1),
        (Piece::Platoon, Piece::Division, "defender_wins", 1),
        (Piece::Bomb, Piece::Division, "both_die", 0),
    ] {
        let mut a = app();
        let rules = a.state()["rules"].clone();
        a.command(json!({"op":"new","revision":0,"accepted":true,"rules":rules,"pieces":[{"node":id(6,4),"seat":0,"piece":attacker},{"node":id(6,5),"seat":1,"piece":defender}]})).unwrap();
        a.command(json!({"op":"play","revision":1,"seat":0,"from":id(6,4),"to":id(6,5)}))
            .unwrap();
        assert_eq!(a.state()["effects"][0]["battle"], result);
        assert_eq!(a.state()["pieces"].as_array().unwrap().len(), count);
        a.command(json!({"op":"seek","revision":2,"cursor":0}))
            .unwrap();
        assert_eq!(a.state()["pieces"].as_array().unwrap().len(), 2);
        a.command(json!({"op":"seek","revision":3,"cursor":1}))
            .unwrap();
        let saved = a.save().unwrap();
        let before = a.state()["pieces"].clone();
        let mut restarted = app();
        restarted
            .command(json!({"op":"load","revision":0,"json":saved}))
            .unwrap();
        assert_eq!(restarted.state()["pieces"], before);
    }
}
#[test]
fn all_hidden_node_placements_and_incompatible_loads_preserve_the_current_session() {
    let mut a = app();
    let rules = a.state()["rules"].clone();
    a.command(json!({"op":"new","revision":0,"accepted":true,"rules":rules,"pieces":[]}))
        .unwrap();
    let before = a.state();
    for n in before["layout"]["internal_nodes"].as_array().unwrap() {
        assert!(a.command(json!({"op":"check_position","pieces":[{"node":n["node_id"],"seat":0,"piece":"军长"}]})).is_err());
    }
    let old = PlaySession::new(
        board(),
        RulesConfig::provisional_v1(),
        vec![PlacedPiece {
            node: 37,
            seat: 0,
            piece: Piece::General,
        }],
    )
    .unwrap()
    .save_json()
    .unwrap();
    assert!(a
        .command(json!({"op":"load","revision":1,"json":old}))
        .is_err());
    assert_eq!(a.state(), before);
}
