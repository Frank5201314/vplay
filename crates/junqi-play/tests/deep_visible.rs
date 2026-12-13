use junqi_core::RulesConfig;
use junqi_engine::open::{
    analyze_with_style, evaluate_with_style, AnalysisDomain, Parameters, SearchStyle,
};
use junqi_info::open::{manual_open_info, ManualObservation};
use junqi_play::{analysis::VisibleDomain, VplayBoard};
use serde::Deserialize;
use std::sync::{atomic::AtomicBool, Arc};

#[derive(Deserialize)]
struct Endgame {
    root_seat: u8,
    analysis_order: [u8; 4],
    max_depth: u8,
    node_budget: u64,
    initial_pieces: Vec<ManualObservation>,
}

#[test]
fn all_six_real_board_candidates_complete_ten_plies_and_replay_legally() {
    let fixture: Endgame = serde_json::from_str(include_str!(
        "../../../tests/fixtures/open-analysis-performance/depth_10_endgame.json"
    ))
    .unwrap();
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
    let landing = board.landing_nodes();
    let board = board.runtime_board();
    let info = manual_open_info(fixture.root_seat, &board, &fixture.initial_pieces).unwrap();
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let params = Parameters {
        root_seat: fixture.root_seat,
        order: fixture.analysis_order,
        seat_teams: rules.seat_teams,
        max_depth: fixture.max_depth,
        node_budget: fixture.node_budget,
    };
    let domain = VisibleDomain::new(board, rules, landing).unwrap();
    let report = analyze_with_style(
        &domain,
        &info,
        params.clone(),
        SearchStyle::Pressure,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "completed");
    assert_eq!(report.completed_depth, 10);
    assert_eq!(report.coverage.root_total, 6);
    assert_eq!(report.coverage.root_evaluated, 6);
    assert_eq!(report.coverage.root_blocked, 0);
    assert!(report.stats.transposition_hits > 0);
    for candidate in report.root_scores {
        assert_eq!(candidate.pv.len(), 10);
        let mut snapshot = info.clone();
        for step in &candidate.pv {
            assert!(domain
                .actions(&snapshot, step.action.seat)
                .unwrap()
                .contains(&step.action));
            snapshot = domain.advance(&snapshot, &step.action).unwrap();
        }
        let (evaluation, _) = evaluate_with_style(
            &domain,
            &snapshot,
            &params,
            params.order[2],
            SearchStyle::Pressure,
        )
        .unwrap();
        assert_eq!(candidate.breakdown, evaluation);
        assert_eq!(candidate.score, evaluation.total);
    }
}
