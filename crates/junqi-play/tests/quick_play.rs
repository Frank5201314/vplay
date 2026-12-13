use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};

fn app() -> App {
    App::with_board_v3(
        VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap()
}

fn send(app: &mut App, mut request: Value) -> Value {
    request["revision"] = app.state()["revision"].clone();
    app.command(request).unwrap()
}

#[test]
fn a_seeded_quick_opening_is_playable_and_has_four_complete_sides() {
    let mut first = app();
    let settings = json!({"op":"quick_start","mode":"open","human_seat":3,"seed":83});
    let initial = send(&mut first, settings.clone());
    assert_eq!(initial["computer"]["human_seat"], 3);
    assert_eq!(initial["computer"]["active_seat"], 3);
    assert_eq!(initial["pieces"].as_array().unwrap().len(), 100);
    assert_eq!(initial["cursor"], 0);
    first
        .command(json!({"op":"validate_opening","pieces":initial["pieces"]}))
        .unwrap();
    let mut second = app();
    assert_eq!(send(&mut second, settings)["pieces"], initial["pieces"]);
    assert_ne!(
        send(
            &mut second,
            json!({"op":"quick_start","mode":"open","human_seat":3,"seed":84})
        )["pieces"],
        initial["pieces"]
    );
    let moves = send(&mut first, json!({"op":"legal","seat":3}));
    assert!(!moves["moves"].as_array().unwrap().is_empty());
}

#[test]
fn a_dark_practice_game_keeps_other_ranks_out_of_state_and_exports() {
    let mut app = app();
    let current = send(
        &mut app,
        json!({"op":"quick_start","mode":"dark","human_seat":2,"seed":1}),
    );
    assert_eq!(current["dark"]["perspective"], 2);
    assert_eq!(
        current["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["piece"].is_string())
            .count(),
        25
    );
    assert!(current["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["seat"] == 2 || p["piece"].is_null()));
    assert!(app.save().is_err());
    assert!(app
        .command(json!({"op":"dark_view","revision":current["revision"],"perspective":3}))
        .is_err());
    assert!(app
        .command(json!({"op":"legal","revision":current["revision"],"seat":1}))
        .is_err());
}

#[test]
fn fork_either_jgs_position_and_return_to_the_original_cursor() {
    let mut app = app();
    let raw = include_bytes!("../../../materials/jgs-v2/replay3.jgs");
    send(
        &mut app,
        json!({"op":"import_jgs","bytes":raw.as_slice(),"name":"replay3.jgs"}),
    );
    send(&mut app, json!({"op":"dark_view","perspective":null}));
    let opening = app.state();
    let source = send(&mut app, json!({"op":"seek","cursor":34}));
    for (at, original) in [("cursor", &source), ("opening", &opening)] {
        let fork = send(
            &mut app,
            json!({"op":"fork_game","at":at,"mode":"open","human_seat":0,"seed":34}),
        );
        let layout = |position: &Value| {
            position["pieces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|piece| {
                    (
                        piece["node"].clone(),
                        piece["seat"].clone(),
                        piece["piece"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(layout(&fork), layout(original));
        assert_eq!(fork["cursor"], 0);
        assert_eq!(fork["branch"]["source_cursor"], original["cursor"]);
        assert_eq!(
            fork["computer"]["first_seat"],
            original["history"][original["cursor"].as_u64().unwrap() as usize]["seat"]
        );
        assert!(fork["jgs"].is_null());
        let restored = send(&mut app, json!({"op":"restore_replay"}));
        assert_eq!(restored["cursor"], 34);
        assert_eq!(restored["jgs"], source["jgs"]);
        assert_eq!(restored["history"], source["history"]);
        assert_eq!(layout(&restored), layout(&source));
    }
}

#[test]
fn sibling_variations_keep_distinct_moves_and_survive_save_reload() {
    let mut original = app();
    let root = send(
        &mut original,
        json!({"op":"quick_start","mode":"open","human_seat":0,"seed":83}),
    );
    let old_save = original.save().unwrap();
    let choices = send(&mut original, json!({"op":"legal","seat":0}));
    let moves = choices["moves"].as_array().unwrap();
    let fork = json!({"op":"fork_game","at":"cursor","mode":"open","human_seat":0,"seed":82});
    let mut starts = Vec::new();
    let mut positions = Vec::new();
    for choice in &moves[..2] {
        let state = send(&mut original, fork.clone());
        let id = state["variation_tree"]["active_id"]
            .as_u64()
            .expect("branch must have a stable ID");
        starts.push(id);
        positions.push(send(
            &mut original,
            json!({"op":"computer_play","from":choice["from"],"to":choice["to"]}),
        ));
        assert_eq!(
            send(&mut original, json!({"op":"restore_replay"}))["pieces"],
            root["pieces"]
        );
    }
    assert_ne!(starts[0], starts[1]);
    assert_eq!(
        original.state()["variation_tree"]["nodes"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let saved = original.save().unwrap();
    let mut restored = app();
    send(&mut restored, json!({"op":"load","json":saved}));
    assert_eq!(restored.state()["computer"], root["computer"]);
    for (id, expected) in starts.iter().zip(&positions) {
        let state = send(&mut restored, json!({"op":"branch_switch","id":id}));
        assert_eq!(state["cursor"], 1);
        assert_eq!(state["pieces"], expected["pieces"]);
        assert_eq!(state["history"], expected["history"]);
        assert_eq!(state["computer"], expected["computer"]);
    }
    let deleted = send(&mut restored, json!({"op":"branch_delete","id":starts[0]}));
    assert_eq!(
        deleted["variation_tree"]["nodes"].as_array().unwrap().len(),
        2
    );
    assert_eq!(deleted["history"], positions[1]["history"]);
    assert!(restored
        .command(json!({"op":"branch_switch","id":starts[0],"revision":deleted["revision"]}))
        .is_err());
    let old = send(&mut restored, json!({"op":"load","json":old_save}));
    assert!(old["variation_tree"].is_null());
    assert_eq!(old["pieces"], root["pieces"]);
}

#[test]
fn jgs_tree_reopens_at_its_saved_cursor_and_rejects_corrupt_archives_atomically() {
    let mut original = app();
    let raw = include_bytes!("../../../materials/jgs-v2/replay3.jgs");
    send(
        &mut original,
        json!({"op":"import_jgs","bytes":raw.as_slice(),"name":"replay3.jgs"}),
    );
    let root = send(&mut original, json!({"op":"seek","cursor":34}));
    send(
        &mut original,
        json!({"op":"fork_game","at":"opening","mode":"open","human_seat":0,"seed":34}),
    );
    send(&mut original, json!({"op":"restore_replay"}));
    let saved = original.save().unwrap();
    let mut restored = app();
    let loaded = send(&mut restored, json!({"op":"load","json":saved}));
    for field in ["cursor", "pieces", "history", "jgs", "dark"] {
        assert_eq!(loaded[field], root[field], "{field}");
    }
    let mut broken: Value = serde_json::from_str(&saved).unwrap();
    broken["lines"][1]["parent_id"] = json!(1);
    assert!(restored
        .command(json!({"op":"load","json":broken.to_string(),"revision":loaded["revision"]}))
        .is_err());
    assert_eq!(restored.state(), loaded);
}

#[test]
fn unfinished_dark_variations_do_not_publish_ranks_via_a_visible_sibling() {
    let mut original = app();
    send(
        &mut original,
        json!({"op":"quick_start","mode":"open","human_seat":0,"seed":83}),
    );
    let dark = send(
        &mut original,
        json!({"op":"fork_game","at":"cursor","mode":"dark","human_seat":0,"seed":83}),
    );
    assert!(original.command(json!({"op":"fork_game","at":"cursor","mode":"open","human_seat":0,"revision":dark["revision"]})).is_err());
    let id = dark["variation_tree"]["active_id"].clone();
    let root = send(&mut original, json!({"op":"restore_replay"}));
    assert_eq!(root["variation_tree"]["can_save"], false);
    assert!(original.save().is_err());
    send(&mut original, json!({"op":"branch_delete","id":id}));
    assert!(original.save().is_ok());
}
