use junqi_core::{Board, Piece, RulesConfig};
use junqi_engine::dark::{analyze, DarkParameters, TokenConstraint};
use junqi_info::{
    open::{manual_open_info, ManualObservation},
    InfoState,
};
use std::collections::BTreeSet;

fn fixture() -> (Board, BTreeSet<u16>, RulesConfig, InfoState) {
    let board = Board::from_json(include_str!("../../../data/board.json")).unwrap();
    let landing = board
        .nodes
        .iter()
        .filter(|node| {
            node.seat.is_some() || [36, 38, 40, 70, 72, 74, 104, 106, 108].contains(&node.id)
        })
        .map(|node| node.id)
        .collect();
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::provisional_v1()
    };
    let mut info = manual_open_info(
        0,
        &board,
        &[
            ManualObservation {
                node: 7,
                seat: 0,
                piece: Piece::Division,
                moved: true,
                entered_hq: false,
            },
            ManualObservation {
                node: 8,
                seat: 1,
                piece: Piece::Platoon,
                moved: true,
                entered_hq: false,
            },
        ],
    )
    .unwrap();
    info.opponents[0].known = None;
    (board, landing, rules, info)
}

fn params(reply_seat: Option<u8>) -> DarkParameters {
    DarkParameters {
        samples: 16,
        seed: 5634,
        reply_seat,
    }
}

#[test]
fn infantry_threat_mark_changes_the_recommended_move() {
    let (board, landing, rules, info) = fixture();
    let token_id = info.opponents[0].token_id;
    let weak = TokenConstraint {
        token_id,
        pieces: vec![Piece::Platoon],
    };
    let strong = TokenConstraint {
        token_id,
        pieces: vec![Piece::Commander, Piece::General],
    };

    let attack = analyze(&board, &landing, &info, &rules, &params(None), &[weak]).unwrap();
    assert_eq!(
        (
            attack.candidates[0].action.from,
            attack.candidates[0].action.to
        ),
        (7, 8)
    );
    assert_eq!(attack.candidates[0].mean_gain, 130.0);

    let retreat = analyze(&board, &landing, &info, &rules, &params(None), &[strong]).unwrap();
    assert_ne!(retreat.candidates[0].action.to, 8);
    let attempt = retreat
        .candidates
        .iter()
        .find(|c| c.action.to == 8)
        .unwrap();
    assert_eq!(attempt.mean_gain, -600.0);
    assert_eq!(attempt.loss_fraction, 1.0);
    assert_eq!(attempt.mover_lost_fraction, 1.0);
    assert_eq!(info.opponents[0].known, None);
}

#[test]
fn marked_general_can_recapture_piece_after_a_profitable_contact() {
    let (board, landing, rules, mut info) = fixture();
    info.opponents[0].known = Some(Piece::Platoon);
    let mut threat = info.opponents[0].clone();
    threat.token_id += 1;
    threat.known = None;
    threat.node = 9;
    let token_id = threat.token_id;
    info.opponents.push(threat);

    let report = analyze(
        &board,
        &landing,
        &info,
        &rules,
        &params(Some(1)),
        &[TokenConstraint {
            token_id,
            pieces: vec![Piece::General],
        }],
    )
    .unwrap();
    let attempt = report.candidates.iter().find(|c| c.action.to == 8).unwrap();
    assert_eq!(attempt.mean_gain, 130.0);
    assert_eq!(attempt.mean_after_reply, -470.0);
    assert_eq!(attempt.worst_gain, -470);
    assert_eq!(attempt.mover_lost_fraction, 1.0);
    let reply = attempt.common_reply.as_ref().unwrap();
    assert_eq!((reply.seat, reply.from, reply.to), (1, 9, 8));
    assert_eq!(reply.sample_fraction, 1.0);
}

#[test]
fn marking_two_enemy_pieces_as_the_only_commander_is_inconsistent() {
    let (board, landing, rules, mut info) = fixture();
    let initial = &mut info.opponents[0];
    initial.known = Some(Piece::Commander);
    let mut another = initial.clone();
    another.token_id += 1;
    another.node = 9;
    another.known = None;
    let token_id = another.token_id;
    info.opponents.push(another);

    let error = analyze(
        &board,
        &landing,
        &info,
        &rules,
        &params(None),
        &[TokenConstraint {
            token_id,
            pieces: vec![Piece::Commander],
        }],
    )
    .unwrap_err();
    assert!(error.to_string().contains("no consistent world"));
}

#[test]
fn full_hidden_opening_is_seeded_and_reports_real_work() {
    use junqi_core::{event::Event, Layout, CAMP_INDICES};
    use std::time::Instant;

    let (board, landing, rules, _) = fixture();
    let mut cells = [None; 30];
    for (slot, piece) in [
        (5, Piece::Bomb),
        (7, Piece::Bomb),
        (20, Piece::Mine),
        (21, Piece::Mine),
        (25, Piece::Mine),
        (26, Piece::Flag),
    ] {
        cells[slot] = Some(piece);
    }
    let mut ranks = Piece::ALL
        .into_iter()
        .filter(|p| !matches!(p, Piece::Bomb | Piece::Mine | Piece::Flag))
        .flat_map(|p| std::iter::repeat_n(p, usize::from(p.standard_count())));
    for (slot, cell) in cells.iter_mut().enumerate() {
        if cell.is_none() && !CAMP_INDICES.contains(&slot) {
            *cell = ranks.next();
        }
    }
    assert!(ranks.next().is_none());
    let events: Vec<_> = (0..4)
        .map(|seat| Event::Setup {
            protocol_version: 1,
            seat,
            layout: Layout { cells },
        })
        .collect();
    let info = InfoState::from_events(0, &board, &rules, &events).unwrap();
    assert_eq!(info.opponents.len(), 75);
    assert!(info.opponents.iter().all(|token| token.known.is_none()));

    let params = DarkParameters {
        samples: 32,
        seed: 5634,
        reply_seat: Some(1),
    };
    let started = Instant::now();
    let report = analyze(&board, &landing, &info, &rules, &params, &[]).unwrap();
    let duration = started.elapsed();
    println!(
        "32 四暗样本，{} 候选，{} 次生成走法、{} 次战斗检查，{duration:?}",
        report.candidates.len(),
        report.movegen_calls,
        report.contact_evaluations
    );
    assert!(!report.partial_snapshot);
    assert!(report.effective_samples > 0.0 && report.effective_samples <= 32.0 + 1e-8);
    assert!(!report.candidates.is_empty());
    assert_eq!(
        report.movegen_calls,
        1 + u64::from(params.samples) * report.candidates.len() as u64
    );
    assert_eq!(
        report,
        analyze(&board, &landing, &info, &rules, &params, &[]).unwrap()
    );
}

#[test]
fn flag_capture_with_a_live_mine_obeys_the_rule_setting() {
    let (board, landing, mut rules, _) = fixture();
    let info = manual_open_info(
        0,
        &board,
        &[
            ManualObservation {
                node: 8,
                seat: 0,
                piece: Piece::Division,
                moved: true,
                entered_hq: false,
            },
            ManualObservation {
                node: 3,
                seat: 1,
                piece: Piece::Flag,
                moved: false,
                entered_hq: false,
            },
            ManualObservation {
                node: 9,
                seat: 1,
                piece: Piece::Mine,
                moved: false,
                entered_hq: false,
            },
        ],
    )
    .unwrap();

    for setting in [None, Some(true), Some(false)] {
        rules.flag_capture_requires_cleared_mines = setting;
        let report = analyze(&board, &landing, &info, &rules, &params(None), &[]).unwrap();
        let attempt = report.candidates.iter().find(|c| c.action.to == 3).unwrap();
        if setting == Some(false) {
            assert_eq!(attempt.flag_capture_fraction, 1.0);
            assert_eq!(attempt.scored_fraction, 1.0);
            assert!(attempt.score.is_some());
        } else {
            assert_eq!(attempt.scored_fraction, 0.0);
            assert_eq!(attempt.score, None);
        }
    }
}

#[test]
fn any_enemy_reply_finds_the_counter_by_the_other_opponent() {
    use junqi_engine::dark::{analyze_with_reply_scope, ReplyScope};
    let (board, landing, rules, _) = fixture();
    let info = manual_open_info(
        0,
        &board,
        &[
            ManualObservation {
                node: 7,
                seat: 0,
                piece: Piece::Division,
                moved: true,
                entered_hq: false,
            },
            ManualObservation {
                node: 8,
                seat: 1,
                piece: Piece::Platoon,
                moved: true,
                entered_hq: false,
            },
            ManualObservation {
                node: 9,
                seat: 3,
                piece: Piece::General,
                moved: true,
                entered_hq: false,
            },
        ],
    )
    .unwrap();
    let seated = analyze(&board, &landing, &info, &rules, &params(Some(1)), &[]).unwrap();
    let broad = analyze_with_reply_scope(
        &board,
        &landing,
        &info,
        &rules,
        &params(None),
        &[],
        ReplyScope::AnyOpponent,
    )
    .unwrap();
    let chosen = seated.candidates.iter().find(|c| c.action.to == 8).unwrap();
    let cautious = broad.candidates.iter().find(|c| c.action.to == 8).unwrap();
    assert_eq!(chosen.mean_after_reply, 130.0);
    assert_eq!(cautious.mean_after_reply, -470.0);
    assert_eq!(cautious.mover_lost_fraction, 1.0);
    assert!(broad.movegen_calls > seated.movegen_calls);
}
