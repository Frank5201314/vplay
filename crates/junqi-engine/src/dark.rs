//! Viewer-only tactics under sampled identities consistent with the current
//! observations. The horizon is the viewer's move and an optional enemy reply.
use crate::open::{piece_value, Action};
use junqi_core::{
    movegen::{MoveGenerator, MoverClass, Occupancy, Occupant},
    resolve_battle, BattleResult, Board, Piece, RuleError, RulesConfig,
};
use junqi_info::{
    belief::{BeliefSampler, Determinization},
    open::validate_open_info,
    InfoState,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use junqi_info::belief::TokenConstraint;

const FLAG_TACTICAL_VALUE: i32 = 1500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DarkParameters {
    pub samples: u16,
    pub seed: u64,
    pub reply_seat: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DarkCandidate {
    pub action: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub common_reply: Option<DarkReplyHint>,
    pub mean_gain: f64,
    pub mean_after_reply: f64,
    pub worst_gain: i32,
    /// Weighted frequency of negative team material by the end of the horizon.
    pub loss_fraction: f64,
    /// Weighted frequency at which the moving piece is removed.
    pub mover_lost_fraction: f64,
    pub flag_capture_fraction: f64,
    pub flag_loss_fraction: f64,
    /// Covers scenarios where the initial move can be evaluated and is legal.
    /// Other statistics are conditional on this coverage.
    pub scored_fraction: f64,
    pub unresolved_reply_fraction: f64,
    /// Conservative score for ordering moves, not a victory estimate.
    pub score: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DarkReplyHint {
    pub seat: u8,
    pub from: u16,
    pub to: u16,
    /// Weighted share of scorable samples in which this capture is the
    /// selected tactical reply under the current reply scope.
    pub sample_fraction: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DarkReport {
    pub analysis_version: u32,
    pub root_seat: u8,
    pub reply_seat: Option<u8>,
    #[serde(skip_serializing_if = "is_selected")]
    pub reply_scope: ReplyScope,
    pub samples_evaluated: u16,
    pub effective_samples: f64,
    pub partial_snapshot: bool,
    pub movegen_calls: u64,
    pub contact_evaluations: u64,
    pub candidates: Vec<DarkCandidate>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum ReplyScope {
    #[default]
    #[serde(rename = "selected")]
    Selected,
    #[serde(rename = "all_enemies")]
    AnyOpponent,
}

fn is_selected(scope: &ReplyScope) -> bool {
    *scope == ReplyScope::Selected
}

pub(crate) fn observe_sample(observed: &mut InfoState, sample: &Determinization) {
    for token in &mut observed.opponents {
        let assignment = sample
            .assignment
            .binary_search_by_key(&token.token_id, |entry| entry.0)
            .expect("belief covers every observed opponent token");
        token.known = Some(sample.assignment[assignment].1);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Man {
    pub(crate) piece: Piece,
    pub(crate) seat: u8,
}

pub(crate) struct World {
    cells: Vec<Option<Man>>,
    defeated: u8,
}

impl Occupancy for World {
    fn at(&self, node: u16) -> Option<Occupant> {
        let man = self.get(node)?;
        Some(Occupant {
            seat: man.seat,
            class: match man.piece {
                Piece::Mine | Piece::Flag => MoverClass::Immobile,
                Piece::Engineer => MoverClass::Engineer,
                _ => MoverClass::Ordinary,
            },
            defeated: self.defeated & (1 << man.seat) != 0,
        })
    }
}

impl World {
    pub(crate) fn from_sample(info: &InfoState, cell_count: usize) -> Self {
        let mut world = Self {
            cells: vec![None; cell_count],
            defeated: info.defeated,
        };
        for token in info.own.iter().filter(|token| !token.captured) {
            world.cells[usize::from(token.node)] = Some(Man {
                piece: token.piece,
                seat: token.owner_seat,
            });
        }
        for token in info.opponents.iter().filter(|token| !token.captured) {
            world.cells[usize::from(token.node)] = Some(Man {
                piece: token.known.expect("sample fills observations"),
                seat: token.owner_seat,
            });
        }
        world
    }

    pub(crate) fn get(&self, id: u16) -> Option<Man> {
        self.cells.get(usize::from(id)).copied().flatten()
    }

    pub(crate) fn pieces(&self) -> impl Iterator<Item = (u16, Man)> + '_ {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(node, man)| man.map(|m| (node as u16, m)))
    }

    pub(crate) fn contact(
        &self,
        from: u16,
        to: u16,
        rules: &RulesConfig,
        contacts: &mut u64,
    ) -> Contact {
        let Some(defender) = self.get(to) else {
            return Contact::Quiet;
        };
        *contacts += 1;
        let attacker = self.get(from).expect("move generator verified source");
        if defender.piece == Piece::Flag
            && self
                .cells
                .iter()
                .flatten()
                .any(|man| man.seat == defender.seat && man.piece == Piece::Mine)
        {
            match rules.flag_capture_requires_cleared_mines {
                None => return Contact::Unresolved,
                Some(true) => return Contact::Illegal,
                Some(false) => {}
            }
        }
        let result = resolve_battle(attacker.piece, defender.piece, rules);
        let mover_lost = result != BattleResult::AttackerWins;
        let defender_lost = result != BattleResult::DefenderWins;
        Contact::Battle {
            mover_lost,
            defender_lost,
            gain: i32::from(defender_lost) * piece_value(defender.piece)
                - i32::from(mover_lost) * piece_value(attacker.piece),
            flag_taken: defender_lost && defender.piece == Piece::Flag,
        }
    }

    fn best_reply(
        &self,
        graph: &MoveGenerator<'_>,
        landing: &BTreeSet<u16>,
        rules: &RulesConfig,
        seat: u8,
        moved_to: u16,
        counts: &mut SearchCounts,
    ) -> Result<Reply, RuleError> {
        counts.movegen += 1;
        let mut reply = Reply::default();
        for action in graph.generate_moves(rules, self, seat)? {
            if !landing.contains(&action.to) || self.get(action.to).is_none() {
                continue;
            }
            match self.contact(action.from, action.to, rules, &mut counts.contacts) {
                Contact::Battle {
                    gain,
                    defender_lost,
                    flag_taken,
                    ..
                } => {
                    let utility = gain + i32::from(flag_taken) * FLAG_TACTICAL_VALUE;
                    let takes_mover = defender_lost && action.to == moved_to;
                    if (utility, takes_mover) > (reply.utility, reply.takes_mover) {
                        reply.endpoint = Some((seat, action.from, action.to));
                        reply.utility = utility;
                        reply.gain = gain;
                        reply.takes_mover = takes_mover;
                        reply.flag_taken = flag_taken;
                    }
                }
                Contact::Unresolved => reply.unresolved = true,
                Contact::Quiet | Contact::Illegal => {}
            }
        }
        Ok(reply)
    }
}

pub(crate) enum Contact {
    Quiet,
    Battle {
        mover_lost: bool,
        defender_lost: bool,
        gain: i32,
        flag_taken: bool,
    },
    Unresolved,
    Illegal,
}

#[derive(Default)]
struct Reply {
    endpoint: Option<(u8, u16, u16)>,
    utility: i32,
    gain: i32,
    takes_mover: bool,
    flag_taken: bool,
    unresolved: bool,
}

#[derive(Default)]
struct SearchCounts {
    movegen: u64,
    contacts: u64,
}

struct Tactics<'a> {
    graph: MoveGenerator<'a>,
    landing: &'a BTreeSet<u16>,
    rules: &'a RulesConfig,
    reply_seats: Vec<u8>,
    counts: SearchCounts,
}

impl Tactics<'_> {
    fn observe(
        &mut self,
        world: &mut World,
        candidate: &mut CandidateTotals,
        weight: f64,
    ) -> Result<(), RuleError> {
        let action = &candidate.action;
        let (gain, mover_lost, defender_lost, flag_taken) = match world.contact(
            action.from,
            action.to,
            self.rules,
            &mut self.counts.contacts,
        ) {
            Contact::Quiet => (0, false, false, false),
            Contact::Battle {
                gain,
                mover_lost,
                defender_lost,
                flag_taken,
            } => (gain, mover_lost, defender_lost, flag_taken),
            Contact::Illegal | Contact::Unresolved => return Ok(()),
        };
        let mut reply = Reply::default();
        if !self.reply_seats.is_empty() && !flag_taken {
            let from = usize::from(action.from);
            let to = usize::from(action.to);
            let old_from = world.cells[from];
            let old_to = world.cells[to];
            world.cells[from] = None;
            world.cells[to] = if !mover_lost {
                old_from
            } else if !defender_lost {
                old_to
            } else {
                None
            };
            let result = self.reply_seats.iter().try_for_each(|&seat| {
                let next = world.best_reply(
                    &self.graph,
                    self.landing,
                    self.rules,
                    seat,
                    if mover_lost { u16::MAX } else { action.to },
                    &mut self.counts,
                )?;
                let unresolved = reply.unresolved || next.unresolved;
                if (next.utility, next.takes_mover) > (reply.utility, reply.takes_mover) {
                    reply = next;
                }
                reply.unresolved = unresolved;
                Ok::<(), RuleError>(())
            });
            world.cells[from] = old_from;
            world.cells[to] = old_to;
            result?;
        }
        candidate.add(weight, gain, mover_lost, flag_taken, reply);
        Ok(())
    }
}

struct CandidateTotals {
    action: Action,
    replies: BTreeMap<(u8, u16, u16), f64>,
    mass: f64,
    immediate: f64,
    horizon: f64,
    worst: Option<i32>,
    downside: f64,
    loss: f64,
    mover_lost: f64,
    flag_capture: f64,
    flag_loss: f64,
    unresolved_reply: f64,
}

impl CandidateTotals {
    fn new(action: Action) -> Self {
        Self {
            action,
            replies: BTreeMap::new(),
            mass: 0.0,
            immediate: 0.0,
            horizon: 0.0,
            worst: None,
            downside: 0.0,
            loss: 0.0,
            mover_lost: 0.0,
            flag_capture: 0.0,
            flag_loss: 0.0,
            unresolved_reply: 0.0,
        }
    }

    fn add(&mut self, weight: f64, gain: i32, mover_lost: bool, flag_taken: bool, reply: Reply) {
        let horizon = gain - reply.gain;
        self.mass += weight;
        self.immediate += weight * f64::from(gain);
        self.horizon += weight * f64::from(horizon);
        self.worst = Some(self.worst.map_or(horizon, |worst| worst.min(horizon)));
        self.downside += weight * f64::from((-horizon).max(0));
        self.loss += weighted(weight, horizon < 0);
        self.mover_lost += weighted(weight, mover_lost || reply.takes_mover);
        self.flag_capture += weighted(weight, flag_taken);
        self.flag_loss += weighted(weight, reply.flag_taken);
        self.unresolved_reply += weighted(weight, reply.unresolved);
        if let Some(endpoint) = reply.endpoint {
            *self.replies.entry(endpoint).or_default() += weight;
        }
    }

    fn finish(self, total: f64) -> DarkCandidate {
        let coverage = (self.mass / total).min(1.0);
        let divisor = if self.mass == 0.0 { 1.0 } else { self.mass };
        let flag_swing = (self.flag_capture - self.flag_loss) * f64::from(FLAG_TACTICAL_VALUE);
        let common_reply = self
            .replies
            .into_iter()
            .max_by(|(left_key, left), (right_key, right)| {
                left.total_cmp(right).then_with(|| right_key.cmp(left_key))
            })
            .map(|((seat, from, to), mass)| DarkReplyHint {
                seat,
                from,
                to,
                sample_fraction: (mass / divisor).min(1.0),
            });
        DarkCandidate {
            action: self.action,
            common_reply,
            mean_gain: self.immediate / divisor,
            mean_after_reply: self.horizon / divisor,
            worst_gain: self.worst.unwrap_or_default(),
            loss_fraction: self.loss / divisor,
            mover_lost_fraction: self.mover_lost / divisor,
            flag_capture_fraction: self.flag_capture / divisor,
            flag_loss_fraction: self.flag_loss / divisor,
            scored_fraction: coverage,
            unresolved_reply_fraction: self.unresolved_reply / divisor,
            score: (self.mass > 0.0).then_some(
                (self.horizon - self.downside / 4.0 + flag_swing) / total
                    - 650.0 * (1.0 - coverage),
            ),
        }
    }
}

fn weighted(weight: f64, condition: bool) -> f64 {
    if condition {
        weight
    } else {
        0.0
    }
}

/// Analyze sampled legal replies using observations only. The reply is an
/// adversarial tactical bound in that sampled world, since an actual opponent
/// has their own incomplete perspective. Beyond flag contact, whole-game
/// adjudication and information reveals are outside this material horizon.
pub fn analyze(
    board: &Board,
    landing: &BTreeSet<u16>,
    info: &InfoState,
    rules: &RulesConfig,
    parameters: &DarkParameters,
    constraints: &[TokenConstraint],
) -> Result<DarkReport, RuleError> {
    analyze_with_reply_scope(
        board,
        landing,
        info,
        rules,
        parameters,
        constraints,
        ReplyScope::Selected,
    )
}

/// In the broad scope each enemy is independently allowed one immediate reply.
/// Taking the worse result does not give two consecutive turns to either team.
pub fn analyze_with_reply_scope(
    board: &Board,
    landing: &BTreeSet<u16>,
    info: &InfoState,
    rules: &RulesConfig,
    parameters: &DarkParameters,
    constraints: &[TokenConstraint],
    reply_scope: ReplyScope,
) -> Result<DarkReport, RuleError> {
    if board.synthetic {
        return Err(RuleError::Invalid("四暗分析需要正式棋盘".into()));
    }
    board
        .validate_for_play()
        .map_err(|e| RuleError::Invalid(e.to_string()))?;
    if landing.len() != 129 || landing.iter().any(|id| board.node(*id).is_none()) {
        return Err(RuleError::Invalid("四暗分析需要 129 个有效落点".into()));
    }
    if rules.allow_allied_capture {
        return Err(RuleError::UnresolvedRule("allow_allied_capture"));
    }
    if info.viewer >= 4 || info.defeated & (1 << info.viewer) != 0 {
        return Err(RuleError::Invalid("四暗分析需要仍可行动的己方座位".into()));
    }
    if !(8..=64).contains(&parameters.samples) {
        return Err(RuleError::Invalid("四暗采样数须在 8–64 之间".into()));
    }
    if parameters.reply_seat.is_some_and(|seat| {
        seat >= 4
            || rules.seat_teams[usize::from(seat)] == rules.seat_teams[usize::from(info.viewer)]
    }) {
        return Err(RuleError::Invalid("反吃预估需要明确下一行动敌方".into()));
    }
    if info
        .own
        .iter()
        .any(|t| !t.captured && !landing.contains(&t.node))
        || info
            .opponents
            .iter()
            .any(|t| !t.captured && !landing.contains(&t.node))
    {
        return Err(RuleError::Invalid("棋子须在有效落点".into()));
    }

    let reply_seats = match reply_scope {
        ReplyScope::Selected => parameters.reply_seat.into_iter().collect(),
        ReplyScope::AnyOpponent if parameters.reply_seat.is_some() => {
            return Err(RuleError::Invalid("请只选择一种反击检查范围".into()));
        }
        ReplyScope::AnyOpponent => (0u8..4)
            .filter(|&seat| {
                rules.seat_teams[usize::from(seat)] != rules.seat_teams[usize::from(info.viewer)]
                    && info.defeated & (1 << seat) == 0
            })
            .collect(),
    };
    let sampler = BeliefSampler::with_constraints(info, rules, board, constraints)?;
    let samples = sampler.sample_seeded(parameters.seed, parameters.samples)?;
    let max_weight = samples
        .iter()
        .map(|s| s.log_weight)
        .fold(f64::NEG_INFINITY, f64::max);
    let cell_count = board
        .nodes
        .iter()
        .map(|n| usize::from(n.id) + 1)
        .max()
        .unwrap_or_default();
    let mut tactics = Tactics {
        graph: MoveGenerator::new(board),
        landing,
        rules,
        reply_seats,
        counts: SearchCounts::default(),
    };
    let mut candidates = Vec::new();
    let mut observed = info.clone();
    let mut weight_sum = 0.0;
    let mut weight_squared_sum = 0.0;
    for (index, sample) in samples.iter().enumerate() {
        let weight = (sample.log_weight - max_weight).exp();
        weight_sum += weight;
        weight_squared_sum += weight * weight;

        observe_sample(&mut observed, sample);
        validate_open_info(board, &observed)?;
        let mut world = World::from_sample(&observed, cell_count);
        if index == 0 {
            tactics.counts.movegen += 1;
            let mut endpoints = BTreeSet::new();
            candidates.extend(
                tactics
                    .graph
                    .generate_moves_with_paths(rules, &world, info.viewer)?
                    .into_iter()
                    .filter(|m| {
                        landing.contains(&m.action.to)
                            && endpoints.insert((m.action.from, m.action.to))
                    })
                    .map(|m| {
                        CandidateTotals::new(Action {
                            seat: info.viewer,
                            from: m.action.from,
                            to: m.action.to,
                            kind: m.action.kind,
                            path: m.path,
                        })
                    }),
            );
        }
        for candidate in &mut candidates {
            tactics.observe(&mut world, candidate, weight)?;
        }
    }
    let mut candidates: Vec<_> = candidates
        .into_iter()
        .map(|row| row.finish(weight_sum))
        .collect();
    candidates.sort_by(|left, right| {
        right
            .score
            .unwrap_or(f64::NEG_INFINITY)
            .total_cmp(&left.score.unwrap_or(f64::NEG_INFINITY))
            .then_with(|| right.scored_fraction.total_cmp(&left.scored_fraction))
            .then_with(|| left.action.from.cmp(&right.action.from))
            .then_with(|| left.action.to.cmp(&right.action.to))
    });
    Ok(DarkReport {
        analysis_version: 1,
        root_seat: info.viewer,
        reply_seat: parameters.reply_seat,
        reply_scope,
        samples_evaluated: parameters.samples,
        effective_samples: weight_sum * weight_sum / weight_squared_sum,
        partial_snapshot: info.own.iter().any(|t| t.initial_slot >= 30)
            || info.opponents.iter().any(|t| t.initial_slot >= 30),
        movegen_calls: tactics.counts.movegen,
        contact_evaluations: tactics.counts.contacts,
        candidates,
    })
}
