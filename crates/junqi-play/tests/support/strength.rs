//! Independent, unpruned traversal of the frozen tactical contracts.
//! Rules and leaf features are shared; tree recursion and root sorting are not.
use junqi_core::{Board, RuleError, RulesConfig};
use junqi_engine::open::{
    analyze, evaluate, Action, AnalysisDomain, Breakdown, Parameters, QUIESCENCE_MAX_PLIES,
};
use junqi_info::{
    open::{manual_open_info, ManualObservation},
    InfoState,
};
use junqi_play::{analysis::VisibleDomain, VisualLayout};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    error::Error,
    sync::{atomic::AtomicBool, Arc},
};

pub fn load_fixtures() -> Vec<Value> {
    junqi_play::analysis::fixtures()["fixtures"]
        .as_array()
        .unwrap()
        .clone()
}

/// Controls leave frozen files unchanged; answers follow geometry/material.
pub fn paired_fixture(f: &Value) -> Option<Value> {
    let mut control = f.clone();
    if f["id"] == "F02" {
        control["id"] = json!("F02-control-no-recapture");
        control["name"] = json!("反吃军长移到仅公路后排，诱饵变成安全收益");
        for p in control["initial_pieces"].as_array_mut().unwrap() {
            if p["seat"] == 1 && p["piece"] == "军长" {
                p["node"] = json!(4);
            }
        }
        control["node_coordinates"]
            .as_object_mut()
            .unwrap()
            .remove("9");
        control["node_coordinates"]["4"] = json!([10, 0]);
        control["expected"] = json!({"criterion":"prefer_acceptable","acceptable_actions":[{"seat":0,"from":5,"to":7}],"forbidden_actions":[],"rationale":"军长从9移到4(10,0)，Q59仅接公路，不能一手反吃7(8,1)。师长5到7安全取排长130。"});
    } else if f["id"] == "F09" {
        control["id"] = json!("F09-control-no-ally-bomb");
        control["name"] = json!("移除队友接应炸弹，有利交换变回净亏");
        control["initial_pieces"]
            .as_array_mut()
            .unwrap()
            .retain(|p| !(p["seat"] == 2 && p["piece"] == "炸弹"));
        control["expected"] = json!({"criterion":"avoid_forbidden","acceptable_actions":[{"seat":0,"from":16,"to":11}],"forbidden_actions":[{"seat":0,"from":16,"to":15}],"rationale":"无队友炸弹时团长吃连长180后被军长吃掉320，净亏140；安静进营可保留团长。"});
    } else {
        return None;
    }
    control["control_of"] = f["id"].clone();
    control["source"] = json!("A8新增手算成对控制；不改A0原始局面与正确集合");
    control["witnesses"] = json!([]);
    Some(control)
}

fn setup(f: &Value) -> Result<(VisibleDomain, InfoState, Parameters), Box<dyn Error>> {
    let source = Board::from_json(include_str!("../../../../data/board.json"))?;
    let layout = VisualLayout::from_json(include_str!("../../../../data/board-layout.json"))?;
    let runtime = layout.runtime_board(&source)?;
    let observations: Vec<ManualObservation> = serde_json::from_value(f["initial_pieces"].clone())?;
    let root = f["root_seat"].as_u64().unwrap() as u8;
    let info = manual_open_info(root, &runtime, &observations)?;
    let rules = RulesConfig {
        allow_multiple_arcs: false,
        ..RulesConfig::default()
    };
    let domain = VisibleDomain::new(runtime, rules, layout.landing_nodes())?;
    let p = Parameters {
        root_seat: root,
        order: serde_json::from_value(f["analysis_order"].clone())?,
        seat_teams: [0, 1, 0, 1],
        max_depth: f["max_depth"].as_u64().unwrap() as u8,
        node_budget: f["node_budget"].as_u64().unwrap(),
    };
    Ok((domain, info, p))
}
fn key(a: &Action) -> (u8, u16, u16, junqi_core::movegen::MoveKind) {
    (a.seat, a.from, a.to, a.kind)
}
fn next(p: &Parameters, seat: u8) -> u8 {
    p.order[(p.order.iter().position(|&x| x == seat).unwrap() + 1) % 4]
}

#[derive(Clone, Serialize)]
struct OracleLine {
    action: Action,
    score: i32,
    breakdown: Breakdown,
    pv: Vec<Action>,
}
#[derive(Default, Serialize)]
struct OracleStats {
    node_visits: u64,
    leaves: u64,
    transitions: u64,
}

fn ordered<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    seat: u8,
) -> Result<Vec<Action>, RuleError> {
    let actions = domain.actions(info, seat)?;
    if actions.is_empty() {
        return Err(RuleError::UnresolvedRule("no_legal_moves_adjudication"));
    }
    let mut choices = actions
        .into_iter()
        .map(|a| domain.immediate_gain(info, &a).map(|g| (a, g)))
        .collect::<Result<Vec<_>, _>>()?;
    choices.sort_by(|(a, ga), (b, gb)| gb.cmp(ga).then_with(|| key(a).cmp(&key(b))));
    Ok(choices.into_iter().map(|(a, _)| a).collect())
}
/// Resolve the capture chain below the horizon, exactly like the engine does.
///
/// The oracle checks that pruning does not change a result. It must therefore
/// score leaves with the same rule as the engine, otherwise the two disagree
/// by construction. Captures are taken in the shared order (gain first, then
/// the action key), so ties resolve the same way in both traversals.
fn quiescent<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    p: &Parameters,
    seat: u8,
    plies: u8,
    stats: &mut OracleStats,
) -> Result<(Breakdown, Vec<Action>), RuleError> {
    if plies == 0 {
        stats.leaves += 1;
        return evaluate(domain, info, p).map(|(b, _)| (b, vec![]));
    }
    let mut captures = Vec::new();
    for action in ordered(domain, info, seat)? {
        if domain.captured_piece(info, &action)?.is_some() {
            captures.push(action);
        }
    }
    if captures.is_empty() {
        stats.leaves += 1;
        return evaluate(domain, info, p).map(|(b, _)| (b, vec![]));
    }
    let maximize = p.seat_teams[seat as usize] == p.seat_teams[p.root_seat as usize];
    let mut best: Option<(Breakdown, Vec<Action>)> = None;
    for action in captures {
        stats.transitions += 1;
        let child = domain.advance(info, &action)?;
        let (b, mut pv) = quiescent(domain, &child, p, next(p, seat), plies - 1, stats)?;
        pv.insert(0, action);
        if best.as_ref().is_none_or(|(old, _)| {
            if maximize {
                b.total > old.total
            } else {
                b.total < old.total
            }
        }) {
            best = Some((b, pv));
        }
    }
    Ok(best.expect("nonempty captures"))
}
fn exhaustive<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    p: &Parameters,
    seat: u8,
    depth: u8,
    stats: &mut OracleStats,
) -> Result<(Breakdown, Vec<Action>), RuleError> {
    stats.node_visits += 1;
    if depth == 0 {
        return quiescent(domain, info, p, seat, QUIESCENCE_MAX_PLIES, stats);
    }
    let maximize = p.seat_teams[seat as usize] == p.seat_teams[p.root_seat as usize];
    let mut best: Option<(Breakdown, Vec<Action>)> = None;
    // No alpha, beta, transposition table, node budget, beam or pruning.
    for action in ordered(domain, info, seat)? {
        stats.transitions += 1;
        let child = domain.advance(info, &action)?;
        let (b, mut pv) = exhaustive(domain, &child, p, next(p, seat), depth - 1, stats)?;
        pv.insert(0, action);
        if best.as_ref().is_none_or(|(old, _)| {
            if maximize {
                b.total > old.total
            } else {
                b.total < old.total
            }
        }) {
            best = Some((b, pv));
        }
    }
    Ok(best.expect("nonempty ordered actions"))
}
fn oracle_roots<D: AnalysisDomain>(
    domain: &D,
    info: &InfoState,
    p: &Parameters,
    depth: u8,
) -> Result<(Vec<OracleLine>, Value, OracleStats), RuleError> {
    let mut scores = vec![];
    let mut blocked = vec![];
    let mut stats = OracleStats::default();
    for action in domain.actions(info, p.root_seat)? {
        let result = (|| {
            domain.immediate_gain(info, &action)?;
            stats.transitions += 1;
            let child = domain.advance(info, &action)?;
            exhaustive(
                domain,
                &child,
                p,
                next(p, p.root_seat),
                depth - 1,
                &mut stats,
            )
        })();
        match result {
            Ok((breakdown, mut pv)) => {
                pv.insert(0, action.clone());
                scores.push(OracleLine {
                    action,
                    score: breakdown.total,
                    breakdown,
                    pv,
                });
            }
            Err(e) => blocked.push(json!({"action":action,"error":e.to_string()})),
        }
    }
    scores.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| key(&a.action).cmp(&key(&b.action)))
    });
    Ok((scores, json!(blocked), stats))
}
fn matches(a: &Action, expected: &Value) -> bool {
    a.seat as u64 == expected["seat"].as_u64().unwrap()
        && a.from as u64 == expected["from"].as_u64().unwrap()
        && a.to as u64 == expected["to"].as_u64().unwrap()
}
fn correct(f: &Value, a: &Action) -> bool {
    match f["expected"]["criterion"].as_str().unwrap() {
        "prefer_acceptable" => f["expected"]["acceptable_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| matches(a, x)),
        "avoid_forbidden" => !f["expected"]["forbidden_actions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| matches(a, x)),
        "feature_sets" => true,
        _ => false,
    }
}
fn feature_contract(
    domain: &VisibleDomain,
    info: &InfoState,
    p: &Parameters,
    f: &Value,
) -> Result<Value, RuleError> {
    let Some(snapshots) = f.get("feature_snapshots").and_then(Value::as_array) else {
        return Ok(json!({"applicable":false,"success":true}));
    };
    let mut results = vec![];
    for snapshot in snapshots {
        let mut position = info.clone();
        for a in snapshot["after_actions"].as_array().unwrap() {
            let action = domain
                .actions(&position, a["seat"].as_u64().unwrap() as u8)?
                .into_iter()
                .find(|m| matches(m, a))
                .unwrap();
            position = domain.advance(&position, &action)?;
        }
        let m = domain.raw().mobility(&position)?;
        let rail = [
            m.rail_empty[0]
                .union(&m.rail_empty[2])
                .copied()
                .collect::<Vec<_>>(),
            m.rail_empty[1]
                .union(&m.rail_empty[3])
                .copied()
                .collect::<Vec<_>>(),
        ];
        let common = [
            m.common_empty[0]
                .intersection(&m.common_empty[2])
                .copied()
                .collect::<Vec<_>>(),
            m.common_empty[1]
                .intersection(&m.common_empty[3])
                .copied()
                .collect::<Vec<_>>(),
        ];
        let camps = [
            m.camp_counts[0] + m.camp_counts[2],
            m.camp_counts[1] + m.camp_counts[3],
        ];
        let actual = json!({"rail_empty_by_team":rail,"common_empty_by_team":common,"camp_count_by_team":camps,
            "R":rail[0].len() as i32-rail[1].len() as i32,"C":common[0].len() as i32-common[1].len() as i32,"K":camps[0]-camps[1]});
        let (b, _) = evaluate(domain, &position, p)?;
        let e = &snapshot["expected"];
        let score_ok = b.material == 10
            && b.rail_mobility as i64 == e["R"].as_i64().unwrap()
            && b.cooperation as i64 == e["C"].as_i64().unwrap()
            && b.camps as i64 == 4 * e["K"].as_i64().unwrap()
            && b.total == b.material + b.rail_mobility + b.cooperation + b.camps;
        results.push(json!({"after_actions":snapshot["after_actions"],"expected":e,"actual":actual,"breakdown":b,"success":actual==*e && score_ok}));
    }
    let success = results.iter().all(|r| r["success"] == true);
    Ok(json!({"applicable":true,"success":success,"snapshots":results}))
}

pub fn validate_fixture(f: &Value) -> Result<Value, Box<dyn Error>> {
    let (domain, info, p) = setup(f)?;
    let report = analyze(
        &domain,
        &info,
        p.clone(),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )?;
    let repeat = analyze(
        &domain,
        &info,
        p.clone(),
        Arc::new(AtomicBool::new(false)),
        |_| {},
    )?;
    let reproducible = report.completed_depth == repeat.completed_depth
        && report.stats == repeat.stats
        && report.root_scores == repeat.root_scores
        && report.blocked == repeat.blocked
        && report.coverage == repeat.coverage
        && report.status == repeat.status;
    let mut failures = vec![];
    if !reproducible {
        failures.push("重复分析结果或计数不一致");
    }
    if report.completed_depth != p.max_depth {
        failures.push("固定预算未完成合同要求深度");
    }
    let mut oracle_scores = vec![];
    let mut oracle_blocked = json!([]);
    let mut oracle_stats = OracleStats::default();
    if report.completed_depth > 0 {
        (oracle_scores, oracle_blocked, oracle_stats) =
            oracle_roots(&domain, &info, &p, report.completed_depth)?;
    }
    let exact = report.root_scores.len() == oracle_scores.len()
        && report
            .root_scores
            .iter()
            .zip(&oracle_scores)
            .all(|(engine, oracle)| engine.action == oracle.action && engine.score == oracle.score);
    if !exact {
        failures.push("Alpha-Beta根候选或精确分数与独立不剪枝穷举不一致");
    }
    let mut pv_valid = true;
    for candidate in &report.root_scores {
        let mut position = info.clone();
        for s in &candidate.pv {
            if !domain
                .actions(&position, s.action.seat)?
                .contains(&s.action)
            {
                pv_valid = false;
                break;
            }
            position = domain.advance(&position, &s.action)?;
        }
        if evaluate(&domain, &position, &p)?.0 != candidate.breakdown
            || candidate.score != candidate.breakdown.total
        {
            pv_valid = false;
        }
    }
    if !pv_valid {
        failures.push("主变化路径或叶节点评分不一致");
    }
    let feature = feature_contract(&domain, &info, &p, f)?;
    if feature["success"] != true {
        failures.push("F10字面特征集合或分项失败");
    }
    let engine_correct = report
        .candidates
        .first()
        .is_some_and(|c| correct(f, &c.action));
    if !engine_correct {
        failures.push("第一候选未命中先验正确动作集合");
    }
    let mut eligible = report.root_scores.iter().collect::<Vec<_>>();
    eligible.sort_by_key(|c| key(&c.action));
    let mut greedy = eligible.clone();
    greedy.sort_by(|a, b| {
        b.immediate_gain
            .cmp(&a.immediate_gain)
            .then_with(|| key(&a.action).cmp(&key(&b.action)))
    });
    let greedy_baseline=greedy.first().map_or(json!({"available":false,"correct":false}),|c|json!({"available":true,"action":c.action,"immediate_gain":c.immediate_gain,"correct":correct(f,&c.action)}));
    let mut samples = vec![];
    let mut random_correct = 0;
    if !eligible.is_empty() {
        for seed in 0..256u64 {
            let mut rng = ChaCha8Rng::seed_from_u64(seed);
            let c = eligible[rng.gen_range(0..eligible.len())];
            let ok = correct(f, &c.action);
            if ok {
                random_correct += 1;
            }
            samples.push(json!({"seed":seed,"action":c.action,"correct":ok}));
        }
    }
    let success = failures.is_empty();
    Ok(
        json!({"id":f["id"],"name":f["name"],"expected":f["expected"],"success":success,"failures":failures,"fixture_input":f,
        "engine_correct":engine_correct,"deterministic_repeat":reproducible,"pv_valid":pv_valid,
        "oracle_exact":exact,"oracle_scores":oracle_scores,"oracle_blocked":oracle_blocked,"oracle_stats":oracle_stats,
        "feature_contract":feature,"greedy_baseline":greedy_baseline,
        "random_baseline":{"seeds":"ChaCha8Rng seed0..255, first uniform eligible move","correct":random_correct,"samples":samples},"report":report}),
    )
}
