use junqi_play::{App, VisualLayout, VplayBoard};
use junqi_sim::PlacedPiece;
use serde_json::{json, Value};

fn fixture() -> (VplayBoard, App, Vec<PlacedPiece>) {
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let app = App::with_board_v3(board.clone(), layout).unwrap();
    let position: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis-performance/perf_100_confirmed.json"
    ))
    .unwrap();
    let pieces = serde_json::from_value(position["initial_pieces"].clone()).unwrap();
    (board, app, pieces)
}

fn export(app: &mut App, seat: u8, pieces: &[PlacedPiece]) -> Value {
    app.command(json!({"op": "export_opening_template", "seat": seat, "pieces": pieces}))
        .unwrap()["template"]
        .clone()
}

#[test]
fn templates_follow_player_perspective_for_all_seat_pairs_without_changing_session() {
    let (board, mut app, pieces) = fixture();
    let rules = app.state()["rules"].clone();
    app.command(
        json!({"op": "new", "revision": 0, "accepted": true, "rules": rules, "pieces": pieces}),
    )
    .unwrap();
    let before = app.state();
    let slot_of = |piece: &PlacedPiece| {
        board
            .nodes
            .iter()
            .find(|node| node.id == piece.node)
            .unwrap()
            .layout_slot
            .unwrap()
    };
    for source in 0..4 {
        let template = export(&mut app, source, &pieces);
        if source == 0 {
            let shipped: Value = serde_json::from_str(include_str!(
                "../../../tests/fixtures/vplay-opening.east.json"
            ))
            .unwrap();
            assert_eq!(template, shipped);
        }
        assert_eq!(template["source_seat"], source);
        assert_eq!(template["template_version"], 1);
        assert_eq!(template["board_version"], 3);
        assert_eq!(template["format"], "junqi-vplay-opening");
        assert_eq!(template["slots"].as_array().unwrap().len(), 30);
        for piece in pieces.iter().filter(|piece| piece.seat == source) {
            assert_eq!(
                template["slots"][usize::from(slot_of(piece))],
                json!(piece.piece)
            );
        }
        for destination in 0..4 {
            let imported = app
                .command(json!({
                    "op": "import_opening_template", "seat": destination, "template": template
                }))
                .unwrap();
            let imported: Vec<PlacedPiece> =
                serde_json::from_value(imported["pieces"].clone()).unwrap();
            assert_eq!(imported.len(), 25);
            assert!(imported.iter().all(|piece| piece.seat == destination));
            let mirrored = (source < 2) != (destination < 2);
            for piece in imported {
                let slot = slot_of(&piece);
                let source_slot = if mirrored {
                    slot / 5 * 5 + 4 - slot % 5
                } else {
                    slot
                };
                assert_eq!(
                    json!(piece.piece),
                    template["slots"][usize::from(source_slot)]
                );
            }
        }
    }
    assert_eq!(app.state(), before);
}

#[test]
fn mirrored_template_must_satisfy_current_deployment_at_the_destination() {
    let (mut board, _, pieces) = fixture();
    board.deployment.flag_slots = vec![26];
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let mut app = App::with_board_v3(board, layout).unwrap();
    let template = export(&mut app, 0, &pieces);
    assert!(app
        .command(json!({"op": "import_opening_template", "seat": 1, "template": template}))
        .is_ok());
    assert!(app
        .command(json!({"op": "import_opening_template", "seat": 2, "template": template}))
        .is_err());
}

#[test]
fn incomplete_and_incompatible_templates_are_rejected_without_changing_session() {
    let (_, mut app, pieces) = fixture();
    let before = app.state();
    let valid = export(&mut app, 0, &pieces);
    let mut incomplete = pieces.clone();
    incomplete.remove(incomplete.iter().position(|piece| piece.seat == 0).unwrap());
    assert!(app
        .command(json!({"op": "export_opening_template", "seat": 0, "pieces": incomplete}))
        .is_err());
    for (key, value) in [
        ("format", json!("junqi-vplay")),
        ("template_version", json!(2)),
        ("board_version", json!(2)),
        ("source_seat", json!(4)),
        ("slots", json!([null, null])),
        ("extra", json!(true)),
    ] {
        let mut invalid = valid.clone();
        invalid[key] = value;
        assert!(
            app.command(json!({"op": "import_opening_template", "seat": 0, "template": invalid}))
                .is_err(),
            "invalid field {key} accepted"
        );
    }
    let mut invalid = valid.clone();
    invalid["slots"].as_array_mut().unwrap().swap(0, 26);
    assert!(app
        .command(json!({"op": "import_opening_template", "seat": 1, "template": invalid}))
        .is_err());
    assert!(app
        .command(json!({"op": "import_opening_template", "seat": 4, "template": valid}))
        .is_err());
    assert_eq!(app.state(), before);
}
