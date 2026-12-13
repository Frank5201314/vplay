//! Embedded, offline results for fully scored, fixed-horizon analysis requests.
use super::{analysis_position, visible_domain, AnalysisKey};
use crate::{analysis, invalid, App, VisualLayout, VplayBoard};
use junqi_core::{Board, Piece, RuleError, RulesConfig};
use junqi_engine::open::{
    analyze_with_style, AnalysisDomain, Parameters, Report, SearchStyle, ANALYSIS_VERSION,
    PRESSURE_EVALUATION_VERSION, SEARCH_VERSION,
};
use junqi_info::{open::open_pieces, InfoState};
use junqi_sim::PlacedPiece;
use rand::{seq::SliceRandom, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::BTreeSet,
    sync::{atomic::AtomicBool, Arc, OnceLock},
    time::Instant,
};

const TABLE_VERSION: u32 = 1;
const MAX_PIECES: usize = 8;
const SEED: u64 = 0x56504c4159543401;
const DEFAULT_BUDGET: u64 = 20_000;

#[derive(Deserialize, Serialize)]
struct Catalog<R> {
    table_version: u32,
    seed: u64,
    board: Board,
    landing: BTreeSet<u16>,
    profiles: Vec<Profile>,
    positions: Vec<Position<R>>,
}

#[derive(Deserialize, Serialize)]
struct Profile {
    name: String,
    rules: RulesConfig,
    configured_contacts: bool,
    commander_reveals: Option<bool>,
}

#[derive(Deserialize, Serialize)]
struct Position<R> {
    source: String,
    info: InfoState,
    results: Vec<Entry<R>>,
}

#[derive(Deserialize, Serialize)]
struct Entry<R> {
    profile: usize,
    parameters: Parameters,
    report: R,
    #[serde(skip)]
    decoded: OnceLock<Option<Report>>,
}

fn complete(report: &Report) -> bool {
    report.analysis_version == ANALYSIS_VERSION
        && report.evaluation_version == PRESSURE_EVALUATION_VERSION
        && report.search_version == SEARCH_VERSION
        && report.status == "completed"
        && report.completed_depth == report.parameters.max_depth
        && report.blocked.is_empty()
        && report.coverage.root_blocked == 0
        && report.coverage.root_total > 0
        && report.coverage.root_evaluated == report.coverage.root_total
        && report.root_scores.len() == report.coverage.root_total
        && report.stats.search_nodes <= report.parameters.node_budget
        && report.stats.quiescence_nodes < report.parameters.node_budget
}

pub(super) fn lookup(board: &Board, landing: &BTreeSet<u16>, key: &AnalysisKey) -> Option<Value> {
    if key.position.own.len() + key.position.opponents.len() > MAX_PIECES
        || key.parameters.node_budget != DEFAULT_BUDGET
        || key.parameters.max_depth > 4
    {
        return None;
    }
    let clock = Instant::now();
    // Deserialize the index once. Parsing a full report is deferred until that
    // position, profile and set of analysis parameters have actually matched.
    static CATALOG: OnceLock<Option<Catalog<&'static RawValue>>> = OnceLock::new();
    let catalog = CATALOG
        .get_or_init(|| {
            serde_json::from_str(include_str!("../../../data/vplay-endgames.json")).ok()
        })
        .as_ref()?;
    if catalog.table_version != TABLE_VERSION
        || catalog.board != *board
        || catalog.landing != *landing
    {
        return None;
    }
    let profile_index = catalog.profiles.iter().position(|profile| {
        profile.rules == key.rules
            && profile.configured_contacts == key.configured_contacts
            && profile.commander_reveals == key.commander_reveals
    })?;
    let (position, entry) = catalog
        .positions
        .iter()
        .filter(|position| position.info == key.position)
        .find_map(|position| {
            position
                .results
                .iter()
                .find(|entry| entry.profile == profile_index && entry.parameters == key.parameters)
                .map(|entry| (position, entry))
        })?;
    let stored = entry
        .decoded
        .get_or_init(|| {
            serde_json::from_str::<Report>(entry.report.get())
                .ok()
                .filter(complete)
        })
        .as_ref()
        .filter(|report| report.parameters == key.parameters)?;
    let mut result = stored.clone();
    let stats = std::mem::take(&mut result.stats);
    result.candidates = result.root_scores.iter().take(3).cloned().collect();
    let mut value = serde_json::to_value(result).ok()?;
    value["tablebase"] = json!({"version":catalog.table_version,
        "source":position.source,"profile":catalog.profiles[profile_index].name,
        "precomputed_stats":stats});
    let elapsed_ms = clock.elapsed().as_secs_f64() * 1000.0;
    value["elapsed_ms"] = json!(elapsed_ms);
    value["first_complete_ms"] = json!(elapsed_ms);
    Some(value)
}

fn record_position(
    source: String,
    info: InfoState,
    order: [u8; 4],
    domains: &[(Profile, crate::analysis::VisibleDomain)],
    depths: &[u8],
) -> Result<Position<Report>, RuleError> {
    let mut results = Vec::new();
    for (profile, (rules, domain)) in domains.iter().enumerate() {
        for &max_depth in depths {
            let parameters = Parameters {
                root_seat: info.viewer,
                order,
                seat_teams: rules.rules.seat_teams,
                max_depth,
                node_budget: DEFAULT_BUDGET,
            };
            let mut report = analyze_with_style(
                domain,
                &info,
                parameters,
                SearchStyle::Pressure,
                Arc::new(AtomicBool::new(false)),
                |_| {},
            )?;
            if complete(&report) {
                report.elapsed_ms = 0.;
                report.first_complete_ms = None;
                report.candidates.clear();
                results.push(Entry {
                    profile,
                    parameters: report.parameters.clone(),
                    report,
                    decoded: OnceLock::new(),
                });
            }
        }
    }
    Ok(Position {
        source,
        info,
        results,
    })
}

/// Generate the distributable catalog from public analysis examples on board v3.
pub fn build_endgame_library() -> Result<String, RuleError> {
    let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json"))?;
    let layout = VisualLayout::from_json(include_str!("../../../data/board-layout.json"))?;
    let app = App::with_board_v3(board, layout)?;
    let (board, landing) = app.study_board()?;
    let rules = app.default_rules();
    let mut domains = Vec::new();
    for (name, configured_contacts, commander_reveals) in [
        ("strict", false, None),
        ("configured-reveal", true, Some(true)),
        ("configured-no-reveal", true, Some(false)),
    ] {
        let domain = visible_domain(
            board,
            &rules,
            landing,
            configured_contacts,
            commander_reveals,
        )?;
        domains.push((
            Profile {
                name: name.into(),
                rules: rules.clone(),
                configured_contacts,
                commander_reveals,
            },
            domain,
        ));
    }

    let fixtures = analysis::fixtures();
    let mut positions = Vec::new();
    let mut rng = ChaCha8Rng::seed_from_u64(SEED);
    for fixture in fixtures["fixtures"]
        .as_array()
        .expect("built-in fixtures")
        .iter()
        .chain(std::iter::once(&fixtures["deep_example"]))
    {
        let mut pieces: Vec<PlacedPiece> =
            serde_json::from_value(fixture["initial_pieces"].clone())
                .map_err(|error| invalid(error.to_string()))?;
        let mut source = fixture["id"]
            .as_str()
            .expect("built-in fixture ID")
            .to_owned();
        if source == "D10" {
            pieces.retain(|piece| piece.piece != Piece::Mine);
            source = "E8".into();
        }
        if pieces.len() > MAX_PIECES {
            continue;
        }
        let order: [u8; 4] = serde_json::from_value(fixture["analysis_order"].clone())
            .map_err(|error| invalid(error.to_string()))?;
        let info = analysis_position(board, &pieces, 0, order[0])?;
        // Sample one quiet, engine-validated successor per known position.
        // Assign fresh visible token IDs exactly as ordinary replay does.
        let domain = &domains[0].1;
        let actions = domain.actions(&info, order[0])?;
        let quiet = actions
            .iter()
            .filter(|action| !pieces.iter().any(|piece| piece.node == action.to))
            .collect::<Vec<_>>();
        if let Some(action) = quiet.choose(&mut rng) {
            let next = domain.advance(&info, action)?;
            let placements: Vec<_> = open_pieces(&next)?
                .into_iter()
                .map(|piece| PlacedPiece {
                    node: piece.node,
                    seat: piece.seat,
                    piece: piece.piece,
                })
                .collect();
            let mut next_order = order;
            next_order.rotate_left(1);
            let next_info = analysis_position(board, &placements, next.defeated, next_order[0])?;
            positions.push(record_position(
                format!("{source}/{}-{}", action.from, action.to),
                next_info,
                next_order,
                &domains,
                &[4],
            )?);
        }
        positions.push(record_position(
            source,
            info,
            order,
            &domains,
            &[1, 2, 3, 4],
        )?);
    }
    positions.retain(|position| !position.results.is_empty());
    let catalog = Catalog {
        table_version: TABLE_VERSION,
        seed: SEED,
        board: board.clone(),
        landing: landing.clone(),
        profiles: domains.into_iter().map(|(profile, _)| profile).collect(),
        positions,
    };
    serde_json::to_string(&catalog)
        .map(|mut output| {
            output.push('\n');
            output
        })
        .map_err(|error| invalid(error.to_string()))
}
