use junqi_play::{App, VisualLayout, VplayBoard};
use serde_json::{json, Value};

fn app() -> App {
    App::with_board_v3(
        VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap(),
        VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap(),
    )
    .unwrap()
}

fn command(app: &mut App, mut body: Value) -> Value {
    body["revision"] = app.state()["revision"].clone();
    app.command(body).unwrap()
}

fn feed(app: &App, sequence: u64, active_seat: u8) -> Value {
    json!({"format":"junqi-vplay-live", "live_version":1,
        "game_id":"published-demo", "sequence":sequence, "active_seat":active_seat,
        "save":serde_json::from_str::<Value>(&app.save().unwrap()).unwrap()})
}

fn publisher() -> (App, [u16; 3]) {
    let mut app = app();
    let state = app.state();
    let board = state["board"]["nodes"].as_array().unwrap();
    let [start, first, second] = [4, 3, 2].map(|y| {
        board
            .iter()
            .find(|node| node["x"] == 6 && node["y"] == y)
            .unwrap()["id"]
            .as_u64()
            .unwrap() as u16
    });
    command(
        &mut app,
        json!({"op":"new", "accepted":true, "rules":state["rules"],
        "pieces":[{"node":start, "seat":0, "piece":"军长"}]}),
    );
    (app, [start, first, second])
}

fn play(app: &mut App, from: u16, to: u16) {
    command(app, json!({"op":"play", "seat":0, "from":from, "to":to}));
}

#[test]
fn following_replays_latest_head_and_restores_the_previous_session() {
    let (mut follower, [start, first, second]) = publisher();
    play(&mut follower, start, first);
    command(&mut follower, json!({"op":"seek", "cursor":0}));
    let original_save = follower.save().unwrap();
    let (mut source, _) = publisher();
    play(&mut source, start, first);
    command(&mut source, json!({"op":"seek", "cursor":0}));
    let first_feed = feed(&source, 8, 1);

    let started = command(&mut follower, json!({"op":"live_start", "feed":first_feed}));
    assert_eq!(started["cursor"], 1);
    assert_eq!(started["pieces"][0]["node"], first);
    assert_eq!(
        started["live"],
        json!({"game_id":"published-demo", "sequence":8, "active_seat":1, "following_latest":true})
    );
    for op in ["new", "load", "play", "seek", "reset"] {
        let error = follower
            .command(json!({"op":op, "revision":started["revision"]}))
            .unwrap_err();
        assert!(error.to_string().contains("只读"), "{error}");
        assert_eq!(follower.state(), started);
    }
    assert!(follower.command(json!({"op":"legal", "seat":0})).is_ok());
    assert_eq!(
        command(
            &mut follower,
            json!({"op":"live_update", "feed":first_feed})
        ),
        started
    );
    command(&mut source, json!({"op":"seek", "cursor":1}));
    play(&mut source, first, second);
    let updated = command(
        &mut follower,
        json!({"op":"live_update", "feed":feed(&source, 9, 2)}),
    );
    assert_eq!(updated["cursor"], 2);
    assert_eq!(updated["pieces"][0]["node"], second);
    assert_eq!(updated["live"]["active_seat"], 2);
    let exported: Value = serde_json::from_str(&follower.save().unwrap()).unwrap();
    assert_eq!(exported["cursor"], 2);
    assert_eq!(exported["actions"].as_array().unwrap().len(), 2);
    let stopped = command(&mut follower, json!({"op":"live_stop"}));
    assert!(stopped["live"].is_null());
    assert_eq!(follower.save().unwrap(), original_save);
}

#[test]
fn invalid_feeds_and_conflicting_updates_leave_the_last_good_analysis_and_state() {
    let mut follower = app();
    let (mut source, [start, first, second]) = publisher();
    play(&mut source, start, first);
    let accepted = feed(&source, 10, 0);
    for (key, value) in [
        ("format", json!("junqi-vplay")),
        ("live_version", json!(2)),
        ("game_id", json!("")),
        ("sequence", json!(9007199254740992u64)),
        ("active_seat", json!(4)),
        ("unknown", json!(true)),
    ] {
        let mut invalid = accepted.clone();
        invalid[key] = value;
        assert!(follower
            .command(json!({"op":"live_start", "revision":0, "feed":invalid}))
            .is_err());
    }
    let mut missing_seat = accepted.clone();
    missing_seat.as_object_mut().unwrap().remove("active_seat");
    assert!(follower
        .command(json!({"op":"live_start", "revision":0, "feed":missing_seat}))
        .is_err());
    let before = command(&mut follower, json!({"op":"live_start", "feed":accepted}));
    let search = command(
        &mut follower,
        json!({"op":"analysis_start", "root_seat":0,
        "order":[0,1,2,3], "max_depth":2, "node_budget":32}),
    );
    let analysis_id = &search["analysis"]["id"];
    let reject = |follower: &mut App, invalid: Value| {
        assert!(follower
            .command(json!({"op":"live_update", "revision":before["revision"], "feed":invalid}))
            .is_err());
        assert_eq!(follower.state(), before);
        assert_eq!(&follower.analysis_status()["id"], analysis_id);
        assert_ne!(follower.analysis_status()["status"], "stale");
    };
    for (key, value) in [
        ("sequence", json!(9)),
        ("active_seat", json!(1)),
        ("game_id", json!("different-game")),
    ] {
        let mut invalid = accepted.clone();
        invalid[key] = value;
        reject(&mut follower, invalid);
    }
    for (path, replacement) in [
        ("/save/mode", json!("hidden")),
        ("/save/board/nodes/0/landing", json!(false)),
        ("/save/rules/equal_rank_both_die", json!(false)),
        ("/save/initial_pieces/0/piece", json!("工兵")),
        ("/save/actions", json!([])),
        ("/save/actions/0/to", json!(second)),
    ] {
        let mut invalid = feed(&source, 11, 0);
        *invalid.pointer_mut(path).unwrap() = replacement;
        if path == "/save/actions" {
            invalid["save"]["cursor"] = 0.into();
        }
        reject(&mut follower, invalid);
    }
    assert_eq!(
        command(&mut follower, json!({"op":"live_update", "feed":accepted})),
        before
    );
    assert_ne!(follower.analysis_status()["status"], "stale");
    let updated = command(
        &mut follower,
        json!({"op":"live_update", "feed":feed(&source, 12, 3)}),
    );
    assert_eq!(updated["cursor"], 1);
    assert_eq!(updated["live"]["active_seat"], 3);
    assert_eq!(follower.analysis_status()["status"], "stale");
    let mut no_turn = feed(&source, 13, 0);
    no_turn["active_seat"] = Value::Null;
    let updated = command(&mut follower, json!({"op":"live_update", "feed":no_turn}));
    assert!(updated["live"]["active_seat"].is_null());
    let stopped = command(&mut follower, json!({"op":"live_stop"}));
    assert_eq!(stopped["has_session"], false);
    assert!(stopped["live"].is_null());
}

#[test]
fn paused_analysis_stays_on_the_reviewed_position_while_full_history_advances() {
    let mut follower = app();
    let (mut source, [start, first, second]) = publisher();
    play(&mut source, start, first);
    let started = command(
        &mut follower,
        json!({"op":"live_start", "feed":feed(&source, 8, 0)}),
    );
    let analyze = json!({"op":"analysis_start", "root_seat":0,
        "order":[0,1,2,3], "max_depth":2, "node_budget":32});
    let search = command(&mut follower, analyze.clone());
    let paused = command(&mut follower, json!({"op":"live_pause"}));
    assert_eq!(paused["live"]["following_latest"], false);
    assert_eq!(paused["revision"], started["revision"]);
    assert_eq!(paused["cursor"], 1);
    assert_eq!(follower.analysis_status()["id"], search["analysis"]["id"]);
    assert_ne!(follower.analysis_status()["status"], "stale");

    play(&mut source, first, second);
    let updated = command(
        &mut follower,
        json!({"op":"live_update", "feed":feed(&source, 9, 2)}),
    );
    assert_eq!(updated["live"]["following_latest"], false);
    assert_eq!(updated["live"]["sequence"], 9);
    assert_eq!(updated["live"]["active_seat"], 2);
    assert_eq!(updated["history"].as_array().unwrap().len(), 2);
    assert_eq!(updated["cursor"], 1);
    assert_eq!(updated["pieces"], paused["pieces"]);
    assert_eq!(updated["revision"], paused["revision"]);
    assert_eq!(follower.analysis_status()["id"], search["analysis"]["id"]);
    assert_ne!(follower.analysis_status()["status"], "stale");
    let exported: Value = serde_json::from_str(&follower.save().unwrap()).unwrap();
    assert_eq!(exported["cursor"], 1);
    assert_eq!(exported["actions"], updated["history"]);
    for op in ["new", "load", "play", "reset"] {
        assert!(follower
            .command(json!({"op":op, "revision":updated["revision"]}))
            .unwrap_err()
            .to_string()
            .contains("只读"));
    }

    let earlier = command(&mut follower, json!({"op":"seek", "cursor":0}));
    assert_eq!(earlier["cursor"], 0);
    assert_eq!(earlier["pieces"][0]["node"], start);
    assert_ne!(earlier["revision"], updated["revision"]);
    assert_eq!(follower.analysis_status()["status"], "stale");
    let early_search = command(&mut follower, analyze);

    // The publisher cannot replace received moves beyond the visible cursor.
    command(&mut source, json!({"op":"seek", "cursor":1}));
    play(&mut source, first, start);
    let error = follower
        .command(json!({"op":"live_update", "revision":earlier["revision"], "feed":feed(&source, 10, 3)}))
        .unwrap_err();
    assert!(error.to_string().contains("改写"), "{error}");
    assert_eq!(follower.state(), earlier);
    assert_eq!(
        follower.analysis_status()["id"],
        early_search["analysis"]["id"]
    );
    assert_ne!(follower.analysis_status()["status"], "stale");

    let resumed = command(&mut follower, json!({"op":"live_resume"}));
    assert_eq!(resumed["live"]["following_latest"], true);
    assert_eq!(resumed["cursor"], 2);
    assert_eq!(resumed["pieces"][0]["node"], second);
    assert_ne!(resumed["revision"], earlier["revision"]);
    assert_eq!(follower.analysis_status()["status"], "stale");
}

#[test]
fn explicitly_published_cycle_changes_only_the_live_analysis_context() {
    let (source, _) = publisher();
    let mut follower = app();
    for order in [json!([0, 1, 2]), json!([0, 1, 1, 3]), json!([0, 1, 2, 4])] {
        let mut malformed = feed(&source, 1, 1);
        malformed["turn_order"] = order;
        assert!(follower
            .command(json!({"op":"live_start", "revision":0, "feed":malformed}))
            .is_err());
    }
    let with_cycle = |sequence, cycle| {
        let mut fresh = feed(&source, sequence, 0);
        fresh["turn_order"] = cycle;
        fresh
    };
    let initial = command(
        &mut follower,
        json!({"op":"live_start", "feed":with_cycle(1, json!([2,3,0,1]))}),
    );
    assert_eq!(initial["live"]["turn_order"], json!([0, 1, 2, 3]));
    let search = command(
        &mut follower,
        json!({"op":"analysis_start", "root_seat":0, "order":[0,1,2,3],
            "max_depth":2, "node_budget":32}),
    );
    let pulse = command(
        &mut follower,
        json!({"op":"live_update", "feed":with_cycle(2, json!([3,0,1,2]))}),
    );
    assert_eq!(pulse["revision"], initial["revision"]);
    assert_eq!(pulse["live"]["sequence"], 2);
    assert_eq!(follower.analysis_status()["id"], search["analysis"]["id"]);
    assert_ne!(follower.analysis_status()["status"], "stale");

    command(&mut follower, json!({"op":"live_pause"}));
    let paused = command(
        &mut follower,
        json!({"op":"live_update", "feed":with_cycle(3, json!([0,3,2,1]))}),
    );
    assert_eq!(paused["revision"], initial["revision"]);
    assert_eq!(paused["live"]["turn_order"], json!([0, 3, 2, 1]));
    assert_ne!(follower.analysis_status()["status"], "stale");
    let resumed = command(&mut follower, json!({"op":"live_resume"}));
    assert_eq!(resumed["cursor"], paused["cursor"]);
    assert_ne!(resumed["revision"], paused["revision"]);
    assert_eq!(follower.analysis_status()["status"], "stale");

    let changed = command(
        &mut follower,
        json!({"op":"live_update", "feed":with_cycle(4, json!([0,1,2,3]))}),
    );
    assert_ne!(changed["revision"], resumed["revision"]);
    assert_eq!(changed["pieces"], resumed["pieces"]);
}
