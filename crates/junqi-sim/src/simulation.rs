use crate::GameState;
use junqi_core::{random_layout_with_rules, Board, LayoutStyle, RuleError, RulesConfig};
use junqi_info::InfoState;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationSummary {
    pub games: u64,
    pub workers: usize,
    pub seed: u64,
    pub synthetic: bool,
    pub total_plies: u64,
    pub mean_plies: f64,
    pub outcomes: BTreeMap<String, u64>,
    pub invariant_violations: u64,
    pub failures: Vec<String>,
    pub elapsed_seconds: f64,
}
pub fn run_simulation(
    board: Board,
    rules: RulesConfig,
    games: u64,
    seed: u64,
    allow_synthetic: bool,
) -> Result<SimulationSummary, RuleError> {
    let workers = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(8);
    run_simulation_with_workers(board, rules, games, seed, allow_synthetic, workers)
}

pub fn run_simulation_with_workers(
    board: Board,
    rules: RulesConfig,
    games: u64,
    seed: u64,
    allow_synthetic: bool,
    workers: usize,
) -> Result<SimulationSummary, RuleError> {
    if games == 0 || workers == 0 {
        return Err(RuleError::Invalid(
            "games and workers must be positive".into(),
        ));
    }
    let workers = workers.min(games.min(usize::MAX as u64) as usize);
    let start = std::time::Instant::now();
    let partitions = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|partition| {
                let board = &board;
                let rules = &rules;
                scope.spawn(move || {
                    run_partition(
                        board.clone(),
                        rules.clone(),
                        games,
                        seed,
                        allow_synthetic,
                        partition,
                        workers,
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .map_err(|_| RuleError::Invalid("simulation worker panicked".into()))?
            })
            .collect::<Result<Vec<_>, RuleError>>()
    })?;
    let mut summary = SimulationSummary {
        games,
        workers,
        seed,
        synthetic: board.synthetic,
        total_plies: 0,
        mean_plies: 0.0,
        outcomes: BTreeMap::new(),
        invariant_violations: 0,
        failures: Vec::new(),
        elapsed_seconds: 0.0,
    };
    for part in partitions {
        summary.total_plies += part.total_plies;
        summary.invariant_violations += part.invariant_violations;
        summary.failures.extend(part.failures);
        for (key, count) in part.outcomes {
            *summary.outcomes.entry(key).or_default() += count;
        }
    }
    summary.failures.sort();
    summary.failures.truncate(5);
    summary.mean_plies = summary.total_plies as f64 / games as f64;
    summary.elapsed_seconds = start.elapsed().as_secs_f64();
    Ok(summary)
}

fn run_partition(
    board: Board,
    rules: RulesConfig,
    games: u64,
    seed: u64,
    allow_synthetic: bool,
    partition: usize,
    workers: usize,
) -> Result<SimulationSummary, RuleError> {
    if games == 0 {
        return Err(RuleError::Invalid("games must be positive".into()));
    }
    let start = std::time::Instant::now();
    let mut rng: ChaCha8Rng;
    let mut summary = SimulationSummary {
        games: 0,
        workers,
        seed,
        synthetic: board.synthetic,
        total_plies: 0,
        mean_plies: 0.0,
        outcomes: BTreeMap::new(),
        invariant_violations: 0,
        failures: Vec::new(),
        elapsed_seconds: 0.0,
    };
    for number in (partition as u64..games).step_by(workers) {
        summary.games += 1;
        rng = ChaCha8Rng::seed_from_u64(seed);
        rng.set_stream(number);
        let mut game = GameState::new(board.clone(), rules.clone(), allow_synthetic)?;
        for seat in 0..4 {
            game.setup(
                seat,
                random_layout_with_rules(&mut rng, &rules, &LayoutStyle::default())?,
            )?;
        }
        let mut views: Vec<_> = (0..4)
            .map(|seat| InfoState::from_events(seat, &board, &rules, game.events()))
            .collect::<Result<_, _>>()?;
        let mut failure = None;
        loop {
            if let Err(e) = game.check_invariants() {
                failure = Some(e.to_string());
                break;
            }
            for (seat, view) in views.iter().enumerate() {
                if game.project(seat as u8, &rules)? != *view {
                    failure = Some(format!(
                        "seat {seat}: projection differs from event reducer"
                    ));
                    break;
                }
            }
            if failure.is_some() || game.is_over() {
                break;
            }
            let moves = game.legal_moves()?;
            if moves.is_empty() {
                failure = Some("active seat has no generated move".into());
                break;
            }
            let m = moves[rng.gen_range(0..moves.len())];
            let events = game.apply_move(m.from, m.to)?;
            for view in &mut views {
                for event in &events {
                    view.apply_event(event, &board, &rules)?;
                }
            }
        }
        if failure.is_none() {
            let replay =
                GameState::replay(board.clone(), rules.clone(), game.events(), allow_synthetic)?;
            if game.hash() != replay.hash() || replay.hash() != replay.recompute_hash() {
                failure = Some("terminal replay/hash mismatch".into());
            }
        }
        summary.total_plies += game.ply() as u64;
        if let Some(failure) = failure {
            summary.invariant_violations += 1;
            if summary.failures.len() < 5 {
                summary.failures.push(format!("game {number}: {failure}"));
            }
            *summary
                .outcomes
                .entry("invariant_failure".into())
                .or_default() += 1;
        } else {
            let result = game
                .result()
                .ok_or_else(|| RuleError::Invalid("missing terminal result".into()))?;
            let key = format!(
                "{:?}:{}",
                result.reason,
                result
                    .winner_team
                    .map_or("draw".into(), |t| format!("team_{t}"))
            );
            *summary.outcomes.entry(key).or_default() += 1;
        }
    }
    summary.mean_plies = summary.total_plies as f64 / summary.games.max(1) as f64;
    summary.elapsed_seconds = start.elapsed().as_secs_f64();
    Ok(summary)
}
