//! Position-only evaluation, signed from team 0. It never picks an acting seat
//! or scores a pending turn as though it had already been played.
use crate::{
    dark::{observe_sample, Contact, World},
    open::piece_value,
};
use junqi_core::{
    movegen::{MoveGenerator, MoveKind},
    Board, NodeKind, Piece, RuleError, RulesConfig,
};
use junqi_info::{
    belief::{BeliefSampler, TokenConstraint},
    open::validate_open_info,
    InfoState,
};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const N: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct PositionBreakdown {
    pub material: i32,
    pub rail_mobility: i32,
    pub cooperation: i32,
    pub camps: i32,
    pub tactical_pressure: i32,
    pub center_control: i32,
    pub flag_safety: i32,
    pub total: i32,
}

impl From<[i32; N]> for PositionBreakdown {
    fn from(terms: [i32; N]) -> Self {
        let [material, rail_mobility, cooperation, camps, tactical_pressure, center_control, flag_safety] =
            terms;
        Self {
            material,
            rail_mobility,
            cooperation,
            camps,
            tactical_pressure,
            center_control,
            flag_safety,
            total: terms.into_iter().sum(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SampledPosition {
    pub breakdown: PositionBreakdown,
    pub samples: u16,
    pub range: [i32; 2],
    pub effective_samples: f64,
    pub partial_snapshot: bool,
}

struct PositionEvaluator<'a> {
    graph: MoveGenerator<'a>,
    rules: &'a RulesConfig,
    landing: &'a BTreeSet<u16>,
    board: &'a Board,
    cell_count: usize,
}

impl<'a> PositionEvaluator<'a> {
    fn new(
        board: &'a Board,
        landing: &'a BTreeSet<u16>,
        rules: &'a RulesConfig,
    ) -> Result<Self, RuleError> {
        board
            .validate_for_play()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        rules
            .validate()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        if board.synthetic
            || landing.len() != 129
            || landing.iter().any(|id| board.node(*id).is_none())
        {
            return Err(RuleError::Invalid("形势分需要 129 个有效落点".into()));
        }
        let cell_count = board
            .nodes
            .iter()
            .map(|n| usize::from(n.id) + 1)
            .max()
            .unwrap_or(0);
        Ok(Self {
            graph: MoveGenerator::new(board),
            rules,
            landing,
            board,
            cell_count,
        })
    }

    fn validated_terms(&self, info: &InfoState) -> Result<[i32; N], RuleError> {
        validate_open_info(self.board, info)?;
        let world = World::from_sample(info, self.cell_count);
        if world
            .pieces()
            .any(|(node, _)| !self.landing.contains(&node))
        {
            return Err(RuleError::Invalid("形势分只计算有效落点上的棋子".into()));
        }
        let teams = self.rules.seat_teams.map(usize::from);
        let mut material = [0i32; 2];
        let mut camps = [0i32; 2];
        let mut center_occupied = [0i32; 2];
        let mut defense = [0i32; 2];
        let mut rail: [BTreeSet<_>; 2] = std::array::from_fn(|_| BTreeSet::new());
        let mut center_access: [BTreeSet<_>; 2] = std::array::from_fn(|_| BTreeSet::new());
        let mut quiet: [BTreeSet<_>; 4] = std::array::from_fn(|_| BTreeSet::new());
        let mut pressure: [BTreeMap<u16, i32>; 2] = std::array::from_fn(|_| BTreeMap::new());
        let mut flag_threats: [BTreeSet<_>; 2] = std::array::from_fn(|_| BTreeSet::new());
        for (node_id, man) in world.pieces() {
            let index = usize::from(man.seat);
            if info.defeated & (1 << index) != 0 {
                continue;
            }
            let team = teams[index];
            let node = self.graph.node(node_id).expect("validated node");
            material[team] += piece_value(man.piece);
            camps[team] += i32::from(node.kind == NodeKind::Camp);
            center_occupied[team] += i32::from(node.seat.is_none());
            if man.piece == Piece::Flag && node.kind == NodeKind::Headquarters {
                for neighbor in &node.roads {
                    let Some(guard) = world.get(*neighbor) else {
                        continue;
                    };
                    if teams[usize::from(guard.seat)] != team
                        || info.defeated & (1 << guard.seat) != 0
                    {
                        continue;
                    }
                    defense[team] += match guard.piece {
                        Piece::Mine => 60,
                        Piece::Flag => 0,
                        _ => 25,
                    };
                }
            }
        }
        let mut contacts = 0;
        for (seat, &team) in teams.iter().enumerate() {
            if info.defeated & (1 << seat) != 0 {
                continue;
            }
            for action in self.graph.generate_moves(self.rules, &world, seat as u8)? {
                let to = action.to;
                if !self.landing.contains(&to) {
                    continue;
                }
                if let Some(defender) = world.get(to) {
                    let battle = world.contact(action.from, to, self.rules, &mut contacts);
                    if let Contact::Battle {
                        gain, flag_taken, ..
                    } = battle
                    {
                        if flag_taken {
                            flag_threats[teams[usize::from(defender.seat)]].insert(to);
                        }
                        if gain > 0 {
                            pressure[team]
                                .entry(to)
                                .and_modify(|best| *best = (*best).max(gain))
                                .or_insert(gain);
                        }
                    }
                    continue;
                }
                let target = self.graph.node(to).expect("validated destination");
                if action.kind == MoveKind::Rail {
                    rail[team].insert(to);
                }
                if target.kind != NodeKind::Headquarters {
                    quiet[seat].insert(to);
                }
                if target.seat.is_none() {
                    center_access[team].insert(to);
                }
            }
        }

        let cooperation: [i32; 2] = std::array::from_fn(|team| {
            let seats: Vec<_> = (0..4).filter(|&seat| teams[seat] == team).collect();
            quiet[seats[0]].intersection(&quiet[seats[1]]).count() as i32
        });
        let pressure: [i32; 2] = pressure.map(|targets| {
            let mut gains: Vec<_> = targets.into_values().collect();
            gains.sort_unstable_by(|a, b| b.cmp(a));
            gains
                .into_iter()
                .zip([4, 8, 16])
                .map(|(gain, divisor)| gain / divisor)
                .sum()
        });
        let flag = |team: usize| defense[team] - 220 * flag_threats[team].len() as i32;
        Ok([
            material[0] - material[1],
            rail[0].len() as i32 - rail[1].len() as i32,
            2 * (cooperation[0] - cooperation[1]),
            12 * (camps[0] - camps[1]),
            pressure[0] - pressure[1],
            5 * (2 * (center_occupied[0] - center_occupied[1]) + center_access[0].len() as i32
                - center_access[1].len() as i32),
            flag(0) - flag(1),
        ])
    }
}

pub fn evaluate(
    board: &Board,
    landing: &BTreeSet<u16>,
    rules: &RulesConfig,
    info: &InfoState,
) -> Result<PositionBreakdown, RuleError> {
    let evaluator = PositionEvaluator::new(board, landing, rules)?;
    evaluator.validated_terms(info).map(PositionBreakdown::from)
}

pub fn estimate(
    board: &Board,
    landing: &BTreeSet<u16>,
    rules: &RulesConfig,
    info: &InfoState,
    constraints: &[TokenConstraint],
) -> Result<SampledPosition, RuleError> {
    const SAMPLES: u16 = 32;
    const SEED: u64 = 0x4a47535f5633;
    let evaluator = PositionEvaluator::new(board, landing, rules)?;
    let sampler = BeliefSampler::with_constraints(info, rules, board, constraints)?;
    let samples = sampler.sample_seeded(SEED, SAMPLES)?;
    let max_log_weight = samples
        .iter()
        .map(|s| s.log_weight)
        .fold(f64::NEG_INFINITY, f64::max);
    let mut weights = 0.0;
    let mut weights_squared = 0.0;
    let mut means = [0.0; N];
    let mut range = [i32::MAX, i32::MIN];
    let mut observed = info.clone();
    for sample in samples {
        observe_sample(&mut observed, &sample);
        let terms = evaluator.validated_terms(&observed)?;
        let total: i32 = terms.iter().sum();
        range = [range[0].min(total), range[1].max(total)];
        let weight = (sample.log_weight - max_log_weight).exp();
        weights += weight;
        weights_squared += weight * weight;
        for (mean, value) in means.iter_mut().zip(terms) {
            *mean += weight * f64::from(value);
        }
    }
    // Round cumulative totals so the visible breakdown adds up to the reported
    // score, without shifting the mean outside its possible sample range.
    let mut cumulative = 0.0f64;
    let terms = means.map(|mean| {
        let previous = cumulative.round() as i32;
        cumulative += mean / weights;
        cumulative.round() as i32 - previous
    });
    Ok(SampledPosition {
        breakdown: terms.into(),
        samples: SAMPLES,
        range,
        effective_samples: weights * weights / weights_squared,
        partial_snapshot: info.own.iter().any(|token| token.initial_slot >= 30)
            || info.opponents.iter().any(|token| token.initial_slot >= 30),
    })
}
