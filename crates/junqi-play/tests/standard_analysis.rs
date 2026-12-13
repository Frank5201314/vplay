use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn app(pieces: Value) -> App {
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let mut app = App::with_board_v3(board, layout).unwrap();
    let rules = app.state()["rules"].clone();
    app.command(json!({"op":"new", "revision":0, "accepted":true, "rules":rules, "pieces":pieces}))
        .unwrap();
    app
}

fn run(app: &mut App, request: Value) -> Value {
    app.command(request).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let report = app.analysis_status();
        if report["status"] != "running" {
            return report;
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn standard_search_captures_a_flag_with_live_mines_and_replays_the_elimination() {
    let mut app = app(json!([
        {"node":2,"seat":0,"piece":"师长"},{"node":1,"seat":1,"piece":"军旗"},
        {"node":3,"seat":1,"piece":"地雷"},{"node":64,"seat":2,"piece":"排长"},
        {"node":142,"seat":3,"piece":"团长"}
    ]));
    let state = app.state();
    let report = run(
        &mut app,
        json!({"op":"analysis_start","revision":state["revision"],
        "root_seat":0,"rules_profile":"standard","max_depth":2,"time_ms":5000}),
    );
    assert_eq!(report["completed_depth"], 2);
    assert!(report["blocked"].as_array().unwrap().is_empty());
    let capture = report["root_scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["action"]["from"] == 2 && row["action"]["to"] == 1)
        .unwrap();
    assert_eq!(capture["pv"][1]["action"]["seat"], 2);
    let preview = app
        .command(json!({"op":"analysis_preview","revision":state["revision"],
        "id":report["id"],"depth":2,"from":2,"to":1}))
        .unwrap();
    assert!(!preview["frames"][1]["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["seat"] == 1));
    assert_eq!(app.state(), state);
}

#[test]
fn omitted_search_limits_use_four_layers_and_five_seconds() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis/f02.json"
    ))
    .unwrap();
    let mut app = app(fixture["initial_pieces"].clone());
    let report = run(
        &mut app,
        json!({"op":"analysis_start","revision":1,"root_seat":0}),
    );
    assert_eq!(report["parameters"]["max_depth"], 4);
    assert_eq!(report["time_ms"], 5000);
    assert_eq!(report["rules_profile"], "standard");
    assert_eq!(report["program_version"], "0.2.3");
    assert!(!report["candidates"].as_array().unwrap().is_empty());
}

#[test]
fn the_seventieth_quiet_ply_draws_both_in_search_and_at_the_cursor() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis-performance/depth_10_endgame.json"
    ))
    .unwrap();
    let mut app = app(fixture["initial_pieces"].clone());
    let play = |app: &mut App, from: u16, to: u16| {
        let revision = app.state()["revision"].clone();
        app.command(json!({"op":"play","revision":revision,"seat":0,"from":from,"to":to}))
            .unwrap();
    };
    for index in 0..69 {
        let (from, to) = if index % 2 == 0 { (79, 95) } else { (95, 79) };
        play(&mut app, from, to);
    }
    let cursor = app.state();
    let report = run(
        &mut app,
        json!({"op":"analysis_start","revision":cursor["revision"],
        "rules_profile":"standard","root_seat":0,"max_depth":1}),
    );
    assert_eq!(report["initial_quiet_plies"], 69);
    let quiet = report["root_scores"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["action"]["from"] == 95 && row["action"]["to"] == 79)
        .unwrap();
    assert_eq!(quiet["score"], 0);
    assert_eq!(quiet["pv"].as_array().unwrap().len(), 1);

    play(&mut app, 95, 79);
    let terminal = app.state();
    let report = run(
        &mut app,
        json!({"op":"analysis_start","revision":terminal["revision"],
        "rules_profile":"standard","root_seat":0,"max_depth":1}),
    );
    assert_eq!(report["status"], "completed");
    assert_eq!(report["stop_reason"], "标准规则已判定和棋");
    assert_eq!(report["candidates"], json!([]));
}
