//! Search mechanics are checked against a hand-counted tree, not a simulated UI.
use junqi_core::{movegen::MoveKind, Piece, RuleError};
use junqi_engine::open::*;
use junqi_info::{InfoState, KnownToken};
use std::sync::{atomic::AtomicBool, Arc};

struct Tree {
    blocked: bool,
}
fn position(node: u16, piece: Piece) -> InfoState {
    let mut s = InfoState::new(0).unwrap();
    s.own.push(KnownToken {
        token_id: 32768,
        owner_seat: 0,
        initial_slot: 255,
        node,
        moved: false,
        entered_hq: false,
        piece,
        captured: false,
    });
    s
}
impl AnalysisDomain for Tree {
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
    fn immediate_gain(&self, _: &InfoState, _: &Action) -> Result<i32, RuleError> {
        Ok(0)
    }
    fn advance(&self, _: &InfoState, a: &Action) -> Result<InfoState, RuleError> {
        if self.blocked && a.to == 4 {
            return Err(RuleError::UnresolvedRule("test_unknown"));
        }
        Ok(position(
            a.to,
            match a.to {
                3 => Piece::General,
                4 => Piece::Platoon,
                5 => Piece::Company,
                6 => Piece::Battalion,
                _ => Piece::Engineer,
            },
        ))
    }
    fn mobility(&self, _: &InfoState, _: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures::default())
    }
}
fn params(depth: u8, budget: u64) -> Parameters {
    Parameters {
        root_seat: 0,
        order: [0, 1, 2, 3],
        seat_teams: [0, 1, 0, 1],
        max_depth: depth,
        node_budget: budget,
    }
}
fn run(tree: &Tree, p: Parameters) -> Report {
    analyze(
        tree,
        &position(0, Piece::Engineer),
        p,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap()
}
#[test]
fn actual_two_ply_minimax_prefers_the_better_worst_reply_and_counts_visits() {
    let r = run(&Tree { blocked: false }, params(2, 100));
    assert_eq!(r.completed_depth, 2);
    assert_eq!(r.candidates[0].action.to, 2);
    assert_eq!(r.candidates[0].score, 180);
    assert_eq!(r.candidates[1].score, 130);
    // depth1: two visits; depth2: two internal + four leaves; independent full windows.
    assert_eq!(r.stats.search_nodes, 8);
    assert_eq!(r.stats.leaf_evaluations, 6);
    assert_eq!(r.candidates[0].pv.len(), 2);
    assert_eq!(r.candidates[0].breakdown.total, r.candidates[0].score);
}
#[test]
fn budget_does_not_publish_an_incomplete_deeper_iteration() {
    let r = run(&Tree { blocked: false }, params(2, 3));
    assert_eq!(r.stats.search_nodes, 3);
    assert_eq!(r.completed_depth, 1);
    assert_eq!(r.working_depth, 2);
    assert_eq!(r.status, "budget_exhausted");
    assert!(r.candidates.iter().all(|c| c.pv.len() == 1));
}
#[test]
fn unknown_reply_blocks_its_whole_root_candidate_instead_of_improving_it() {
    let r = run(&Tree { blocked: true }, params(2, 100));
    assert_eq!(r.coverage.root_blocked, 1);
    assert_eq!(r.candidates.len(), 1);
    assert_eq!(r.candidates[0].action.to, 2);
    assert_eq!(r.blocked[0].field, "test_unknown");
}
#[test]
fn same_snapshot_budget_and_order_repeat_every_semantic_result() {
    let a = run(&Tree { blocked: false }, params(2, 100));
    let b = run(&Tree { blocked: false }, params(2, 100));
    assert_eq!(a.stats, b.stats);
    assert_eq!(a.candidates, b.candidates);
}
#[test]
fn invalid_order_and_unknown_live_identity_are_rejected() {
    let mut p = params(2, 100);
    p.order = [0, 1, 1, 3];
    assert!(analyze(
        &Tree { blocked: false },
        &position(0, Piece::Engineer),
        p,
        Arc::new(AtomicBool::new(false)),
        |_| {}
    )
    .is_err());
    let cancel = Arc::new(AtomicBool::new(true));
    let r = analyze(
        &Tree { blocked: false },
        &position(0, Piece::Engineer),
        params(2, 100),
        cancel,
        |_| {},
    )
    .unwrap();
    assert_eq!(r.status, "cancelled");
    assert_eq!(r.stats.search_nodes, 0);
    assert!(r.candidates.is_empty());
}
#[test]
fn principal_line_reports_score_changes_without_inventing_token_losses() {
    let report = run(&Tree { blocked: false }, params(2, 100));
    let moves = &report.candidates[0].pv;
    assert_eq!(
        moves
            .iter()
            .map(|step| step.material_delta)
            .collect::<Vec<_>>(),
        [0, -20]
    );
    assert!(moves.iter().all(|step| step.losses.is_empty()));
}
