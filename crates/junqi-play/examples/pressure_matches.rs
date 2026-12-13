//! Paired policy matches on the V-Play board. These short fully visible
//! scenarios stop at the first seat with no move or a preset limit.
use junqi_core::{Board, NodeKind, Piece, RulesConfig};
use junqi_engine::open::{
    analyze_with_style, material, Action, AnalysisDomain, Parameters, SearchStyle,
    EVALUATION_VERSION, PRESSURE_EVALUATION_VERSION,
};
use junqi_info::open::{manual_open_info, open_pieces, ManualObservation};
use junqi_play::{analysis::VisibleDomain, VplayBoard};
use rand::{seq::SliceRandom, Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::Serialize;
use serde_json::json;
use std::{
    collections::BTreeSet,
    error::Error,
    sync::{atomic::AtomicBool, Arc},
    time::Instant,
};

const ORDER: [u8; 4] = [0, 1, 2, 3];
// The ranks on opposing teams are distinct, except for bombs whose
// mutual-destruction outcome is supported by the current analysis domain.
const ROSTERS: [[Piece; 5]; 2] = [
    [
        Piece::General,
        Piece::Regiment,
        Piece::Company,
        Piece::Engineer,
        Piece::Bomb,
    ],
    [
        Piece::Division,
        Piece::Brigade,
        Piece::Battalion,
        Piece::Platoon,
        Piece::Bomb,
    ],
];

#[derive(Serialize)]
struct Settings {
    first_seed: u64,
    pairs: u64,
    ply_limit: u32,
    maximum_depth: u8,
    node_budget: u64,
    pieces_per_seat: usize,
}

impl Settings {
    fn read(mut args: impl Iterator<Item = String>) -> Result<Self, Box<dyn Error>> {
        let settings = Self {
            first_seed: args.next().as_deref().unwrap_or("2026120900").parse()?,
            pairs: args.next().as_deref().unwrap_or("24").parse()?,
            ply_limit: args.next().as_deref().unwrap_or("24").parse()?,
            maximum_depth: args.next().as_deref().unwrap_or("3").parse()?,
            node_budget: args.next().as_deref().unwrap_or("900").parse()?,
            pieces_per_seat: args.next().as_deref().unwrap_or("5").parse()?,
        };
        if args.next().is_some()
            || settings.pairs == 0
            || settings.ply_limit == 0
            || !(1..=ROSTERS[0].len()).contains(&settings.pieces_per_seat)
            || settings.first_seed.checked_add(settings.pairs).is_none()
        {
            return Err(
                "usage: pressure_matches [first_seed] [pairs] [ply_limit] [depth] [node_budget] [pieces_per_seat]"
                    .into(),
            );
        }
        Ok(settings)
    }
}

fn position(
    board: &Board,
    landing: &BTreeSet<u16>,
    teams: [u8; 4],
    seed: u64,
    pieces_per_seat: usize,
) -> (u8, &'static str, Vec<ManualObservation>) {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let first_seat = rng.gen_range(0..4);
    let first_roster_team = rng.gen_range(0..2);
    let contact = !seed.is_multiple_of(2);
    let mut center: Vec<_> = board
        .nodes
        .iter()
        .filter(|node| node.seat.is_none() && landing.contains(&node.id))
        .map(|node| node.id)
        .collect();
    center.shuffle(&mut rng);
    let mut pieces = Vec::new();
    for (seat, &team) in teams.iter().enumerate() {
        let mut positions: Vec<_> = board
            .nodes
            .iter()
            .filter(|node| {
                node.seat == Some(seat as u8)
                    && node.kind == NodeKind::Station
                    && node.layout_slot.is_some_and(|slot| slot < 15)
            })
            .map(|node| node.id)
            .collect();
        positions.shuffle(&mut rng);
        if contact {
            positions[0] = center[seat];
        }
        let mut roster = ROSTERS[usize::from(team != first_roster_team)];
        roster.shuffle(&mut rng);
        pieces.extend(positions.into_iter().zip(roster).take(pieces_per_seat).map(
            |(node, piece)| ManualObservation {
                node,
                seat: seat as u8,
                piece,
                moved: false,
                entered_hq: false,
            },
        ));
    }
    (
        first_seat,
        if contact {
            "central_contact"
        } else {
            "opening_like"
        },
        pieces,
    )
}

#[derive(Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
enum Endpoint {
    FirstSeatWithoutMoves { seat: u8 },
    AnalysisBlocked { seat: u8, fields: Vec<String> },
    PlyLimit,
}

#[derive(Default, Serialize)]
struct TurnStats {
    attempted_turns: u32,
    legal_moves: usize,
    turns_with_profitable_capture: u32,
    best_immediate_material_gain: i64,
    search_nodes: u64,
    scored_depth_sum: u64,
    search_time_ms: f64,
}

#[derive(Serialize)]
struct MatchResult {
    pressure_team: u8,
    endpoint: Endpoint,
    material_change_for_pressure: i32,
    pressure: TurnStats,
    classic: TurnStats,
    actions: Vec<Action>,
}

fn run_match(
    board: &Board,
    domain: &VisibleDomain,
    initial: &[ManualObservation],
    first_seat: u8,
    teams: [u8; 4],
    pressure_team: u8,
    settings: &Settings,
) -> Result<MatchResult, Box<dyn Error>> {
    let opening = manual_open_info(first_seat, board, initial)?;
    let initial_material = material(&opening, &teams, pressure_team)?;
    let mut material_change = 0;
    let mut pieces = initial.to_vec();
    let mut endpoint = Endpoint::PlyLimit;
    let mut pressure = TurnStats::default();
    let mut classic = TurnStats::default();
    let mut actions = Vec::new();
    for ply in 0..settings.ply_limit {
        let seat = ORDER[(usize::from(first_seat) + ply as usize) % ORDER.len()];
        let (style, stats) = if teams[seat as usize] == pressure_team {
            (SearchStyle::Pressure, &mut pressure)
        } else {
            (SearchStyle::Classic, &mut classic)
        };
        let info = manual_open_info(seat, board, &pieces)?;
        let legal = domain.actions(&info, seat)?;
        stats.attempted_turns += 1;
        stats.legal_moves += legal.len();
        if legal.is_empty() {
            endpoint = Endpoint::FirstSeatWithoutMoves { seat };
            break;
        }
        // Independent diagnostic: best available one-move material capture.
        // This evaluates only occupied destinations and includes no positional terms.
        let mut best_capture = 0;
        for action in legal
            .iter()
            .filter(|action| pieces.iter().any(|piece| piece.node == action.to))
        {
            best_capture = best_capture.max(domain.immediate_gain(&info, action)?);
        }
        stats.turns_with_profitable_capture += u32::from(best_capture > 0);
        stats.best_immediate_material_gain += i64::from(best_capture);
        let report = analyze_with_style(
            domain,
            &info,
            Parameters {
                root_seat: seat,
                order: ORDER,
                seat_teams: teams,
                max_depth: settings.maximum_depth,
                node_budget: settings.node_budget,
            },
            style,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )?;
        stats.search_nodes += report.stats.search_nodes;
        stats.scored_depth_sum += u64::from(report.completed_depth);
        stats.search_time_ms += report.elapsed_ms;
        let Some(choice) = report.candidates.first() else {
            endpoint = Endpoint::AnalysisBlocked {
                seat,
                fields: report
                    .blocked
                    .into_iter()
                    .map(|blocked| blocked.field)
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            };
            break;
        };
        let next = domain.advance(&info, &choice.action)?;
        material_change = material(&next, &teams, pressure_team)? - initial_material;
        pieces = open_pieces(&next)?
            .into_iter()
            .map(|piece| ManualObservation {
                node: piece.node,
                seat: piece.seat,
                piece: piece.piece,
                moved: piece.moved,
                entered_hq: piece.entered_hq,
            })
            .collect();
        actions.push(choice.action.clone());
    }
    Ok(MatchResult {
        pressure_team,
        endpoint,
        material_change_for_pressure: material_change,
        pressure,
        classic,
        actions,
    })
}

#[derive(Serialize)]
struct PairedPosition {
    seed: u64,
    sample: &'static str,
    first_seat: u8,
    initial_pieces: Vec<ManualObservation>,
    matches: [MatchResult; 2],
}

fn summarize<'a>(
    matches: impl Iterator<Item = &'a MatchResult>,
    teams: [u8; 4],
) -> serde_json::Value {
    let [mut stopped_classic, mut stopped_pressure, mut blocked, mut capped] = [0; 4];
    let [mut positive_material, mut negative_material, mut unchanged_material] = [0; 3];
    let mut material_change_sum = 0_i64;
    let mut stats = [TurnStats::default(), TurnStats::default()];
    for result in matches {
        match result.endpoint {
            Endpoint::FirstSeatWithoutMoves { seat } => {
                if teams[seat as usize] == result.pressure_team {
                    stopped_pressure += 1;
                } else {
                    stopped_classic += 1;
                }
            }
            Endpoint::AnalysisBlocked { .. } => blocked += 1,
            Endpoint::PlyLimit => capped += 1,
        }
        match result.material_change_for_pressure.cmp(&0) {
            std::cmp::Ordering::Greater => positive_material += 1,
            std::cmp::Ordering::Less => negative_material += 1,
            std::cmp::Ordering::Equal => unchanged_material += 1,
        }
        material_change_sum += i64::from(result.material_change_for_pressure);
        for (total, from) in stats.iter_mut().zip([&result.pressure, &result.classic]) {
            total.attempted_turns += from.attempted_turns;
            total.legal_moves += from.legal_moves;
            total.turns_with_profitable_capture += from.turns_with_profitable_capture;
            total.best_immediate_material_gain += from.best_immediate_material_gain;
            total.search_nodes += from.search_nodes;
            total.scored_depth_sum += from.scored_depth_sum;
            total.search_time_ms += from.search_time_ms;
        }
    }
    let games = stopped_classic + stopped_pressure + blocked + capped;
    let profile = |stats: &TurnStats| {
        let per_turn = f64::from(stats.attempted_turns);
        json!({
            "totals": stats,
            "mean_legal_moves_at_turn": (per_turn > 0.0).then(|| stats.legal_moves as f64 / per_turn),
            "share_turns_with_profitable_capture": (per_turn > 0.0).then(|| f64::from(stats.turns_with_profitable_capture) / per_turn),
            "mean_best_immediate_material_gain": (per_turn > 0.0).then(|| stats.best_immediate_material_gain as f64 / per_turn),
            "mean_scored_depth": (per_turn > 0.0).then(|| stats.scored_depth_sum as f64 / per_turn),
        })
    };
    json!({
        "games": games,
        "classic_seat_without_moves_first": stopped_classic,
        "pressure_seat_without_moves_first": stopped_pressure,
        "analysis_blocked": blocked,
        "ply_limit": capped,
        "material_change_for_pressure": {
            "positive": positive_material,
            "negative": negative_material,
            "unchanged": unchanged_material,
            "mean": (games > 0).then(|| material_change_sum as f64 / f64::from(games)),
        },
        "pressure": profile(&stats[0]),
        "classic": profile(&stats[1]),
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let settings = Settings::read(std::env::args().skip(1))?;
    let vplay = VplayBoard::load("data/vplay-board.json")?;
    let teams = vplay.seat_teams();
    let landing = vplay.landing_nodes();
    let board = vplay.runtime_board();
    let rules = RulesConfig {
        seat_teams: teams,
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let domain = VisibleDomain::new(board.clone(), rules, landing.clone())?;
    Parameters {
        root_seat: 0,
        order: ORDER,
        seat_teams: teams,
        max_depth: settings.maximum_depth,
        node_budget: settings.node_budget,
    }
    .validate()?;
    let start = Instant::now();
    let mut positions = Vec::new();
    for seed in settings.first_seed..settings.first_seed + settings.pairs {
        let (first_seat, sample, initial_pieces) =
            position(&board, &landing, teams, seed, settings.pieces_per_seat);
        let matches = [
            run_match(
                &board,
                &domain,
                &initial_pieces,
                first_seat,
                teams,
                0,
                &settings,
            )?,
            run_match(
                &board,
                &domain,
                &initial_pieces,
                first_seat,
                teams,
                1,
                &settings,
            )?,
        ];
        positions.push(PairedPosition {
            seed,
            sample,
            first_seat,
            initial_pieces,
            matches,
        });
    }
    let mut paired_material = [0; 3];
    for pair in &positions {
        let material: i32 = pair
            .matches
            .iter()
            .map(|game| game.material_change_for_pressure)
            .sum();
        paired_material[(material.signum() + 1) as usize] += 1;
    }
    let report = json!({
        "format": "junqi-vplay-paired-pressure-benchmark",
        "benchmark_version": 1,
        "build_profile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "settings": settings,
        "board_version": vplay.board_version,
        "evaluation_versions": {
            "classic": EVALUATION_VERSION,
            "pressure": PRESSURE_EVALUATION_VERSION,
        },
        "seat_teams": teams,
        "order": ORDER,
        "comparison": "Each pair starts from identical visible pieces and first seat; switch which team uses pressure. Depth and node budget are equal.",
        "endpoint": "First seat with no legal move, explicit engine block, or ply limit. This is a short scenario benchmark and reports no full-game team winners.",
        "restrictions": "No flags or commanders; opposing non-bomb ranks are distinct. No assumption about unconfirmed elimination or turn continuation rules is required.",
        "elapsed_seconds": start.elapsed().as_secs_f64(),
        "paired_material_change_for_pressure": {
            "positive": paired_material[2],
            "negative": paired_material[0],
            "unchanged": paired_material[1],
        },
        "combined": summarize(positions.iter().flat_map(|pair| pair.matches.iter()), teams),
        "matches_at_ply_limit": summarize(
            positions.iter().flat_map(|pair| pair.matches.iter())
                .filter(|result| matches!(&result.endpoint, Endpoint::PlyLimit)), teams),
        "opening_like": summarize(positions.iter().filter(|pair| pair.sample == "opening_like").flat_map(|pair| pair.matches.iter()), teams),
        "central_contact": summarize(positions.iter().filter(|pair| pair.sample == "central_contact").flat_map(|pair| pair.matches.iter()), teams),
        "positions": positions,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
