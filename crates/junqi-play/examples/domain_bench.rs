//! Fixed-count, single-threaded rule-domain microbenchmark. This is not search
//! NPS and never substitutes elapsed time for visited search nodes.
use junqi_core::{
    movegen::{generate_moves, generate_moves_with_paths, MoverClass, Occupant},
    random_layout, Board, Piece, RulesConfig,
};
use junqi_info::{
    open::{manual_open_info, open_pieces, ManualObservation},
    InfoState,
};
use junqi_play::VisualLayout;
use junqi_sim::{OpenDomain, PlacedPiece};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Value};
use std::{collections::BTreeMap, hint::black_box, time::Instant};

const ITERATIONS: u64 = 1000;

fn measure<T>(
    mut operation: impl FnMut() -> Result<T, junqi_core::RuleError>,
    core_calls: u64,
) -> Result<Value, junqi_core::RuleError> {
    for _ in 0..10 {
        black_box(operation()?);
    }
    let start = Instant::now();
    for _ in 0..ITERATIONS {
        black_box(operation()?);
    }
    let elapsed = start.elapsed();
    Ok(json!({
        "invocations":ITERATIONS, "core_movegen_calls":core_calls*ITERATIONS,
        "elapsed_ns":elapsed.as_nanos() as u64,
        "ns_per_invocation":elapsed.as_nanos() as f64 / ITERATIONS as f64,
        "elapsed_seconds":elapsed.as_secs_f64(), "warmup_invocations":10,
    }))
}

fn sample(
    name: &str,
    pieces: &[PlacedPiece],
    board: &Board,
    layout: &VisualLayout,
) -> Result<Value, Box<dyn std::error::Error>> {
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let domain = OpenDomain::new(board.clone(), rules.clone(), layout.landing_nodes())?;
    let observations: Vec<_> = pieces
        .iter()
        .map(|p| ManualObservation {
            node: p.node,
            seat: p.seat,
            piece: p.piece,
            moved: false,
            entered_hq: false,
        })
        .collect();
    let info: InfoState = manual_open_info(0, board, &observations)?;
    domain.validate_info(&info)?;
    let occupancy: BTreeMap<_, _> = open_pieces(&info)?
        .into_iter()
        .map(|p| {
            (
                p.node,
                Occupant {
                    seat: p.seat,
                    defeated: false,
                    class: match p.piece {
                        Piece::Flag | Piece::Mine => MoverClass::Immobile,
                        Piece::Engineer => MoverClass::Engineer,
                        _ => MoverClass::Ordinary,
                    },
                },
            )
        })
        .collect();
    let actions = domain.actions(&info, 0)?;
    let action = actions
        .iter()
        .find(|m| domain.advance(&info, 0, &m.action).is_ok())
        .ok_or("no confirmed legal move for this benchmark")?
        .action;
    let no_paths = measure(|| generate_moves(board, &rules, &occupancy, 0), 1)?;
    let with_paths = measure(
        || generate_moves_with_paths(board, &rules, &occupancy, 0),
        1,
    )?;
    let canonical_actions = measure(|| domain.actions(&info, 0), 1)?;
    let confirmed_advance = measure(|| domain.advance(&info, 0, &action), 1)?;
    let mobility = measure(|| domain.mobility(&info), 4)?;
    Ok(json!({"name":name,"pieces":pieces.len(),"root_seat":0,
      "canonical_root_actions":actions.len(),"measured_advance":action,
      "measurements": {"core_moves_without_paths":no_paths,"core_moves_with_paths":with_paths,
        "domain_actions":canonical_actions,"domain_confirmed_advance":confirmed_advance,
        "domain_four_seat_mobility":mobility}}))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Board::load("data/board.json")?;
    let layout = VisualLayout::from_json(&std::fs::read_to_string("data/board-layout.json")?)?;
    let active = layout.runtime_board(&source)?;
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(
        "tests/fixtures/open-analysis/f02.json",
    )?)?;
    let f02: Vec<PlacedPiece> = serde_json::from_value(fixture["initial_pieces"].clone())?;
    let mut rng = ChaCha8Rng::seed_from_u64(20261108);
    let mut full = Vec::new();
    for seat in 0..4 {
        let opening = random_layout(&mut rng);
        opening.validate()?;
        for node in source.nodes.iter().filter(|n| n.seat == Some(seat)) {
            if let Some(piece) =
                opening.cells[node.layout_slot.ok_or("missing layout slot")? as usize]
            {
                full.push(PlacedPiece {
                    node: node.id,
                    seat,
                    piece,
                });
            }
        }
    }
    let report = json!({
        "benchmark_kind":"fixed_count_single_thread_rule_domain_not_search_nps",
        "build_profile":if cfg!(debug_assertions) {"debug"} else {"release"},
        "target_arch":std::env::consts::ARCH,"seed":20261108,"iterations_per_operation":ITERATIONS,
        "synthetic_topology":false,"play_profile":"vplay-0.1.1-129-v1",
        "source_board_fingerprint_fnv64":layout.source_fingerprint_fnv64,
        "samples":[sample("F02-frozen-bait",&f02,&active,&layout)?,
          sample("100-piece-known-seeded-opening",&full,&active,&layout)?],
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
