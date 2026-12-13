use junqi_core::Board;
use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};

#[test]
fn current_app_loads_legacy_history_and_exports_current_board() {
    let legacy = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let id = |x, y| {
        legacy
            .nodes
            .iter()
            .find(|node| (node.x, node.y) == (x, y))
            .unwrap()
            .id
    };
    let (from, to) = (id(6, 4), id(6, 3));
    let mut old_app = App::with_layout(legacy.clone(), layout.clone()).unwrap();
    old_app
        .command(json!({"op": "new", "revision": 0, "accepted": true,
            "rules": old_app.state()["rules"],
            "pieces": [{"node": from, "seat": 0, "piece": "军长"}]}))
        .unwrap();
    old_app
        .command(json!({"op": "play", "revision": 1, "seat": 0, "from": from, "to": to}))
        .unwrap();
    old_app
        .command(json!({"op": "seek", "revision": 2, "cursor": 0}))
        .unwrap();
    let v2: Value = serde_json::from_str(&old_app.save().unwrap()).unwrap();
    assert_eq!(v2["schema_version"], 2);
    let mut v1 = v2.clone();
    v1["schema_version"] = 1.into();
    v1.as_object_mut().unwrap().remove("play_profile");

    let mut current = App::with_board_v3(board.clone(), layout.clone()).unwrap();
    for (revision, old) in [v1, v2.clone()].into_iter().enumerate() {
        let state = current
            .command(json!({"op": "load", "revision": revision, "json": old.to_string()}))
            .unwrap();
        let before = old_app.state();
        for key in ["cursor", "rules", "pieces", "history", "effects"] {
            assert_eq!(state[key], before[key], "migrated {key}");
        }
    }
    let saved = current.save().unwrap();
    let saved_json: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved_json["save_version"], 3);
    assert_eq!(saved_json["board_version"], board.board_version);
    assert_eq!(saved_json["board"], serde_json::to_value(&board).unwrap());
    assert_eq!(saved_json["actions"], v2["actions"]);
    assert!(saved_json.get("schema_version").is_none());

    let mut restarted = App::with_board_v3(board, layout).unwrap();
    restarted
        .command(json!({"op": "load", "revision": 0, "json": saved}))
        .unwrap();
    assert_eq!(restarted.save().unwrap(), saved);

    let mut invalid_old = v2;
    invalid_old["actions"][0]["to"] = u16::MAX.into();
    let before = restarted.state();
    assert!(restarted
        .command(json!({"op": "load", "revision": 1, "json": invalid_old.to_string()}))
        .is_err());
    assert_eq!(restarted.state(), before);
}
