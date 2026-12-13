//! Fixed-input release search benchmark. All visits, durations and cancellation
//! acknowledgements come from actual Rust work; no timer simulates progress.
use junqi_core::{random_layout, Board, Layout, RulesConfig};
use junqi_engine::open::{analyze, Parameters, Report};
use junqi_info::open::{manual_open_info, ManualObservation};
use junqi_play::{analysis::VisibleDomain, VisualLayout};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};

fn semantic(report: &Report) -> Value {
    let mut result = serde_json::to_value(report).expect("report is serializable");
    let fields = result.as_object_mut().expect("report is an object");
    fields.remove("elapsed_ms");
    fields.remove("first_complete_ms");
    result
}

fn summary(report: &Report) -> Value {
    json!({
        "status":report.status,"stop_reason":report.stop_reason,
        "search_nodes":report.stats.search_nodes,"elapsed_ms":report.elapsed_ms,
        "first_complete_ms":report.first_complete_ms,"completed_depth":report.completed_depth,
        "classified_depth":report.classified_depth,"last_scored_depth":report.last_scored_depth,
        "working_depth":report.working_depth,"stats":report.stats,"coverage":report.coverage,
        "search_visits_per_second": if report.elapsed_ms>0.0 {
            Some(report.stats.search_nodes as f64*1000.0/report.elapsed_ms)
        } else {None},
        "top_candidates":report.candidates,
        "blocked_branch_count":report.blocked.len(),
        "requested_20000_visits_actually_reached":report.stats.search_nodes==20_000,
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = Board::load("data/board.json")?;
    let layout = VisualLayout::from_json(&std::fs::read_to_string("data/board-layout.json")?)?;
    let active = layout.runtime_board(&source)?;
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let domain = VisibleDomain::new(active.clone(), rules.clone(), layout.landing_nodes())?;
    let mut rng = ChaCha8Rng::seed_from_u64(20261108);
    let mut pieces = Vec::new();
    for seat in 0..4 {
        let opening = random_layout(&mut rng);
        opening.validate()?;
        for node in source.nodes.iter().filter(|n| n.seat == Some(seat)) {
            if let Some(piece) =
                opening.cells[node.layout_slot.ok_or("missing layout slot")? as usize]
            {
                pieces.push(ManualObservation {
                    node: node.id,
                    seat,
                    piece,
                    moved: false,
                    entered_hq: false,
                });
            }
        }
    }
    let info = manual_open_info(0, &active, &pieces)?;
    let parameters = Parameters {
        root_seat: 0,
        order: [0, 1, 2, 3],
        seat_teams: rules.seat_teams,
        max_depth: 4,
        node_budget: 20_000,
    };
    // A real, unreported warm-up uses the identical full workload.
    let _ = analyze(
        &domain,
        &info,
        parameters.clone(),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )?;
    let mut runs = Vec::new();
    let mut semantics = Vec::new();
    for _ in 0..5 {
        let result = analyze(
            &domain,
            &info,
            parameters.clone(),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )?;
        semantics.push(semantic(&result));
        runs.push(result);
    }
    let reproducible = semantics.iter().all(|r| r == &semantics[0]);
    let mut elapsed: Vec<_> = runs.iter().map(|r| r.elapsed_ms).collect();
    elapsed.sort_by(f64::total_cmp);

    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    let worker_domain = domain.clone();
    let worker_info = info.clone();
    let worker_parameters = parameters.clone();
    let (sender, receiver) = mpsc::sync_channel(0);
    let worker = std::thread::spawn(move || {
        let mut notified = false;
        analyze(
            &worker_domain,
            &worker_info,
            worker_parameters,
            worker_cancel,
            |report| {
                if !notified && report.stats.search_nodes >= 64 {
                    notified = true;
                    let _ = sender.send(report.stats.search_nodes);
                }
            },
        )
    });
    let signal = receiver.recv();
    let cancellation = match signal {
        Ok(nodes_at_signal) => {
            let stop_clock = Instant::now();
            cancel.store(true, Ordering::Relaxed);
            let stopped = worker
                .join()
                .map_err(|_| "search cancellation worker panicked")??;
            let response_ms = stop_clock.elapsed().as_secs_f64() * 1000.0;
            json!({"measured":true,"nodes_at_signal":nodes_at_signal,
                "stop_response_ms":response_ms,"cancelled_status_observed":stopped.status=="cancelled",
                "within_200_ms":response_ms<=200.0,"final_report":summary(&stopped),
                "control":"worker progress callback -> synchronous signal -> main sets AtomicBool -> worker join; no sleeps"})
        }
        Err(_) => {
            let stopped = worker
                .join()
                .map_err(|_| "search cancellation worker panicked")??;
            json!({"measured":false,"reason":"search finished before the 64-visit cancellation rendezvous",
                "final_report":summary(&stopped)})
        }
    };
    let reached_budget = runs.iter().all(|r| r.stats.search_nodes == 20_000);
    let first_complete_target = runs
        .iter()
        .all(|r| r.first_complete_ms.is_some_and(|ms| ms <= 1000.0));
    let throughput_target = reached_budget && runs.iter().all(|r| r.elapsed_ms <= 5000.0);
    // A separate fixed sparse position can exercise the full visit budget even
    // when confirmed-rule gates stop the standard 100-piece workload early.
    // Its timings never replace or establish the 100-piece performance target.
    let sparse_fixture: Value = serde_json::from_str(&std::fs::read_to_string(
        "tests/fixtures/open-analysis/f02.json",
    )?)?;
    let sparse_observations: Vec<ManualObservation> =
        serde_json::from_value(sparse_fixture["initial_pieces"].clone())?;
    let sparse_info = manual_open_info(0, &active, &sparse_observations)?;
    let mut sparse_runs = Vec::new();
    let mut sparse_semantics = Vec::new();
    for _ in 0..5 {
        let result = analyze(
            &domain,
            &sparse_info,
            parameters.clone(),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )?;
        sparse_semantics.push(semantic(&result));
        sparse_runs.push(result);
    }
    let sparse_reproducible = sparse_semantics.iter().all(|r| r == &sparse_semantics[0]);
    let fixed_path = "tests/fixtures/open-analysis-performance/perf_100_confirmed.json";
    let fixed_input: Value = serde_json::from_str(&std::fs::read_to_string(fixed_path)?)?;
    // Validate all opening constraints and the frozen per-slot construction
    // before measuring. Identity data remains independently inspectable JSON.
    let mut expected_pieces = Vec::new();
    for seat in 0..4 {
        let key = if seat % 2 == 0 {
            "team_0_seats_0_2"
        } else {
            "team_1_seats_1_3"
        };
        let opening: Layout =
            serde_json::from_value(fixed_input["frozen_layout_by_team"][key].clone())?;
        opening.validate_with_rules(&rules)?;
        for node in source.nodes.iter().filter(|n| n.seat == Some(seat)) {
            if let Some(piece) =
                opening.cells[node.layout_slot.ok_or("missing fixed-input slot")? as usize]
            {
                expected_pieces.push((node.id, seat, piece as u8));
            }
        }
    }
    let fixed_observations: Vec<ManualObservation> =
        serde_json::from_value(fixed_input["initial_pieces"].clone())?;
    let mut actual_pieces: Vec<_> = fixed_observations
        .iter()
        .map(|p| (p.node, p.seat, p.piece as u8))
        .collect();
    expected_pieces.sort_unstable();
    actual_pieces.sort_unstable();
    if actual_pieces != expected_pieces || actual_pieces.len() != 100 {
        return Err("fixed 100-piece input disagrees with its predeclared standard inventory/slot construction".into());
    }
    let fixed_info = manual_open_info(0, &active, &fixed_observations)?;
    let mut fixed_runs = Vec::new();
    let mut fixed_semantics = Vec::new();
    for _ in 0..5 {
        let result = analyze(
            &domain,
            &fixed_info,
            parameters.clone(),
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )?;
        fixed_semantics.push(semantic(&result));
        fixed_runs.push(result);
    }
    let fixed_reproducible = fixed_semantics.iter().all(|r| r == &fixed_semantics[0]);
    let fixed_reached = fixed_runs.iter().all(|r| r.stats.search_nodes == 20_000);
    let report = json!({
        "benchmark_kind":"real_single_thread_limited_depth_minimax_alpha_beta",
        "build_profile":if cfg!(debug_assertions){"debug"}else{"release"},
        "seed":20261108,"piece_count":pieces.len(),"warmup_full_searches":1,
        "measured_full_searches":5,"parameters":parameters,
        "source_board_fingerprint_fnv64":layout.source_fingerprint_fnv64,
        "play_profile":"vplay-0.1.1-129-v1","processor":std::env::var("PROCESSOR_IDENTIFIER").ok(),
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,
        "semantic_results_identical_excluding_measured_times":reproducible,
        "median_elapsed_ms":elapsed[2],"maximum_elapsed_ms":elapsed[4],
        "runs":runs.iter().map(summary).collect::<Vec<_>>(),"cancellation":cancellation,
        "targets":{"first_complete_depth_within_1000_ms":first_complete_target,
            "all_five_actually_visited_20000_nodes":reached_budget,
            "actual_20000_visits_within_5000_ms":throughput_target},
        "throughput_coverage_note":if reached_budget {
            "20000 visits were directly measured in every run; this is actual search work"
        } else {"one or more runs ended before 20000 visits; the 20000-node target is NOT established by extrapolation"},
        "additional_sparse_fixture_probe":{
            "fixture":"tests/fixtures/open-analysis/f02.json","piece_count":sparse_observations.len(),
            "parameters":parameters,"runs":sparse_runs.iter().map(summary).collect::<Vec<_>>(),
            "semantic_results_identical_excluding_measured_times":sparse_reproducible,
            "all_five_actually_visited_20000_nodes":sparse_runs.iter().all(|r|r.stats.search_nodes==20_000),
            "note":"Sparse F02 is reported separately and does not replace the 100-piece target or its blocked runs",
        },
        "additional_fixed_100_probe":{
            "fixture":fixed_path,"piece_count":fixed_observations.len(),"parameters":parameters,
            "construction_and_premeasurement_sha256":"docs/reports/VPLAY_0_2_PERFORMANCE_INPUT.md",
            "all_four_openings_validated_against_standard_layout_rules":true,
            "semantic_results_identical_excluding_measured_times":fixed_reproducible,
            "runs":fixed_runs.iter().map(summary).collect::<Vec<_>>(),
            "targets":{
                "first_complete_depth_within_1000_ms":fixed_runs.iter().all(|r|r.first_complete_ms.is_some_and(|ms|ms<=1000.0)),
                "all_five_actually_visited_20000_nodes":fixed_reached,
                "actual_20000_visits_within_5000_ms":fixed_reached&&fixed_runs.iter().all(|r|r.elapsed_ms<=5000.0),
            },
            "note":"This independently predeclared 100-piece workload supplements, never replaces, the original random 100-piece input and F02",
        },
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    if !reproducible || !sparse_reproducible || !fixed_reproducible {
        return Err("fixed-input search semantics differed across repetitions".into());
    }
    Ok(())
}
