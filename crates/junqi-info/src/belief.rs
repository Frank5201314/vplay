use crate::{InfoState, OppToken};
use junqi_core::{
    Board, NodeKind, Piece, RuleError, RulesConfig, CAMP_INDICES, HEADQUARTERS_INDICES,
    STANDARD_COUNTS,
};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Determinization {
    pub assignment: Vec<(u16, Piece)>,
    pub log_weight: f64,
}

/// An explicit allowed set for a persistent opposing token. Multiple
/// observations for one token are intersected before sampling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenConstraint {
    pub token_id: u16,
    pub pieces: Vec<Piece>,
}
pub trait OpponentModel {
    fn log_likelihood(&self, info: &InfoState, assignment: &Determinization) -> f64;
}
pub struct UniformModel;
impl OpponentModel for UniformModel {
    fn log_likelihood(&self, _: &InfoState, _: &Determinization) -> f64 {
        0.0
    }
}
fn domain(t: &OppToken, r: &RulesConfig) -> u16 {
    if t.initial_slot >= 30
        || r.layout_camps_must_be_empty && CAMP_INDICES.contains(&(t.initial_slot as usize))
    {
        return 0;
    }
    let mut mask = 0;
    for p in Piece::ALL {
        if t.known.is_some_and(|known| known != p) {
            continue;
        }
        if t.moved && matches!(p, Piece::Flag | Piece::Mine) {
            continue;
        }
        if p == Piece::Flag && !HEADQUARTERS_INDICES.contains(&(t.initial_slot as usize)) {
            continue;
        }
        if p == Piece::Mine && t.initial_slot < 20 {
            continue;
        }
        if p == Piece::Bomb && t.initial_slot < 5 {
            continue;
        }
        if !r.layout_headquarters_allow_other_pieces
            && HEADQUARTERS_INDICES.contains(&(t.initial_slot as usize))
            && p != Piece::Flag
        {
            continue;
        }
        mask |= 1 << (p as usize);
    }
    mask
}

fn manual_domain(token: &OppToken, board: &Board) -> u16 {
    let Some(node) = board.node(token.node) else {
        return 0;
    };
    Piece::ALL
        .into_iter()
        .filter(|&piece| {
            token.known.is_none_or(|known| known == piece)
                && match piece {
                    Piece::Flag => {
                        !token.moved
                            && node.seat == Some(token.owner_seat)
                            && node.kind == NodeKind::Headquarters
                    }
                    Piece::Mine => {
                        !token.moved
                            && node.seat == Some(token.owner_seat)
                            && node.layout_slot.is_some_and(|slot| slot >= 20)
                    }
                    _ => true,
                }
        })
        .fold(0, |mask, p| mask | 1 << (p as usize))
}
fn positive(counts: &[u8; 12]) -> u16 {
    counts
        .iter()
        .enumerate()
        .filter(|(_, c)| **c > 0)
        .fold(0, |m, (i, _)| m | 1 << i)
}

/// Exact capacitated matching feasibility via Hall inequalities on unions of
/// distinct domains. Layout domains form a small family (at most five masks).
/// This propagates constraints before random choices; no whole-world rejection.
fn feasible(domains: &[u16], counts: &[u8; 12]) -> bool {
    if counts.iter().map(|&c| c as usize).sum::<usize>() < domains.len() {
        return false;
    }
    if domains.is_empty() {
        return true;
    }
    let available = positive(counts);
    let masks: Vec<_> = domains.iter().map(|m| m & available).collect();
    if masks.contains(&0) {
        return false;
    }
    let mut unique = masks.clone();
    unique.sort_unstable();
    unique.dedup();
    if unique.len() > 7 {
        return has_matching(&masks, counts);
    }
    for subset in 1..(1_usize << unique.len()) {
        let union = unique
            .iter()
            .enumerate()
            .filter(|(i, _)| subset & (1 << i) != 0)
            .fold(0, |m, (_, d)| m | d);
        let demand = masks.iter().filter(|&&m| m & !union == 0).count();
        let capacity: usize = counts
            .iter()
            .enumerate()
            .filter(|(i, _)| union & (1 << i) != 0)
            .map(|(_, c)| *c as usize)
            .sum();
        if demand > capacity {
            return false;
        }
    }
    true
}

/// Arbitrary user constraints can produce many distinct masks. A capacitated
/// matching over individual inventory copies bounds the worst case.
fn has_matching(domains: &[u16], counts: &[u8; 12]) -> bool {
    fn augment(
        token: usize,
        domains: &[u16],
        copies: &[u16],
        owners: &mut [Option<usize>],
        visited: &mut u32,
    ) -> bool {
        for (index, &copy) in copies.iter().enumerate() {
            let bit = 1 << index;
            if domains[token] & copy == 0 || *visited & bit != 0 {
                continue;
            }
            *visited |= bit;
            if owners[index]
                .is_none_or(|previous| augment(previous, domains, copies, owners, visited))
            {
                owners[index] = Some(token);
                return true;
            }
        }
        false
    }
    let copies: Vec<u16> = counts
        .iter()
        .enumerate()
        .flat_map(|(i, &n)| std::iter::repeat_n(1 << i, n as usize))
        .collect();
    let mut owners = vec![None; copies.len()];
    (0..domains.len()).all(|token| augment(token, domains, &copies, &mut owners, &mut 0))
}
struct SeatProblem {
    fixed: Vec<(u16, Piece)>,
    ids: Vec<u16>,
    domains: Vec<u16>,
    counts: [u8; 12],
}
pub struct BeliefSampler<'a> {
    info: &'a InfoState,
    problems: Vec<SeatProblem>,
}
impl<'a> BeliefSampler<'a> {
    pub fn new(info: &'a InfoState, rules: &RulesConfig) -> Result<Self, RuleError> {
        Self::build(info, rules, None, &[])
    }

    /// Dark tactical analysis accepts observations from both a real opening
    /// and a position assembled after the opening. Missing manual pieces still
    /// consume inventory in the likelihood, but get no invented positions.
    pub fn with_constraints(
        info: &'a InfoState,
        rules: &RulesConfig,
        board: &Board,
        constraints: &[TokenConstraint],
    ) -> Result<Self, RuleError> {
        Self::build(info, rules, Some(board), constraints)
    }

    fn build(
        info: &'a InfoState,
        rules: &RulesConfig,
        board: Option<&Board>,
        constraints: &[TokenConstraint],
    ) -> Result<Self, RuleError> {
        let manual = info
            .own
            .iter()
            .any(|t| crate::open::is_manual_token(t.token_id))
            || info
                .opponents
                .iter()
                .any(|t| crate::open::is_manual_token(t.token_id));
        if manual && board.is_none() {
            return Err(RuleError::Invalid(
                "manual open snapshots have no known opening; belief sampling is not allowed"
                    .into(),
            ));
        }
        rules
            .validate()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        if info.viewer >= 4 {
            return Err(RuleError::Invalid("invalid belief viewer".into()));
        }
        let mut restrictions = BTreeMap::new();
        for constraint in constraints {
            let mask = constraint
                .pieces
                .iter()
                .fold(0, |mask, p| mask | 1 << (*p as usize));
            restrictions
                .entry(constraint.token_id)
                .and_modify(|current| *current &= mask)
                .or_insert(mask);
        }
        let mut problems = Vec::new();
        let mut all_ids = BTreeSet::new();
        for seat in 0..4 {
            if seat == info.viewer {
                continue;
            }
            let tokens: Vec<_> = info
                .opponents
                .iter()
                .filter(|t| t.owner_seat == seat)
                .collect();
            if tokens.len() > 25 || !manual && tokens.len() != 25 {
                return Err(RuleError::Invalid(format!(
                    "seat {seat}: expected 25 persistent tokens including captured ones"
                )));
            }
            let mut slots = BTreeSet::new();
            let mut counts = STANDARD_COUNTS;
            let mut fixed = Vec::new();
            let mut ids = Vec::new();
            let mut domains = Vec::new();
            for t in tokens {
                let manual_token = crate::open::is_manual_token(t.token_id);
                if !all_ids.insert(t.token_id) || (!manual_token && !slots.insert(t.initial_slot)) {
                    return Err(RuleError::Invalid(
                        "duplicate token ID or initial slot".into(),
                    ));
                }
                let mask = if manual_token {
                    manual_domain(t, board.expect("manual inputs require board"))
                } else {
                    domain(t, rules)
                } & restrictions.remove(&t.token_id).unwrap_or(u16::MAX);
                if mask == 0 {
                    return Err(RuleError::Invalid(format!(
                        "token {} has no possible identity",
                        t.token_id
                    )));
                }
                if let Some(p) = t.known {
                    counts[p as usize] = counts[p as usize].checked_sub(1).ok_or_else(|| {
                        RuleError::Invalid("known identity inventory exceeded".into())
                    })?;
                    fixed.push((t.token_id, p));
                } else {
                    ids.push(t.token_id);
                    domains.push(mask);
                }
            }
            if !feasible(&domains, &counts) {
                return Err(RuleError::Invalid(
                    "observations have no consistent world".into(),
                ));
            }
            problems.push(SeatProblem {
                fixed,
                ids,
                domains,
                counts,
            });
        }
        if all_ids.len() != info.opponents.len() {
            return Err(RuleError::Invalid("invalid opponent owner".into()));
        }
        if !restrictions.is_empty() {
            return Err(RuleError::Invalid("标记引用了不存在的非己方棋子".into()));
        }
        Ok(Self { info, problems })
    }

    pub fn sample_seeded(&self, seed: u64, n: u16) -> Result<Vec<Determinization>, RuleError> {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        (0..n)
            .map(|_| self.sample(&mut rng, &UniformModel))
            .collect()
    }
    pub fn sample(
        &self,
        rng: &mut ChaCha8Rng,
        model: &impl OpponentModel,
    ) -> Result<Determinization, RuleError> {
        let mut assignment = Vec::with_capacity(75);
        let mut log_weight = 0.0;
        for problem in &self.problems {
            assignment.extend_from_slice(&problem.fixed);
            let mut counts = problem.counts;
            let mut todo: Vec<_> = (0..problem.ids.len()).collect();
            while !todo.is_empty() {
                let available = positive(&counts);
                let (position, &index) = todo
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, i)| {
                        (
                            (problem.domains[**i] & available).count_ones(),
                            problem.ids[**i],
                        )
                    })
                    .expect("nonempty todo");
                todo.swap_remove(position);
                let rest: Vec<_> = todo.iter().map(|&i| problem.domains[i]).collect();
                let mut choices = Vec::new();
                for p in Piece::ALL {
                    let i = p as usize;
                    if counts[i] == 0 || problem.domains[index] & (1 << i) == 0 {
                        continue;
                    }
                    counts[i] -= 1;
                    if feasible(&rest, &counts) {
                        choices.push(p);
                    }
                    counts[i] += 1;
                }
                if choices.is_empty() {
                    return Err(RuleError::Invalid(
                        "constraint propagation found no completion".into(),
                    ));
                }
                log_weight += (choices.len() as f64).ln();
                let piece = choices[rng.gen_range(0..choices.len())];
                counts[piece as usize] -= 1;
                assignment.push((problem.ids[index], piece));
            }
            // Number of equivalent completions to unseen reserve slots. This
            // recovers inventory-weighted marginals in a partial position.
            let log_factorial = |n: u8| (2..=n).map(|x| f64::from(x).ln()).sum::<f64>();
            log_weight += log_factorial(counts.iter().sum())
                - counts.into_iter().map(log_factorial).sum::<f64>();
        }
        assignment.sort_by_key(|(id, _)| *id);
        let mut d = Determinization {
            assignment,
            log_weight,
        };
        let likelihood = model.log_likelihood(self.info, &d);
        if likelihood.is_nan() || likelihood == f64::INFINITY {
            return Err(RuleError::Invalid("invalid model likelihood".into()));
        }
        d.log_weight += likelihood;
        Ok(d)
    }
}
pub fn is_consistent(info: &InfoState, rules: &RulesConfig, d: &Determinization) -> bool {
    if info.viewer >= 4 || d.assignment.len() != info.opponents.len() {
        return false;
    }
    let assignment: BTreeMap<_, _> = d.assignment.iter().copied().collect();
    if assignment.len() != d.assignment.len() {
        return false;
    }
    let mut counts = [[0_u8; 12]; 4];
    let mut seen = BTreeSet::new();
    let mut slots = BTreeSet::new();
    for t in &info.opponents {
        if t.owner_seat >= 4
            || t.owner_seat == info.viewer
            || !seen.insert(t.token_id)
            || !slots.insert((t.owner_seat, t.initial_slot))
        {
            return false;
        }
        let Some(&p) = assignment.get(&t.token_id) else {
            return false;
        };
        if domain(t, rules) & (1 << (p as usize)) == 0 {
            return false;
        }
        counts[t.owner_seat as usize][p as usize] += 1;
    }
    (0..4)
        .filter(|&s| s != info.viewer as usize)
        .all(|s| counts[s] == STANDARD_COUNTS)
}
