use junqi_core::{Piece, RulesConfig};
use junqi_engine::open::{analyze, analyze_with_style, AnalysisDomain, Parameters, SearchStyle};
use junqi_info::open::{manual_open_info, ManualObservation};
use junqi_play::{analysis::VisibleDomain, VplayBoard};
use std::sync::{atomic::AtomicBool, Arc};

#[test]
fn pressure_search_finds_a_quiet_move_creating_two_confirmed_rail_threats() {
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
    let runtime = board.runtime_board();
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let domain = VisibleDomain::new(runtime.clone(), rules, board.landing_nodes()).unwrap();
    let observations = [
        (0, 12, Piece::General),
        (1, 5, Piece::Division),
        (1, 9, Piece::Brigade),
        (2, 132, Piece::Platoon),
        (3, 66, Piece::Company),
    ]
    .map(|(seat, node, piece)| ManualObservation {
        seat,
        node,
        piece,
        entered_hq: false,
        moved: false,
    });
    let initial = manual_open_info(0, &runtime, &observations).unwrap();
    let parameters = Parameters {
        root_seat: 0,
        order: [0, 1, 2, 3],
        seat_teams: [0, 1, 0, 1],
        max_depth: 1,
        node_budget: 1_000,
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let classic = analyze(
        &domain,
        &initial,
        parameters.clone(),
        cancel.clone(),
        |_| {},
    )
    .unwrap();
    let pressure = analyze_with_style(
        &domain,
        &initial,
        parameters,
        SearchStyle::Pressure,
        cancel,
        |_| {},
    )
    .unwrap();
    let recommended = &pressure.candidates[0];
    // Quiescence resolves the opponent's losing recapture below the horizon,
    // so the classic style now reaches the same quiet move: 12->7 invites
    // 9->7, and a Brigade (450) cannot take a General (800). The static leaf
    // could not see that swing. The pressure style still adds the threat
    // term on top, which is what the remaining assertions check.
    assert_eq!(classic.candidates[0].action.to, 7);
    assert!(classic.candidates[0]
        .pv
        .iter()
        .any(|step| step.action.from == 9 && step.action.to == 7));
    assert!(classic.candidates[0].score > 0);
    assert_eq!((recommended.action.from, recommended.action.to), (12, 7));
    assert_eq!(recommended.immediate_gain, 0);
    assert!(recommended.breakdown.tactical_pressure > 0);
    let after = domain.advance(&initial, &recommended.action).unwrap();
    for (target, gain) in [(5, 600), (9, 450)] {
        let contact = domain
            .actions(&after, 0)
            .unwrap()
            .into_iter()
            .find(|action| action.from == 7 && action.to == target)
            .unwrap();
        assert_eq!(domain.immediate_gain(&after, &contact).unwrap(), gain);
    }
}
