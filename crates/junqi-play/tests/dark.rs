use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};

fn app() -> App {
    App::with_board_v3(
        VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap()
}

fn request(app: &mut App, mut body: Value) -> Result<Value, junqi_core::RuleError> {
    body["revision"] = app.state()["revision"].clone();
    app.command(body)
}

#[test]
fn enemy_survival_against_own_division_follows_the_token_not_the_square() {
    let mut game = app();
    let rules = game.state()["rules"].clone();
    let initial = request(
        &mut game,
        json!({"op":"dark_setup","perspective":0,"accepted":true,"rules":rules,"pieces":[
            {"node":5,"seat":0,"piece":"师长"},
            {"node":7,"seat":1,"piece":null},
            {"node":9,"seat":1,"piece":null}
        ]}),
    )
    .unwrap();
    assert!(initial["dark"]["recording"].as_bool().unwrap());
    let token = initial["pieces"][1]["token_id"].clone();
    assert!(initial["pieces"][1]["piece"].is_null());
    let recorded = request(
        &mut game,
        json!({"op":"dark_record","seat":1,"from":7,
        "to":5,"battle":"attacker_wins"}),
    )
    .unwrap();
    assert_eq!(recorded["effects"][0]["defender"], "师长");
    assert!(recorded["effects"][0]["attacker"].is_null());
    assert_eq!(recorded["dark"]["inferred"][0]["token_id"], token);
    assert_eq!(
        recorded["dark"]["inferred"][0]["pieces"],
        json!(["司令", "军长"])
    );

    let marked = request(
        &mut game,
        json!({"op":"dark_mark","token_id":token,
        "mark":{"kind":"exact","piece":"军长"}}),
    )
    .unwrap();
    assert_eq!(marked["dark"]["marks"][0]["node"], 5);
    let moved = request(
        &mut game,
        json!({"op":"dark_record","seat":1,"from":5,
        "to":6,"battle":null}),
    )
    .unwrap();
    assert_eq!(moved["dark"]["marks"][0]["node"], 6);
    assert_eq!(moved["dark"]["inferred"][0]["node"], 6);

    let earlier = request(&mut game, json!({"op":"seek","cursor":0})).unwrap();
    assert_eq!(earlier["dark"]["marks"], json!([]));
    assert_eq!(earlier["dark"]["inferred"], json!([]));
    assert_eq!(earlier["effects"], json!([]));
    assert!(request(&mut game, json!({"op":"dark_view","perspective":1})).is_err());
}

#[test]
fn imported_layout_defaults_to_masked_view_and_open_replay_is_explicit() {
    let mut game = app();
    let bytes = include_bytes!("../../../tests/fixtures/sample_layout_only.jgs");
    let imported = request(
        &mut game,
        json!({"op":"import_jgs","bytes":bytes.as_slice(),"name":"布局.jgs","perspective":2}),
    )
    .unwrap();
    assert_eq!(imported["jgs"]["name"], "布局.jgs");
    assert_eq!(imported["jgs"]["decoded_moves"], 0);
    assert_eq!(imported["pieces"].as_array().unwrap().len(), 100);
    assert!(imported["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| (p["seat"] == 2) == p["piece"].is_string()));
    assert!(game.save().is_err());
    assert!(request(&mut game, json!({"op":"play","seat":0,"from":5,"to":6})).is_err());
    let opened = request(&mut game, json!({"op":"dark_view","perspective":null})).unwrap();
    assert!(opened["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["piece"].is_string()));

    let invalid = request(
        &mut game,
        json!({"op":"import_jgs","bytes":[1,2],"name":"坏.jgs"}),
    );
    assert!(invalid.is_err());
    assert_eq!(game.state(), opened);
}

#[test]
fn manual_intel_changes_the_estimated_loss_for_a_division_attacking_that_token() {
    let mut game = app();
    let rules = game.state()["rules"].clone();
    let initial = request(
        &mut game,
        json!({"op":"dark_setup","perspective":0,"accepted":true,"rules":rules,"pieces":[
            {"node":5,"seat":0,"piece":"师长"},
            {"node":7,"seat":1,"piece":null}
        ]}),
    )
    .unwrap();
    let token = initial["pieces"][1]["token_id"].clone();
    request(
        &mut game,
        json!({"op":"dark_mark","token_id":token,
        "mark":{"kind":"beat","piece":"师长"}}),
    )
    .unwrap();
    let report = request(
        &mut game,
        json!({"op":"dark_analyze","samples":16,"target":{"from":5,"to":7}}),
    )
    .unwrap();
    let hit = &report["dark_analysis"]["inspected"];
    assert_eq!(hit["action"]["to"], 7);
    assert_eq!(hit["loss_fraction"], 1.0);
}

#[test]
fn emulates_real_jgs_eliminations_and_analysis_has_no_future_board() {
    let mut game = app();
    let bytes = include_bytes!("../../../materials/jgs-v2/replay3.jgs");
    let imported = request(
        &mut game,
        json!({"op":"import_jgs","bytes":bytes.as_slice(),"name":"sample.jgs","perspective":0}),
    )
    .unwrap();
    assert_eq!(imported["jgs"]["decoded_moves"], 365);
    assert!(imported["jgs"]["stop_reason"].is_null());
    let before = request(&mut game, json!({"op":"seek","cursor":210})).unwrap();
    assert_eq!(before["defeated"][3], false);
    assert!(before["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["seat"] == 3));
    let after = request(&mut game, json!({"op":"seek","cursor":211})).unwrap();
    assert_eq!(after["defeated"][3], true);
    assert!(after["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["seat"] != 3));
    let report = request(&mut game, json!({"op":"dark_analyze","samples":8})).unwrap();
    assert_eq!(report["dark_analysis"]["samples_evaluated"], 8);
    assert!(report["dark_analysis"]["partial_snapshot"]
        .as_bool()
        .is_some_and(|p| !p));
}
