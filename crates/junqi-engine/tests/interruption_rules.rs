//! Independently reviewed counterexamples: a budget/stop must not hide a rule
//! error already observed while ordering or exploring a deeper iteration.
use junqi_core::{movegen::MoveKind, Piece, RuleError};
use junqi_engine::open::*;
use junqi_info::{InfoState, KnownToken, OppToken};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
struct Pending {
    at_root: bool,
}
fn state(node: u16) -> InfoState {
    let mut s = InfoState::new(0).unwrap();
    s.own.push(KnownToken {
        token_id: 32768,
        owner_seat: 0,
        initial_slot: 255,
        node,
        moved: false,
        entered_hq: false,
        piece: Piece::Engineer,
        captured: false,
    });
    s
}
impl AnalysisDomain for Pending {
    fn validate(&self, _: &InfoState) -> Result<(), RuleError> {
        Ok(())
    }
    fn actions(&self, s: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        let from = s.own[0].node;
        let targets = match from {
            0 => vec![1, 2],
            1 => vec![3, 4],
            2 => vec![5, 6],
            _ => vec![],
        };
        Ok(targets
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
    fn immediate_gain(&self, _: &InfoState, a: &Action) -> Result<i32, RuleError> {
        if a.to == if self.at_root { 2 } else { 4 } {
            Err(RuleError::UnresolvedRule("observed_pending"))
        } else {
            Ok(0)
        }
    }
    fn advance(&self, _: &InfoState, a: &Action) -> Result<InfoState, RuleError> {
        Ok(state(a.to))
    }
    fn mobility(&self, _: &InfoState, _: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures::default())
    }
}
fn p(budget: u64) -> Parameters {
    Parameters {
        root_seat: 0,
        order: [0, 1, 2, 3],
        seat_teams: [0, 1, 0, 1],
        max_depth: 2,
        node_budget: budget,
    }
}
fn assert_withdrawn(r: &Report) {
    assert_eq!(r.completed_depth, 0);
    assert!(r.candidates.is_empty());
    assert!(r.root_scores.is_empty());
    assert!(r.blocked.iter().any(|b| b.field == "observed_pending"));
    assert!(r.stats.blocked_branches > 0);
}
#[test]
fn budget_after_observing_a_deeper_pending_reply_cannot_restore_shallow_advice() {
    let r = analyze(
        &Pending { at_root: false },
        &state(0),
        p(4),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(r.status, "budget_exhausted");
    assert_eq!(r.stats.search_nodes, 4);
    assert_eq!(r.last_scored_depth, 1);
    assert_withdrawn(&r);
}
#[test]
fn stop_after_observing_a_deeper_pending_reply_preserves_the_evidence() {
    let flag = Arc::new(AtomicBool::new(false));
    let stop = flag.clone();
    let r = analyze(
        &Pending { at_root: false },
        &state(0),
        p(100),
        flag,
        move |r| {
            if r.working_depth == 2 && !r.blocked.is_empty() {
                stop.store(true, Ordering::Relaxed);
            }
        },
    )
    .unwrap();
    assert_eq!(r.status, "cancelled");
    assert_eq!(r.last_scored_depth, 1);
    assert_withdrawn(&r);
}
#[test]
fn root_ordering_preview_error_is_visible_even_if_budget_prevents_reaching_that_action() {
    let r = analyze(
        &Pending { at_root: true },
        &state(0),
        p(1),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(r.status, "budget_exhausted");
    assert_eq!(r.stats.search_nodes, 1);
    assert_withdrawn(&r);
    assert_eq!(r.blocked[0].action.as_ref().unwrap().to, 2);
}

struct CaptureChain;

impl AnalysisDomain for CaptureChain {
    fn validate(&self, _: &InfoState) -> Result<(), RuleError> {
        Ok(())
    }

    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        let from = info.own[0].node;
        if from >= 5 {
            return Ok(vec![]);
        }
        let to = from + 1;
        Ok(vec![Action {
            seat,
            from,
            to,
            kind: MoveKind::Road,
            path: vec![from, to],
        }])
    }

    fn immediate_gain(&self, _: &InfoState, _: &Action) -> Result<i32, RuleError> {
        Ok(0)
    }

    fn captured_piece(&self, _: &InfoState, action: &Action) -> Result<Option<Piece>, RuleError> {
        Ok((action.from > 0).then_some(Piece::Platoon))
    }

    fn advance(&self, info: &InfoState, action: &Action) -> Result<InfoState, RuleError> {
        let mut next = info.clone();
        next.own[0].node = action.to;
        if action.from > 0 {
            next.opponents[usize::from(action.from - 1)].captured = true;
        }
        Ok(next)
    }

    fn mobility(&self, _: &InfoState, _: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures::default())
    }
}

fn capture_chain(opponents: u16, budget: u64) -> Report {
    let mut info = state(0);
    info.opponents.extend((0..opponents).map(|index| OppToken {
        token_id: 33024 + index,
        owner_seat: (index / 25 + 1) as u8,
        initial_slot: 255,
        node: index + 10,
        moved: false,
        entered_hq: false,
        known: Some(Piece::Platoon),
        captured: false,
    }));
    let mut params = p(budget);
    params.max_depth = 1;
    analyze(
        &CaptureChain,
        &info,
        params,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap()
}

#[test]
fn extension_budget_exhaustion_completes_the_depth_with_a_static_leaf() {
    let report = capture_chain(4, 2);
    assert_eq!(report.status, "completed");
    assert_eq!(report.completed_depth, 1);
    assert_eq!(report.stats.search_nodes, 1);
    assert_eq!(report.stats.quiescence_nodes, 2);
    assert_eq!(report.candidates[0].pv.len(), 3);
}

#[test]
fn extension_skips_large_positions_but_keeps_the_sixty_piece_boundary() {
    let large = capture_chain(60, 20);
    assert_eq!(large.completed_depth, 1);
    assert_eq!(large.stats.quiescence_nodes, 0);
    assert_eq!(large.candidates[0].pv.len(), 1);

    let boundary = capture_chain(59, 20);
    assert_eq!(boundary.completed_depth, 1);
    assert_eq!(boundary.stats.quiescence_nodes, 4);
    assert_eq!(boundary.candidates[0].pv.len(), 5);
}
