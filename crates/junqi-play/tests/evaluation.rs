use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};

fn app() -> App {
    App::with_board_v3(
        VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap()
}

fn command(app: &mut App, mut request: Value) -> Value {
    request["revision"] = app.state()["revision"].clone();
    app.command(request).unwrap()
}

#[test]
fn open_score_tracks_seek_and_shows_enemy_contact_with_flags() {
    let mut app = app();
    assert!(app.evaluation().unwrap()["evaluation"].is_null());
    let rules = app.state()["rules"].clone();
    command(
        &mut app,
        json!({
            "op":"new", "accepted":true, "rules":rules,
            "pieces":[{"node":1,"seat":1,"piece":"军旗"},{"node":5,"seat":0,"piece":"师长"}]
        }),
    );
    let before = app.evaluation().unwrap();
    assert_eq!(before["evaluation"]["mode"], "open");
    assert_eq!(before["evaluation"]["leading_team"], 0);
    assert_eq!(before["evaluation"]["breakdown"]["material"], 600);
    assert_eq!(before["evaluation"]["breakdown"]["flag_safety"], 0);
    let after = command(&mut app, json!({"op":"play","seat":0,"from":5,"to":6}));
    let advanced = app.evaluation().unwrap();
    assert_eq!(advanced["revision"], after["revision"]);
    assert!(
        advanced["evaluation"]["breakdown"]["flag_safety"]
            .as_i64()
            .unwrap()
            > 0
    );
    assert_eq!(advanced["evaluation"]["breakdown"]["material"], 600);
    command(&mut app, json!({"op":"seek","cursor":0}));
    let rewound = app.evaluation().unwrap();
    assert_eq!(rewound["evaluation"], before["evaluation"]);
    assert_ne!(rewound["revision"], before["revision"]);
}

#[test]
fn dark_score_is_invariant_to_hidden_truth_and_uses_marks() {
    let mut a = app();
    let mut b = app();
    for (app, rank) in [(&mut a, "司令"), (&mut b, "排长")] {
        let rules = app.state()["rules"].clone();
        command(
            app,
            json!({
                "op":"new", "accepted":true, "rules":rules, "pieces":[
                    {"node":5,"seat":0,"piece":"师长"},{"node":7,"seat":1,"piece":rank}
                ]
            }),
        );
        command(app, json!({"op":"dark_view","perspective":0}));
    }
    assert_eq!(a.evaluation().unwrap(), b.evaluation().unwrap());
    let initial = a.evaluation().unwrap();
    assert_eq!(initial["evaluation"]["samples"], 32);
    assert_eq!(initial["evaluation"]["mode"], "dark");
    assert_eq!(initial["evaluation"]["partial_snapshot"], true);
    let range: [i64; 2] = serde_json::from_value(initial["evaluation"]["range"].clone()).unwrap();
    assert!(range[0] < range[1]);

    let marked = command(
        &mut a,
        json!({"op":"dark_mark","node":7,
        "mark":{"kind":"exact","piece":"军长"}}),
    );
    let evaluated = a.evaluation().unwrap();
    assert_eq!(evaluated["revision"], marked["revision"]);
    assert_eq!(evaluated["evaluation"]["breakdown"]["material"], -200);
    assert_eq!(evaluated["evaluation"]["leading_team"], 1);
    let score = evaluated["evaluation"]["score"].as_i64().unwrap();
    assert_eq!(evaluated["evaluation"]["range"], json!([score, score]));
}
