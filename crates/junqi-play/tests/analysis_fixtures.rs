//! A0: independently fixed tactical contracts, written before the search implementation.
use junqi_core::{BattleResult, Board, Piece, RulesConfig};
use junqi_play::VisualLayout;
use junqi_sim::{PlacedPiece, PlaySession};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn fixtures() -> Vec<Value> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/open-analysis");
    (1..=10)
        .map(|i| {
            let path = root.join(format!("f{i:02}.json"));
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
        })
        .collect()
}
fn session(f: &Value) -> PlaySession {
    let source = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
    let pieces: Vec<PlacedPiece> = serde_json::from_value(f["initial_pieces"].clone()).unwrap();
    PlaySession::with_policy(
        source.clone(),
        layout.runtime_board(&source).unwrap(),
        RulesConfig {
            allow_multiple_arcs: false,
            ..RulesConfig::default()
        },
        pieces,
        layout.landing_nodes(),
        "vplay-0.1.1-129-v1".into(),
    )
    .unwrap()
}
fn value(piece: Piece) -> i32 {
    match piece {
        Piece::Commander => 1000,
        Piece::General => 800,
        Piece::Division => 600,
        Piece::Brigade => 450,
        Piece::Regiment => 320,
        Piece::Battalion => 240,
        Piece::Company => 180,
        Piece::Platoon => 130,
        Piece::Engineer => 200,
        Piece::Bomb => 500,
        Piece::Mine => 250,
        Piece::Flag => 0,
    }
}
fn material(s: &PlaySession) -> i32 {
    s.position()
        .pieces()
        .iter()
        .map(|p| value(p.piece) * if p.seat % 2 == 0 { 1 } else { -1 })
        .sum()
}
fn feature_sets(s: &PlaySession) -> Value {
    use junqi_core::{movegen::MoveKind, NodeKind};
    let occupied: BTreeSet<_> = s.position().pieces().iter().map(|p| p.node).collect();
    let mut all = [
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
        BTreeSet::new(),
    ];
    let mut rail = [BTreeSet::new(), BTreeSet::new()];
    for seat in 0..4 {
        for m in s.legal_moves(seat).unwrap() {
            if !occupied.contains(&m.to) {
                if s.board().node(m.to).unwrap().kind != NodeKind::Headquarters {
                    all[seat as usize].insert(m.to);
                }
                if m.kind == MoveKind::Rail {
                    rail[(seat % 2) as usize].insert(m.to);
                }
            }
        }
    }
    let common: [Vec<u16>; 2] = [
        all[0].intersection(&all[2]).copied().collect(),
        all[1].intersection(&all[3]).copied().collect(),
    ];
    let mut camps = [0, 0];
    for p in s.position().pieces() {
        if s.board().node(p.node).unwrap().kind == NodeKind::Camp {
            camps[(p.seat % 2) as usize] += 1;
        }
    }
    serde_json::json!({"rail_empty_by_team":rail,"common_empty_by_team":common,"camp_count_by_team":camps,
      "R":rail[0].len() as i32-rail[1].len() as i32,"C":common[0].len() as i32-common[1].len() as i32,"K":camps[0]-camps[1]})
}
#[test]
fn f10_literal_reachable_sets_are_locked_independently_of_any_engine_evaluator() {
    let fs = fixtures();
    for snapshot in fs[9]["feature_snapshots"].as_array().unwrap() {
        let mut s = session(&fs[9]);
        for a in snapshot["after_actions"].as_array().unwrap() {
            s.play(
                a["seat"].as_u64().unwrap() as u8,
                a["from"].as_u64().unwrap() as u16,
                a["to"].as_u64().unwrap() as u16,
            )
            .unwrap();
        }
        assert_eq!(feature_sets(&s), snapshot["expected"]);
    }
}
#[test]
fn ten_prelocked_positions_have_valid_coordinates_and_four_explicit_active_seats() {
    for f in fixtures() {
        assert_eq!(f["schema_version"], 1, "{}", f["id"]);
        assert_eq!(f["analysis_order"], serde_json::json!([0, 1, 2, 3]));
        assert_eq!(f["root_seat"], 0);
        let s = session(&f);
        for seat in 0..4 {
            assert!(
                !s.legal_moves(seat).unwrap().is_empty(),
                "{} seat {seat}",
                f["id"]
            );
        }
        for (id, xy) in f["node_coordinates"].as_object().unwrap() {
            let node = s.board().node(id.parse().unwrap()).unwrap();
            assert_eq!(
                xy,
                &serde_json::json!([node.x, node.y]),
                "{} node {id}",
                f["id"]
            );
        }
        for group in ["acceptable_actions", "forbidden_actions"] {
            for a in f["expected"][group].as_array().unwrap() {
                assert!(
                    s.legal_moves(0).unwrap().iter().any(|m| {
                        m.from as u64 == a["from"].as_u64().unwrap()
                            && m.to as u64 == a["to"].as_u64().unwrap()
                    }),
                    "{} {group}: {a}",
                    f["id"]
                );
            }
        }
    }
}
#[test]
fn every_locked_tactical_line_has_real_rust_battles_and_hand_calculated_material_changes() {
    for f in fixtures() {
        for witness in f["witnesses"].as_array().unwrap() {
            let mut s = session(&f);
            let initial = material(&s);
            for (ply, a) in witness["actions"].as_array().unwrap().iter().enumerate() {
                let seat = a["seat"].as_u64().unwrap() as u8;
                assert_eq!(seat as u64, f["analysis_order"][ply % 4].as_u64().unwrap());
                let before = material(&s);
                let effect = s
                    .play(
                        seat,
                        a["from"].as_u64().unwrap() as u16,
                        a["to"].as_u64().unwrap() as u16,
                    )
                    .unwrap_or_else(|e| panic!("{} {} ply {ply}: {e}", f["id"], witness["label"]));
                let expected: Option<BattleResult> =
                    serde_json::from_value(a["battle"].clone()).unwrap();
                assert_eq!(
                    effect.battle, expected,
                    "{} {} ply {ply}",
                    f["id"], witness["label"]
                );
                assert_eq!(
                    material(&s) - before,
                    a["material_delta"].as_i64().unwrap() as i32,
                    "{} {} ply {ply}",
                    f["id"],
                    witness["label"]
                );
            }
            assert_eq!(
                material(&s) - initial,
                witness["total_material_delta"].as_i64().unwrap() as i32,
                "{} {}",
                f["id"],
                witness["label"]
            );
            if let Some(a) = witness.get("forbidden_followup") {
                assert!(
                    !s.legal_moves(a["seat"].as_u64().unwrap() as u8)
                        .unwrap()
                        .iter()
                        .any(|m| m.from as u64 == a["from"].as_u64().unwrap()
                            && m.to as u64 == a["to"].as_u64().unwrap()),
                    "{} {} forbidden followup {a}",
                    f["id"],
                    witness["label"]
                );
            }
        }
    }
}
