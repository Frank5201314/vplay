use junqi_core::Board;
use junqi_play::{App, VisualLayout};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
fn app() -> App {
    let mut app = App::with_layout(
        Board::from_json(include_str!("../../../data/board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap();
    let f: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis/f02.json"
    ))
    .unwrap();
    let rules = app.state()["rules"].clone();
    app.command(
        json!({"op":"new","revision":0,"accepted":true,"rules":rules,"pieces":f["initial_pieces"]}),
    )
    .unwrap();
    app
}
fn start(app: &mut App, depth: u8) -> Value {
    app.command(json!({"op":"analysis_start","revision":app.state()["revision"],"root_seat":0,"order":[0,1,2,3],"max_depth":depth,"node_budget":20000})).unwrap()
}
fn finish(app: &App) -> Value {
    let clock = Instant::now();
    loop {
        let r = app.analysis_status();
        if r["status"] != "running" {
            return r;
        }
        assert!(clock.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(2));
    }
}
#[test]
fn actual_f02_search_is_read_only_and_avoids_the_bait() {
    let mut app = app();
    let save = app.save().unwrap();
    let revision = app.state()["revision"].clone();
    start(&mut app, 2);
    let r = finish(&app);
    assert_eq!(r["completed_depth"], 2);
    assert!(r["stats"]["search_nodes"].as_u64().unwrap() > 10);
    assert!(r["candidates"].as_array().unwrap().len() >= 3);
    let best = &r["candidates"][0]["action"];
    assert!(best["from"] != 5 || best["to"] != 7);
    let bait = r["root_scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["action"]["from"] == 5 && c["action"]["to"] == 7)
        .unwrap();
    assert_eq!(bait["immediate_gain"], 130);
    assert_eq!(bait["counter_capture"]["loss"], 600);
    assert_eq!(bait["pv"][1]["action"]["from"], 9);
    assert_eq!(app.state()["revision"], revision);
    assert_eq!(app.save().unwrap(), save);
}
#[test]
fn explicit_order_is_required_and_a_changed_session_invalidates_old_results() {
    let mut app = app();
    assert!(app.command(json!({"op":"analysis_start","revision":1,"root_seat":0,"max_depth":2,"node_budget":20000})).is_err());
    start(&mut app, 4);
    app.command(json!({"op":"seek","revision":1,"cursor":0}))
        .unwrap();
    assert_eq!(app.analysis_status()["status"], "stale");
    assert!(app.analysis_status()["candidates"]
        .as_array()
        .unwrap()
        .is_empty());
}
#[test]
fn repeated_analysis_has_identical_semantics_and_stop_never_mutates_a_game() {
    let mut app = app();
    start(&mut app, 2);
    let a = finish(&app);
    start(&mut app, 2);
    let b = finish(&app);
    for key in [
        "candidates",
        "root_scores",
        "stats",
        "completed_depth",
        "fingerprints",
    ] {
        assert_eq!(a[key], b[key], "{key}");
    }
    let save = app.save().unwrap();
    start(&mut app, 4);
    app.command(json!({"op":"analysis_stop","revision":1}))
        .unwrap();
    let r = finish(&app);
    assert!(
        r["status"] == "cancelled"
            || r["status"] == "completed"
            || r["status"] == "budget_exhausted"
    );
    assert_eq!(app.save().unwrap(), save);
}

#[test]
fn preview_replays_only_the_requested_verified_variation_without_mutating_the_game() {
    let mut app = app();
    let state = app.state();
    let save = app.save().unwrap();
    start(&mut app, 2);
    let report = finish(&app);
    let mut request = json!({
        "op":"analysis_preview", "revision":state["revision"], "id":report["id"],
        "depth":2, "from":5, "to":7
    });
    let preview = app.command(request.clone()).unwrap();
    let frames = preview["frames"].as_array().unwrap();
    assert_eq!(preview["depth"], 2);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["action"], Value::Null);
    let piece_at = |frame: usize, node: u16| {
        frames[frame]["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|piece| piece["node"] == node)
            .unwrap()["piece"]
            .as_str()
            .unwrap()
    };
    assert_eq!(piece_at(0, 5), "师长");
    assert_eq!(piece_at(0, 7), "排长");
    assert_eq!(piece_at(1, 7), "师长");
    assert_eq!(piece_at(2, 7), "军长");
    assert_eq!(frames[1]["material_delta"], 130);
    assert_eq!(frames[2]["material_delta"], -600);
    assert_eq!(app.state(), state);
    assert_eq!(app.save().unwrap(), save);

    request["depth"] = json!(1);
    assert!(app.command(request.clone()).is_err());
    request["depth"] = json!(2);
    app.command(json!({"op":"seek","revision":state["revision"],"cursor":0}))
        .unwrap();
    request["revision"] = app.state()["revision"].clone();
    assert!(app.command(request).is_err());
}

#[test]
fn a_late_stop_for_an_old_analysis_never_cancels_the_new_job() {
    let mut app = app();
    let first = start(&mut app, 2)["analysis"]["id"].clone();
    let second = start(&mut app, 2)["analysis"]["id"].clone();
    assert_ne!(first, second);
    app.command(json!({"op":"analysis_stop","revision":1,"id":first}))
        .unwrap();
    let report = finish(&app);
    assert_eq!(report["id"], second);
    assert_eq!(report["status"], "completed");
}

#[test]
fn revisiting_a_position_reuses_the_exact_search_and_rebinds_variations() {
    let mut app = app();
    start(&mut app, 2);
    let first = finish(&app);
    assert_eq!(first["completed_depth"], 2);

    let initial_revision = app.state()["revision"].clone();
    app.command(json!({"op":"play","revision":initial_revision,"seat":0,"from":5,"to":10}))
        .unwrap();
    let moved_revision = app.state()["revision"].clone();
    let different = app
        .command(json!({
            "op":"analysis_start","revision":moved_revision,"root_seat":0,
            "order":[0,1,2,3],"max_depth":2,"node_budget":20000,"reuse":true
        }))
        .unwrap();
    assert_ne!(
        different["analysis"]["fingerprints"]["snapshot"],
        first["fingerprints"]["snapshot"]
    );
    assert_ne!(different["reused"], true);

    app.command(json!({"op":"seek","revision":moved_revision,"cursor":0}))
        .unwrap();
    let revision = app.state()["revision"].clone();
    let reused = app
        .command(json!({
            "op":"analysis_start","revision":revision,"root_seat":0,
            "order":[0,1,2,3],"max_depth":2,"node_budget":20000,"reuse":true
        }))
        .unwrap();
    let report = &reused["analysis"];
    assert_eq!(reused["reused"], true);
    assert_eq!(report["cached"], true);
    assert_eq!(report["revision"], revision);
    assert_ne!(report["id"], first["id"]);
    assert_eq!(report["root_scores"], first["root_scores"]);

    let preview = app
        .command(json!({
            "op":"analysis_preview","revision":revision,"id":report["id"],"depth":2,"from":5,"to":7
        }))
        .unwrap();
    assert_eq!(preview["frames"].as_array().unwrap().len(), 3);
    let changed_order = app
        .command(json!({
            "op":"analysis_start","revision":revision,"root_seat":0,
            "order":[0,3,2,1],"max_depth":2,"node_budget":20000,"reuse":true
        }))
        .unwrap();
    assert_ne!(changed_order["reused"], true);
}

#[test]
fn an_explicit_commander_choice_applies_to_analysis_and_its_preview_only() {
    let mut app = app();
    let baseline = app.state();
    let local = app
        .command(json!({
            "op":"new","revision":baseline["revision"],"accepted":true,"rules":baseline["rules"],
            "pieces":[{"node":5,"seat":0,"piece":"司令"},{"node":7,"seat":1,"piece":"炸弹"}]
        }))
        .unwrap();
    let revision = &local["revision"];
    let mut request = json!({
        "op":"analysis_start","revision":revision,"root_seat":0,"order":[0,1,2,3],
        "max_depth":1,"node_budget":20000,"commander_reveals":false
    });
    assert!(app.command(request.clone()).is_err());
    request["configured_contacts"] = json!(true);
    app.command(request).unwrap();
    let report = finish(&app);
    assert_eq!(report["completed_depth"], 1);
    assert_eq!(report["commander_reveals"], false);
    let preview = app
        .command(json!({
            "op":"analysis_preview","revision":revision,"id":report["id"],"depth":1,"from":5,"to":7
        }))
        .unwrap();
    assert_eq!(preview["frames"][1]["pieces"], json!([]));
    assert_eq!(app.state(), local);
}
