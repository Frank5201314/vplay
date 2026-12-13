//! Reproducible ability report. Any failed contract exits 1 without changing fixtures.
#[path = "../tests/support/strength.rs"]
mod strength;
use serde_json::{json, Value};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let only = std::env::args().nth(1);
    let mut results = vec![];
    let mut controls = vec![];
    for f in strength::load_fixtures() {
        if only
            .as_ref()
            .is_some_and(|s| !s.split(',').any(|id| f["id"] == id))
        {
            continue;
        }
        results.push(strength::validate_fixture(&f)?);
        if let Some(control) = strength::paired_fixture(&f) {
            controls.push(strength::validate_fixture(&control)?);
        }
    }
    let failures: Vec<_> = results
        .iter()
        .filter(|r| r["success"] != true)
        .map(|r| json!({"id":r["id"],"failures":r["failures"]}))
        .collect();
    let controls_success = controls.iter().all(|r| r["success"] == true);
    let random_hits: u64 = results
        .iter()
        .filter(|r| r["id"] != "F10")
        .map(|r| r["random_baseline"]["correct"].as_u64().unwrap())
        .sum();
    let judged: Vec<&Value> = results.iter().filter(|r| r["id"] != "F10").collect();
    let engine_hits = judged
        .iter()
        .filter(|r| r["engine_correct"] == true)
        .count();
    let tactical:Vec<_>=results.iter().filter(|r|["F02","F07","F09"].iter().any(|&id|r["id"]==id))
        .map(|r|json!({"id":r["id"],"engine_correct":r["engine_correct"],"greedy_correct":r["greedy_baseline"]["correct"],
            "better_than_greedy":r["engine_correct"]==true && r["greedy_baseline"]["correct"]!=true})).collect();
    let tactical_complete = tactical.len() == 3;
    let tactical_better = tactical
        .iter()
        .filter(|t| t["better_than_greedy"] == true)
        .count();
    let tactical_not_worse = tactical
        .iter()
        .all(|t| t["engine_correct"] == true || t["greedy_correct"] != true);
    let random_better = judged.is_empty() || engine_hits * 256 > random_hits as usize;
    let success = !results.is_empty()
        && failures.is_empty()
        && controls_success
        && random_better
        && (!tactical_complete || (tactical_better >= 2 && tactical_not_worse));
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"schema_version":1,"kind":"vplay-open-analysis-ability","success":success,
        "summary":{"positions":results.len(),"engine_hits":engine_hits,"judged_positions":judged.len(),"random_hits":random_hits,
            "random_trials":judged.len()*256,"better_than_fixed_seed_random":random_better,
            "tactical_gate_applicable":tactical_complete,"tactical_better_count":tactical_better,
            "tactical_not_worse":tactical_not_worse,"controls_success":controls_success,
            "tactical_baseline_comparison":tactical},"failures":failures,"results":results,"paired_controls":controls})
        )?
    );
    if !success {
        std::process::exit(1);
    }
    Ok(())
}
