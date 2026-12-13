//! Independent hand-counted abstract trees exercise search mechanics; real
//! movement and battle comparisons live in junqi-play's profile integration.
use junqi_core::{movegen::MoveKind, Piece, RuleError};
use junqi_engine::open::*;
use junqi_info::{InfoState, KnownToken};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

struct Tree {
    pending_preview: bool,
    empty_root: bool,
}

fn position(viewer: u8, node: u16) -> InfoState {
    let mut result = InfoState::new(viewer).unwrap();
    result.own.push(KnownToken {
        token_id: 32768 + u16::from(viewer) * 256,
        owner_seat: viewer,
        initial_slot: 255,
        node,
        moved: false,
        entered_hq: false,
        captured: false,
        piece: match node {
            3 => Piece::General,
            4 => Piece::Platoon,
            5 => Piece::Company,
            6 => Piece::Battalion,
            _ => Piece::Engineer,
        },
    });
    result
}

impl AnalysisDomain for Tree {
    fn validate(&self, _: &InfoState) -> Result<(), RuleError> {
        Ok(())
    }
    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        let from = info.own[0].node;
        let targets = match from {
            0 if !self.empty_root => vec![1, 2],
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
    fn immediate_gain(&self, _: &InfoState, action: &Action) -> Result<i32, RuleError> {
        if self.pending_preview && action.to == 4 {
            Err(RuleError::UnresolvedRule("edge_case_pending_contact"))
        } else {
            Ok(0)
        }
    }
    fn advance(&self, info: &InfoState, action: &Action) -> Result<InfoState, RuleError> {
        Ok(position(info.viewer, action.to))
    }
    fn mobility(&self, _: &InfoState, _: u8) -> Result<MobilityFeatures, RuleError> {
        Ok(MobilityFeatures::default())
    }
}

fn parameters(root: u8, order: [u8; 4], depth: u8, budget: u64) -> Parameters {
    Parameters {
        root_seat: root,
        order,
        seat_teams: [0, 1, 0, 1],
        max_depth: depth,
        node_budget: budget,
    }
}
fn run(tree: &Tree, parameters: Parameters) -> Report {
    analyze(
        tree,
        &position(parameters.root_seat, 0),
        parameters,
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap()
}

#[test]
fn explicit_order_changes_an_ally_reply_from_minimum_to_maximum() {
    let tree = Tree {
        pending_preview: false,
        empty_root: false,
    };
    let enemy_next = run(&tree, parameters(0, [0, 1, 2, 3], 2, 100));
    let ally_next = run(&tree, parameters(0, [0, 2, 1, 3], 2, 100));
    assert_eq!(enemy_next.candidates[0].action.to, 2);
    assert_eq!(enemy_next.candidates[0].score, 180);
    assert_eq!(ally_next.candidates[0].action.to, 1);
    assert_eq!(ally_next.candidates[0].score, 800);
    assert_eq!(ally_next.candidates[0].pv[1].action.seat, 2);
    assert_eq!(ally_next.stats.search_nodes, 8);
    assert_eq!(ally_next.stats.leaf_evaluations, 6);
}

#[test]
fn root_team_one_uses_its_own_perspective_and_explicit_successor() {
    let report = run(
        &Tree {
            pending_preview: false,
            empty_root: false,
        },
        parameters(1, [1, 0, 3, 2], 2, 100),
    );
    assert_eq!(report.candidates[0].action.to, 2);
    assert_eq!(report.candidates[0].score, 180);
    assert_eq!(report.candidates[0].pv[0].action.seat, 1);
    assert_eq!(report.candidates[0].pv[1].action.seat, 0);
}

#[test]
fn budget_before_the_first_complete_iteration_publishes_no_ranked_candidates() {
    let report = run(
        &Tree {
            pending_preview: false,
            empty_root: false,
        },
        parameters(0, [0, 1, 2, 3], 2, 1),
    );
    assert_eq!(report.status, "budget_exhausted");
    assert_eq!(report.stats.search_nodes, 1);
    assert_eq!(report.stats.leaf_evaluations, 1);
    assert_eq!(report.completed_depth, 0);
    assert!(report.candidates.is_empty());
    assert!(report.root_scores.is_empty());
    assert_eq!(report.first_complete_ms, None);
}

#[test]
fn cancellation_after_a_completed_iteration_preserves_only_that_iteration() {
    let cancel = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&cancel);
    let mut observed = Vec::new();
    let report = analyze(
        &Tree {
            pending_preview: false,
            empty_root: false,
        },
        &position(0, 0),
        parameters(0, [0, 1, 2, 3], 4, 100),
        cancel,
        |r| {
            observed.push((r.completed_depth, r.stats.search_nodes));
            if r.completed_depth == 1 {
                signal.store(true, Ordering::Relaxed);
            }
        },
    )
    .unwrap();
    assert_eq!(report.status, "cancelled");
    assert_eq!(report.completed_depth, 1);
    assert_eq!(report.stats.search_nodes, 2);
    assert!(report.candidates.iter().all(|c| c.pv.len() == 1));
    assert!(observed
        .iter()
        .all(|&(depth, nodes)| depth <= 1 && nodes <= 2));
}

#[test]
fn observed_pending_preview_blocks_the_entire_root_candidate() {
    let report = run(
        &Tree {
            pending_preview: true,
            empty_root: false,
        },
        parameters(0, [0, 1, 2, 3], 2, 100),
    );
    assert_eq!(report.completed_depth, 2);
    assert_eq!(report.coverage.root_total, 2);
    assert_eq!(report.coverage.root_blocked, 1);
    assert_eq!(report.coverage.root_evaluated, 1);
    assert_eq!(report.candidates.len(), 1);
    assert_eq!(report.candidates[0].action.to, 2);
    assert_eq!(report.blocked[0].field, "edge_case_pending_contact");
    assert_eq!(
        report.blocked[0]
            .line
            .iter()
            .map(|a| a.to)
            .collect::<Vec<_>>(),
        [1, 4]
    );
}

#[test]
fn an_empty_move_list_is_a_rule_boundary_not_a_pass_or_zero_score() {
    let report = run(
        &Tree {
            pending_preview: false,
            empty_root: true,
        },
        parameters(0, [0, 1, 2, 3], 4, 100),
    );
    assert_eq!(report.status, "blocked");
    assert_eq!(report.completed_depth, 0);
    assert_eq!(report.stats.search_nodes, 0);
    assert_eq!(report.blocked[0].field, "no_legal_moves_adjudication");
    assert!(report.candidates.is_empty());
}

struct UnknownAfterOnePly(Tree);
impl AnalysisDomain for UnknownAfterOnePly {
    fn validate(&self, info: &InfoState) -> Result<(), RuleError> {
        self.0.validate(info)
    }
    fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<Action>, RuleError> {
        self.0.actions(info, seat)
    }
    fn immediate_gain(&self, _: &InfoState, action: &Action) -> Result<i32, RuleError> {
        if action.from != 0 {
            Err(RuleError::UnresolvedRule("all_deeper_contacts_pending"))
        } else {
            Ok(0)
        }
    }
    fn advance(&self, info: &InfoState, action: &Action) -> Result<InfoState, RuleError> {
        self.0.advance(info, action)
    }
    fn mobility(&self, info: &InfoState, team: u8) -> Result<MobilityFeatures, RuleError> {
        self.0.mobility(info, team)
    }
}

#[test]
fn fully_blocked_deeper_iteration_cannot_claim_a_scored_depth_or_restore_shallow_advice() {
    let report = analyze(
        &UnknownAfterOnePly(Tree {
            pending_preview: false,
            empty_root: false,
        }),
        &position(0, 0),
        parameters(0, [0, 1, 2, 3], 4, 100),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )
    .unwrap();
    assert_eq!(report.status, "blocked");
    assert_eq!(report.classified_depth, 2);
    assert_eq!(report.working_depth, 2);
    assert_eq!(report.last_scored_depth, 1);
    assert_eq!(report.completed_depth, 0);
    assert_eq!(report.coverage.root_blocked, 2);
    assert_eq!(report.coverage.root_evaluated, 0);
    assert!(report.candidates.is_empty());
    assert!(report.root_scores.is_empty());
}
