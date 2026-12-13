use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn load(source: &str) -> App {
    let fixture: Value = serde_json::from_str(source).unwrap();
    let mut app = App::with_board_v3(
        VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap();
    let rules = app.state()["rules"].clone();
    app.command(json!({"op":"new","revision":0,"rules":rules,"accepted":true,"pieces":fixture["initial_pieces"]})).unwrap();
    app
}

fn start(app: &mut App, depth: u8, contacts: bool, table: bool) -> Value {
    let mut request = json!({"op":"analysis_start","revision":app.state()["revision"],"root_seat":0,
        "order":[0,1,2,3],"max_depth":depth,"node_budget":20000,
        "configured_contacts":contacts,"use_tablebase":table});
    if contacts {
        request["commander_reveals"] = json!(true);
    }
    app.command(request).unwrap()["analysis"].clone()
}

fn finish(app: &App) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let report = app.analysis_status();
        if report["status"] != "running" {
            return report;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn embedded_endgame_replays_the_same_lines_as_direct_search() {
    let mut app = load(include_str!(
        "../../../tests/fixtures/open-analysis/f10.json"
    ));
    let original = app.state();
    let cached = start(&mut app, 4, true, true);
    assert!(
        cached["tablebase"].is_object(),
        "expected the shipped endgame table to answer immediately"
    );
    assert_eq!(cached["status"], "completed");
    assert_eq!(cached["completed_depth"], 4);
    assert_eq!(cached["stats"]["search_nodes"], 0);
    assert_eq!(cached["stats"]["leaf_evaluations"], 0);
    let action = cached["candidates"][0]["action"].clone();
    let preview = app
        .command(
            json!({"op":"analysis_preview","revision":original["revision"],
        "id":cached["id"],"depth":4,"from":action["from"],"to":action["to"]}),
        )
        .unwrap();
    assert_eq!(preview["frames"][1]["action"], action);
    assert_eq!(app.state(), original);

    start(&mut app, 4, true, false);
    let direct = finish(&app);
    assert!(direct["tablebase"].is_null());
    assert!(direct["stats"]["leaf_evaluations"].as_u64().unwrap() > 100);
    assert_eq!(cached["tablebase"]["precomputed_stats"], direct["stats"]);
    for field in [
        "baseline",
        "parameters",
        "completed_depth",
        "status",
        "coverage",
        "blocked",
        "candidates",
        "root_scores",
        "fingerprints",
    ] {
        assert_eq!(cached[field], direct[field], "{field}");
    }
}

#[test]
fn different_rule_profile_falls_back_and_retains_unresolved_evidence() {
    let mut app = load(include_str!(
        "../../../tests/fixtures/open-analysis/f10.json"
    ));
    start(&mut app, 4, false, true);
    let strict = finish(&app);
    assert!(strict["tablebase"].is_null());
    assert!(strict["blocked"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["field"] == "equal_rank_both_die"));
    start(&mut app, 4, false, false);
    let direct = finish(&app);
    for field in [
        "coverage",
        "blocked",
        "candidates",
        "root_scores",
        "stats",
        "completed_depth",
    ] {
        assert_eq!(strict[field], direct[field], "{field}");
    }
}
