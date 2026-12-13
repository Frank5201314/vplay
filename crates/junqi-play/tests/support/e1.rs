use junqi_core::{Board, RulesConfig};
use junqi_play::{App, VisualLayout, VplayBoard};
use junqi_sim::{PlacedPiece, PlaySession};
use serde_json::{json, Value};
use std::collections::BTreeSet;

pub struct Snapshot {
    pub name: &'static str,
    pub cursor: usize,
    pub actor: u8,
    pub defeated: u8,
    pub quiet: u16,
    pub pieces: Vec<PlacedPiece>,
}

pub fn board() -> VplayBoard {
    VplayBoard::from_json(include_str!("../../../../data/vplay-board.json")).unwrap()
}

pub fn session(
    board: &Board,
    landing: &BTreeSet<u16>,
    pieces: Vec<PlacedPiece>,
    actor: u8,
    defeated: u8,
) -> PlaySession {
    let mut session = PlaySession::with_policy(
        board.clone(),
        board.clone(),
        RulesConfig::standard(),
        pieces,
        landing.clone(),
        "e1-perft-oracle".to_owned(),
    )
    .unwrap();
    session.set_initial_defeated(defeated).unwrap();
    session.enable_practice(actor).unwrap();
    session
}

fn command(app: &mut App, mut request: Value) -> Value {
    request["revision"] = app.state()["revision"].clone();
    app.command(request).unwrap()
}

pub fn samples() -> Vec<Snapshot> {
    let input = [
        (
            "replay1.jgs",
            &include_bytes!("../../../../materials/jgs-v2/replay1.jgs")[..],
        ),
        (
            "replay2.jgs",
            &include_bytes!("../../../../materials/jgs-v2/replay2.jgs")[..],
        ),
        (
            "replay3.jgs",
            &include_bytes!("../../../../materials/jgs-v2/replay3.jgs")[..],
        ),
    ];
    let mut snapshots = Vec::new();
    let layout =
        VisualLayout::from_json(include_str!("../../../../data/board-layout.json")).unwrap();
    for (name, bytes) in input {
        let mut app = App::with_board_v3(board(), layout.clone()).unwrap();
        let imported = command(
            &mut app,
            json!({"op":"import_jgs","name":name,"bytes":bytes}),
        );
        command(&mut app, json!({"op":"dark_view","perspective":null}));
        let last_before_move = imported["history"].as_array().unwrap().len() - 1;
        assert!(last_before_move >= 6, "{name}");
        for step in 0..7 {
            let cursor = last_before_move * step / 6;
            let state = command(&mut app, json!({"op":"seek","cursor":cursor}));
            let actor = state["history"][cursor]["seat"].as_u64().unwrap();
            let defeated = state["defeated"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .fold(0, |mask, (seat, value)| {
                    mask | (u8::from(value.as_bool().unwrap()) << seat)
                });
            let quiet = state["effects"].as_array().unwrap()[..cursor]
                .iter()
                .rev()
                .take_while(|effect| effect["battle"].is_null())
                .count();
            let pieces = state["pieces"]
                .as_array()
                .unwrap()
                .iter()
                .map(|piece| {
                    serde_json::from_value(json!({
                        "node":piece["node"],"seat":piece["seat"],"piece":piece["piece"]
                    }))
                    .unwrap()
                })
                .collect();
            snapshots.push(Snapshot {
                name,
                cursor,
                actor: u8::try_from(actor).unwrap(),
                defeated,
                quiet: u16::try_from(quiet).unwrap(),
                pieces,
            });
        }
    }
    snapshots
}

pub fn old_perft(session: &mut PlaySession, depth: u32, quiet: u16) -> u64 {
    if depth == 0 {
        return 1;
    }
    if quiet >= RulesConfig::standard().no_capture_draw_steps {
        return 0;
    }
    let Some(actor) = session.practice_status().unwrap().active_seat else {
        return 0;
    };
    let mut moves: Vec<_> = session
        .legal_moves(actor)
        .unwrap()
        .into_iter()
        .map(|m| (m.from, m.to))
        .collect();
    moves.sort_unstable();
    moves.dedup();
    if depth == 1 {
        return moves.len() as u64;
    }
    let cursor = session.cursor();
    moves
        .into_iter()
        .map(|(from, to)| {
            let played = session.play(actor, from, to).unwrap();
            let next_quiet = if played.battle.is_some() {
                0
            } else {
                quiet + 1
            };
            let count = old_perft(session, depth - 1, next_quiet);
            session.seek(cursor).unwrap();
            count
        })
        .sum()
}
