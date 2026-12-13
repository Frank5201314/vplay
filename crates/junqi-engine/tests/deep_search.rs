//! The cyclic test position has many transpositions and admits an exhaustive
//! minimax oracle through ten plies. Its legal routes are deterministic.
use junqi_core::{movegen::MoveKind, Piece, RuleError};
use junqi_engine::open::{
    analyze_with_control, analyze_with_style, Action, AnalysisDomain, MobilityFeatures, Parameters,
    SearchControl, SearchStyle,
};
use junqi_info::{InfoState, KnownToken};
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

struct Cyclic;

#[test]
fn expired_time_budget_does_not_invent_a_completed_iteration() {
    let report = analyze_with_control(
        &Cyclic,
        &position(0),
        Parameters {
            root_seat: 0,
            order: [0, 1, 2, 3],
            seat_teams: [0, 1, 0, 1],
            max_depth: 4,
            node_budget: 1000,
        },
        SearchStyle::Pressure,
        SearchControl {
            time_limit: Some(Duration::ZERO),
            initial_quiet_plies: 0,
        },
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "time_exhausted");
    assert_eq!(report.completed_depth, 0);
    assert_eq!(report.stats.search_nodes, 0);
    assert!(report.candidates.is_empty());
}

fn position(node: u16) -> InfoState {
    let mut info = InfoState::new(0).unwrap();
    info.own.push(KnownToken {
        token_id: 32768,
        owner_seat: 0,
        initial_slot: 255,
        node,
        moved: false,
        entered_hq: false,
        piece: Piece::Division,
        captured: false,
    });
    info
}

fn destinations(node: u16, seat: u8) -> [u16; 2] {
    [(node + 1) % 7, (node + 2 + u16::from(seat)) % 7]
}

fn control(node: u16, seat: u8) -> i32 {
    (i32::from(node) * (i32::from(seat) + 2)) % 13
}

fn exhaustive(node: u16, seat: u8, depth: u8) -> i32 {
    if depth == 0 {
        return 600 + 5 * control(node, seat);
    }
    let values =
        destinations(node, seat).map(|target| exhaustive(target, (seat + 1) % 4, depth - 1));
    if seat.is_multiple_of(2) {
        values[0].max(values[1])
    } else {
        values[0].min(values[1])
    }
}

impl AnalysisDomain for Cyclic {
    fn validate(&self, _: &InfoState) -> Result<(), RuleError> {
        Ok(())
    }

    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        let from = info.own[0].node;
        Ok(destinations(from, seat)
            .into_iter()
            .map(|to| Action {
                seat,
                from,
                to,
                kind: MoveKind::Road,
                path: vec![from, to],
            })
            .collect())
    }

    fn immediate_gain(&self, _: &InfoState, _: &Action) -> Result<i32, RuleError> {
        Ok(0)
    }

    fn advance(&self, _: &InfoState, action: &Action) -> Result<InfoState, RuleError> {
        Ok(position(action.to))
    }

    fn mobility(&self, _: &InfoState, _: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures::default())
    }

    fn enhanced_mobility(
        &self,
        info: &InfoState,
        _: u8,
        seat: u8,
    ) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures {
            center_control: control(info.own[0].node, seat),
            ..Default::default()
        })
    }
}

#[test]
fn depth_ten_matches_exhaustive_value_for_every_root_and_its_verified_line() {
    let report = analyze_with_style(
        &Cyclic,
        &position(0),
        Parameters {
            root_seat: 0,
            order: [0, 1, 2, 3],
            seat_teams: [0, 1, 0, 1],
            max_depth: 10,
            node_budget: 200_000,
        },
        SearchStyle::Pressure,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "completed");
    assert_eq!(report.completed_depth, 10);
    assert_eq!(report.coverage.root_evaluated, 2);
    assert!(report.stats.transposition_hits > 0);
    for candidate in report.root_scores {
        assert_eq!(candidate.score, exhaustive(candidate.action.to, 1, 9));
        assert_eq!(candidate.pv.len(), 10);
        let mut node = 0;
        for (ply, pv) in candidate.pv.iter().enumerate() {
            let seat = (ply % 4) as u8;
            assert_eq!(pv.action.from, node);
            assert_eq!(pv.action.seat, seat);
            assert!(destinations(node, seat).contains(&pv.action.to));
            assert_eq!(pv.action.path, vec![node, pv.action.to]);
            node = pv.action.to;
        }
        assert_eq!(candidate.score, 600 + 5 * control(node, 2));
    }
}

#[test]
fn depth_four_transpositions_match_exhaustive_search_and_repeat_exactly() {
    let depth = 4;
    let run = || {
        analyze_with_style(
            &Cyclic,
            &position(0),
            Parameters {
                root_seat: 0,
                order: [0, 1, 2, 3],
                seat_teams: [0, 1, 0, 1],
                max_depth: depth,
                node_budget: 20_000,
            },
            SearchStyle::Pressure,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .unwrap()
    };

    let first = run();
    assert_eq!(first.status, "completed");
    assert_eq!(first.completed_depth, depth);
    assert_eq!(first.root_scores.len(), 2);
    assert!(first.blocked.is_empty());
    for candidate in &first.root_scores {
        assert_eq!(
            candidate.score,
            exhaustive(candidate.action.to, 1, depth - 1)
        );
        assert_eq!(candidate.pv.len(), usize::from(depth));
    }
    assert!(
        first.stats.transposition_hits > 0,
        "depth four never reused a position"
    );

    let second = run();
    assert_eq!(second.completed_depth, first.completed_depth);
    assert_eq!(second.candidates, first.candidates);
    assert_eq!(second.root_scores, first.root_scores);
    assert_eq!(second.stats, first.stats);
}
