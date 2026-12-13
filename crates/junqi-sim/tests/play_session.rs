use junqi_core::{Board, Piece, RulesConfig};
use junqi_sim::{PlacedPiece, PlaySession};
use serde_json::json;
use std::collections::BTreeSet;
fn board() -> Board {
    Board::from_json(include_str!("../../../data/board.json")).unwrap()
}
fn id(b: &Board, x: i32, y: i32) -> u16 {
    b.nodes.iter().find(|n| n.x == x && n.y == y).unwrap().id
}
fn session() -> PlaySession {
    let b = board();
    let pieces = vec![
        PlacedPiece {
            node: id(&b, 6, 4),
            seat: 0,
            piece: Piece::General,
        },
        PlacedPiece {
            node: id(&b, 6, 5),
            seat: 1,
            piece: Piece::Company,
        },
    ];
    PlaySession::new(b, RulesConfig::provisional_v1(), pieces).unwrap()
}
#[test]
fn capture_undo_redo_reset_and_branch_are_consistent() {
    let b = board();
    let mut s = session();
    let initial = s.position().clone();
    s.play(0, id(&b, 6, 4), id(&b, 6, 5)).unwrap();
    let captured = s.position().clone();
    s.seek(0).unwrap();
    assert_eq!(s.position(), &initial);
    s.seek(1).unwrap();
    assert_eq!(s.position(), &captured);
    s.seek(0).unwrap();
    s.play(0, id(&b, 6, 4), id(&b, 6, 3)).unwrap();
    assert_eq!(s.history().len(), 1);
    assert_eq!(s.history()[0].to, id(&b, 6, 3));
    s.reset();
    assert_eq!(s.position(), &initial);
    assert!(s.history().is_empty());
}
#[test]
fn save_load_replays_all_history_even_after_cursor_and_rejects_tampering() {
    let b = board();
    let mut s = session();
    s.play(0, id(&b, 6, 4), id(&b, 6, 5)).unwrap();
    s.seek(0).unwrap();
    let data = s.save_json().unwrap();
    let loaded = PlaySession::load_json(b.clone(), &data).unwrap();
    assert_eq!(s.save_json().unwrap(), loaded.save_json().unwrap());
    let mut v: serde_json::Value = serde_json::from_str(&data).unwrap();
    v["actions"][0]["to"] = 65535.into();
    assert!(PlaySession::load_json(b.clone(), &v.to_string()).is_err());
    v = serde_json::from_str(&data).unwrap();
    v["board"]["nodes"][0]["x"] = 999.into();
    assert!(PlaySession::load_json(b.clone(), &v.to_string()).is_err());
    v = serde_json::from_str(&data).unwrap();
    v["experimental_rules_accepted"] = false.into();
    assert!(PlaySession::load_json(b.clone(), &v.to_string()).is_err());
    v = serde_json::from_str(&data).unwrap();
    v["schema_version"] = 99.into();
    assert!(PlaySession::load_json(b, &v.to_string()).is_err());
}

#[test]
fn versioned_policy_checks_board_and_profile_and_migrates_both_legacy_save_versions() {
    let legacy_board = board();
    let board_v3 = json!({"board_version": 3, "purpose": "test board"});
    let landing: BTreeSet<_> = legacy_board.nodes.iter().map(|node| node.id).collect();
    let profile = "test-profile";
    let start = || {
        PlaySession::with_policy(
            legacy_board.clone(),
            legacy_board.clone(),
            RulesConfig::provisional_v1(),
            vec![PlacedPiece {
                node: id(&legacy_board, 6, 4),
                seat: 0,
                piece: Piece::General,
            }],
            landing.clone(),
            profile.into(),
        )
        .unwrap()
    };
    let load = |value: &serde_json::Value| {
        PlaySession::load_versioned_with_policy(
            legacy_board.clone(),
            landing.clone(),
            profile.into(),
            &board_v3,
            3,
            &legacy_board,
            &value.to_string(),
        )
    };
    let mut original = start();
    original
        .play(0, id(&legacy_board, 6, 4), id(&legacy_board, 6, 3))
        .unwrap();
    original.seek(0).unwrap();
    let versioned = original.save_versioned(&board_v3, 3).unwrap();
    let current: serde_json::Value = serde_json::from_str(&versioned).unwrap();
    assert_eq!(current["save_version"], 3);
    assert_eq!(current["board_version"], 3);
    assert_eq!(current["board"], board_v3);
    assert!(current.get("schema_version").is_none());
    let old_v2: serde_json::Value = serde_json::from_str(&original.save_json().unwrap()).unwrap();
    let mut old_v1 = old_v2.clone();
    old_v1["schema_version"] = 1.into();
    old_v1.as_object_mut().unwrap().remove("play_profile");
    for saved in [&current, &old_v2, &old_v1] {
        let loaded = load(saved).unwrap();
        assert_eq!(loaded.cursor(), 0);
        assert_eq!(loaded.history(), original.history());
        assert_eq!(loaded.effects(), original.effects());
        assert_eq!(loaded.save_versioned(&board_v3, 3).unwrap(), versioned);
    }
    for (key, value) in [
        ("save_version", json!(999)),
        ("board_version", json!(999)),
        ("board", json!({"board_version": 3, "purpose": "other"})),
        ("schema_version", json!(2)),
        ("play_profile", json!("other")),
        ("actions", json!([{"seat": 0, "from": 26, "to": 65535}])),
    ] {
        let mut tampered = current.clone();
        tampered[key] = value;
        assert!(load(&tampered).is_err(), "tampering accepted for {key}");
    }
    let mut unrelated_legacy = old_v2;
    unrelated_legacy["board"]["nodes"][0]["x"] = 9.into();
    assert!(load(&unrelated_legacy).is_err());
}

#[test]
fn practice_eliminates_immobile_seats_and_restores_turns_across_replay_and_save() {
    let b = board();
    let rules = RulesConfig {
        defeated_pieces_remain: Some(false),
        no_capture_draw_steps: 2,
        ..RulesConfig::provisional_v1()
    };
    let pieces = vec![
        PlacedPiece {
            node: id(&b, 6, 4),
            seat: 0,
            piece: Piece::General,
        },
        PlacedPiece {
            node: id(&b, 7, 0),
            seat: 1,
            piece: Piece::Flag,
        },
        PlacedPiece {
            node: id(&b, 0, 6),
            seat: 2,
            piece: Piece::Mine,
        },
        PlacedPiece {
            node: id(&b, 2, 8),
            seat: 3,
            piece: Piece::General,
        },
    ];
    let mut s = PlaySession::new(b.clone(), rules, pieces).unwrap();
    s.enable_practice(0).unwrap();
    assert_eq!(s.practice_status().unwrap().active_seat, Some(0));
    assert!(s.play(3, id(&b, 2, 8), id(&b, 2, 7)).is_err());
    s.play(0, id(&b, 6, 4), id(&b, 6, 3)).unwrap();
    assert_eq!(s.practice_status().unwrap().active_seat, Some(3));
    assert_eq!(s.position().defeated(), [false, true, true, false]);
    assert_eq!(s.effects()[0].defeated, [false, true, true, false]);
    s.play(3, id(&b, 2, 8), id(&b, 2, 7)).unwrap();
    let final_status = s.practice_status().unwrap();
    assert!(final_status.finished);
    assert_eq!(final_status.winner_team, None);
    assert_eq!(final_status.quiet_plies, 2);
    assert!(s.play(0, id(&b, 6, 3), id(&b, 6, 4)).is_err());
    s.seek(1).unwrap();
    let saved = s.save_json().unwrap();
    let mut loaded = PlaySession::load_json(b, &saved).unwrap();
    assert_eq!(loaded.practice_status().unwrap().active_seat, Some(3));
    assert_eq!(loaded.position(), s.position());
    loaded.seek(2).unwrap();
    assert_eq!(loaded.practice_status(), Some(final_status));
    loaded.seek(0).unwrap();
    assert_eq!(loaded.practice_status().unwrap().active_seat, Some(0));
    assert_eq!(loaded.position().defeated(), [false; 4]);
    loaded.reset();
    assert!(loaded.practice_status_at(1).is_none());
}

#[test]
fn practice_branch_preserves_previous_elimination_and_rejects_unconfirmed_turns() {
    let b = board();
    let mut rules = RulesConfig {
        defeated_pieces_remain: Some(false),
        ..RulesConfig::provisional_v1()
    };
    let pieces = vec![
        PlacedPiece {
            node: id(&b, 6, 4),
            seat: 0,
            piece: Piece::General,
        },
        PlacedPiece {
            node: id(&b, 2, 8),
            seat: 3,
            piece: Piece::General,
        },
    ];
    rules.turn_direction = junqi_core::TurnDirection::Unconfirmed;
    let mut s = PlaySession::new(b.clone(), rules, pieces.clone()).unwrap();
    assert_eq!(
        s.enable_practice(0),
        Err(junqi_core::RuleError::UnresolvedRule("turn_direction"))
    );
    assert!(s.practice_status().is_none());
    let mut s = PlaySession::new(
        b.clone(),
        RulesConfig {
            defeated_pieces_remain: Some(false),
            ..RulesConfig::provisional_v1()
        },
        pieces,
    )
    .unwrap();
    s.set_initial_defeated(0b0110).unwrap();
    s.enable_practice(1).unwrap();
    assert_eq!(s.practice_status().unwrap().active_seat, Some(3));
    assert_eq!(
        s.position_at(0).unwrap().defeated(),
        [false, true, true, false]
    );
    let saved = s.save_json().unwrap();
    let loaded = PlaySession::load_json(b, &saved).unwrap();
    assert_eq!(loaded.save_json().unwrap(), saved);
}
