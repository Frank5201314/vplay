use crate::{analysis::VisibleDomain, invalid, number, App};
use junqi_core::{Board, RuleError, RulesConfig};
use junqi_engine::open::{
    analyze_with_control, AnalysisDomain, Parameters, PvStep, SearchControl, SearchStyle, Stats,
    MAX_PRESSURE_NODES,
};
use junqi_info::{
    open::{manual_open_info, open_pieces, ManualObservation},
    InfoState,
};
use junqi_sim::{PlacedPiece, PlaySession};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

#[path = "endgames.rs"]
pub(crate) mod endgames;

const RECENT_POSITION_LIMIT: usize = 12;
const STORED_ROOT_LIMIT: usize = 192;

#[derive(Clone, PartialEq, Eq)]
struct AnalysisKey {
    position: InfoState,
    rules: RulesConfig,
    parameters: Parameters,
    configured_contacts: bool,
    commander_reveals: Option<bool>,
    standard: bool,
    time_ms: Option<u64>,
    quiet_plies: u16,
}

struct Task {
    id: u64,
    key: AnalysisKey,
    cancel: Arc<AtomicBool>,
    stale: Arc<AtomicBool>,
    value: Arc<Mutex<Value>>,
}

#[derive(Default)]
pub(crate) struct AnalysisManager {
    next_id: u64,
    task: Option<Task>,
    recent: VecDeque<(AnalysisKey, Value)>,
}
impl AnalysisManager {
    pub fn status(&self) -> Value {
        self.task.as_ref().map(|t|t.value.lock().unwrap_or_else(|p|p.into_inner()).clone())
            .unwrap_or_else(||json!({"status":"idle","candidates":[],"root_scores":[],"completed_depth":0,"working_depth":0,"stats":Stats::default(),"elapsed_ms":0}))
    }
    pub fn stop(&self) {
        self.stop_task(None);
    }
    pub fn stop_task(&self, id: Option<u64>) {
        if let Some(t) = self
            .task
            .as_ref()
            .filter(|task| id.is_none_or(|id| id == task.id))
        {
            t.cancel.store(true, Ordering::Relaxed);
        }
    }
    fn remember_current(&mut self) {
        let Some(task) = &self.task else { return };
        let value = task.value.lock().unwrap_or_else(|p| p.into_inner());
        if !matches!(
            value["status"].as_str(),
            Some("completed" | "budget_exhausted" | "time_exhausted")
        ) || value["completed_depth"].as_u64().unwrap_or_default() == 0
            || value["root_scores"]
                .as_array()
                .is_none_or(|rows| rows.len() > STORED_ROOT_LIMIT)
        {
            return;
        }
        self.recent.retain(|(key, _)| *key != task.key);
        if self.recent.len() == RECENT_POSITION_LIMIT {
            self.recent.pop_front();
        }
        self.recent.push_back((task.key.clone(), value.clone()));
    }

    fn reuse(&mut self, key: &AnalysisKey, revision: u64) -> Option<Value> {
        if let Some(current) = self
            .task
            .as_ref()
            .filter(|task| task.key == *key && !task.cancel.load(Ordering::Relaxed))
        {
            let value = current.value.lock().unwrap_or_else(|p| p.into_inner());
            if value["revision"] == revision
                && matches!(
                    value["status"].as_str(),
                    Some("running" | "completed" | "budget_exhausted" | "time_exhausted")
                )
            {
                return Some(value.clone());
            }
        }
        let index = self.recent.iter().position(|(stored, _)| *stored == *key)?;
        let (key, mut report) = self.recent.remove(index)?;
        self.remember_current();
        self.stop();
        self.next_id += 1;
        report["id"] = json!(self.next_id);
        report["revision"] = json!(revision);
        report["cached"] = json!(true);
        self.task = Some(Task {
            id: self.next_id,
            key,
            cancel: Arc::new(AtomicBool::new(false)),
            stale: Arc::new(AtomicBool::new(false)),
            value: Arc::new(Mutex::new(report.clone())),
        });
        Some(report)
    }

    pub fn invalidate(&mut self) {
        self.remember_current();
        if let Some(t) = &self.task {
            t.stale.store(true, Ordering::Relaxed);
            t.cancel.store(true, Ordering::Relaxed);
            let mut value = t.value.lock().unwrap_or_else(|p| p.into_inner());
            value["status"] = json!("stale");
            value["candidates"] = json!([]);
            value["root_scores"] = json!([]);
            value["stop_reason"] = json!("棋局或复盘游标已改变，旧建议失效");
        }
    }
}
impl Drop for AnalysisManager {
    fn drop(&mut self) {
        self.stop();
    }
}

fn fingerprint<T: serde::Serialize>(value: &T) -> String {
    let bytes = serde_json::to_vec(value).expect("serializable visible context");
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    format!("fnv64:{hash:016x}")
}

fn visible_domain(
    board: &Board,
    rules: &RulesConfig,
    landing: &std::collections::BTreeSet<u16>,
    configured_contacts: bool,
    commander_reveals: Option<bool>,
) -> Result<VisibleDomain, RuleError> {
    let mut rules = rules.clone();
    if let Some(reveals) = commander_reveals {
        rules.commander_death_reveals_flag = Some(reveals);
    }
    let domain = VisibleDomain::new(board.clone(), rules, landing.clone())?;
    Ok(if configured_contacts {
        domain.using_configured_contacts()
    } else {
        domain
    })
}

fn analysis_position(
    board: &Board,
    pieces: &[PlacedPiece],
    defeated: u8,
    root_seat: u8,
) -> Result<InfoState, RuleError> {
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
    let mut info = manual_open_info(root_seat, board, &observations)?;
    info.defeated = defeated;
    Ok(info)
}

fn standard_context(
    board: &Board,
    domain: &VisibleDomain,
    mut info: InfoState,
) -> Result<InfoState, RuleError> {
    let requested = info.viewer;
    if let Some(actor) = domain.adjudicate_turn(&mut info, requested)? {
        if actor != requested {
            let pieces = open_pieces(&info)?
                .into_iter()
                .map(|piece| PlacedPiece {
                    node: piece.node,
                    seat: piece.seat,
                    piece: piece.piece,
                })
                .collect::<Vec<_>>();
            return analysis_position(board, &pieces, info.defeated, actor);
        }
    }
    Ok(info)
}

impl App {
    fn default_analysis_seat(&self) -> u8 {
        self.study
            .as_ref()
            .and_then(crate::study::Study::next_actor)
            .or_else(|| {
                self.session.as_ref().and_then(|session| {
                    session
                        .practice_status()
                        .and_then(|status| status.active_seat)
                        .or_else(|| {
                            session
                                .history()
                                .get(session.cursor())
                                .map(|action| action.seat)
                                .or_else(|| {
                                    session
                                        .cursor()
                                        .checked_sub(1)
                                        .map(|index| (session.history()[index].seat + 1) % 4)
                                })
                        })
                })
            })
            .unwrap_or(0)
    }

    fn analysis_quiet_plies(&self) -> u16 {
        if let Some(study) = &self.study {
            return study.quiet_plies();
        }
        self.session.as_ref().map_or(0, |session| {
            session.effects()[..session.cursor()]
                .iter()
                .rev()
                .take_while(|effect| effect.battle.is_none())
                .count()
                .min(usize::from(u16::MAX)) as u16
        })
    }
    pub(crate) fn open_context(
        &self,
        root_seat: u8,
    ) -> Result<(&Board, &RulesConfig, InfoState), RuleError> {
        if self.dark.perspective.is_some() {
            return Err(invalid("当前是四暗视角，请使用四暗分析"));
        }
        if let Some(position) = self.open_study_position()? {
            let board = self
                .runtime
                .as_ref()
                .ok_or_else(|| invalid("缺少运行棋盘"))?;
            return Ok((
                board,
                position.rules,
                analysis_position(board, &position.pieces, position.defeated, root_seat)?,
            ));
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| invalid("请先打开或开始棋局"))?;
        Self::open_session_context_at(session, session.cursor(), root_seat)
    }

    pub(crate) fn open_session_context_at(
        session: &PlaySession,
        cursor: usize,
        root_seat: u8,
    ) -> Result<(&Board, &RulesConfig, InfoState), RuleError> {
        let board = session.board();
        let position = session
            .position_at(cursor)
            .ok_or_else(|| invalid("复盘手数无效"))?;
        let defeated = position
            .defeated()
            .iter()
            .enumerate()
            .fold(0, |mask, (seat, &d)| mask | if d { 1 << seat } else { 0 });
        Ok((
            board,
            session.rules(),
            analysis_position(board, position.pieces(), defeated, root_seat)?,
        ))
    }

    pub fn analysis_status(&self) -> Value {
        self.analysis.status()
    }
    pub(crate) fn preview_analysis_line(&self, request: &Value) -> Result<Value, RuleError> {
        let id = number(request, "id")?;
        let depth = number(request, "depth")?;
        let from = number(request, "from")?;
        let to = number(request, "to")?;
        let report = self.analysis_status();
        if report["id"].as_u64() != Some(id)
            || report["revision"].as_u64() != Some(self.revision)
            || depth == 0
            || report["completed_depth"].as_u64() != Some(depth)
            || matches!(report["status"].as_str(), Some("stale" | "failed"))
        {
            return Err(invalid("分析结果已经变化，请重新选择要预演的着法"));
        }
        let candidate = report["root_scores"]
            .as_array()
            .and_then(|scores| {
                scores.iter().find(|entry| {
                    entry["action"]["from"].as_u64() == Some(from)
                        && entry["action"]["to"].as_u64() == Some(to)
                })
            })
            .ok_or_else(|| invalid("该着法当前没有可预演的评分"))?;
        let pv: Vec<PvStep> = serde_json::from_value(candidate["pv"].clone())
            .map_err(|error| invalid(format!("推演记录无效：{error}")))?;
        let standard = report["rules_profile"] == "standard";
        let reported_seat = u8::try_from(number(&report["parameters"], "root_seat")?)
            .map_err(|_| invalid("行动方越界"))?;
        let requested = report["requested_root_seat"]
            .as_u64()
            .and_then(|seat| u8::try_from(seat).ok())
            .unwrap_or(reported_seat);
        let (board, rules, mut info) = self.open_context(requested)?;
        let landing = self
            .landing
            .as_ref()
            .ok_or_else(|| invalid("缺少已批准落子棋位"))?;
        let domain = if standard {
            let domain =
                VisibleDomain::new(board.clone(), RulesConfig::standard(), landing.clone())?
                    .using_standard_rules();
            info = standard_context(board, &domain, info)?;
            domain
        } else {
            visible_domain(
                board,
                rules,
                landing,
                report["configured_contacts"] == true,
                report["commander_reveals"].as_bool(),
            )?
        };
        if report["fingerprints"]["snapshot"] != fingerprint(&info) {
            return Err(invalid("推演起始局面已经变化，请重新分析"));
        }
        let mut frames = Vec::with_capacity(pv.len() + 1);
        frames.push(json!({"pieces":open_pieces(&info)?,"action":null,"material_delta":0}));
        let mut actor = Some(reported_seat);
        for step in pv {
            if standard && actor != Some(step.action.seat) {
                return Err(invalid("推演行动方与标准轮转不一致"));
            }
            info = domain.advance(&info, &step.action)?;
            if standard {
                actor = domain.adjudicate_turn(&mut info, (step.action.seat + 1) % 4)?;
            }
            frames.push(json!({
                "pieces":open_pieces(&info)?,
                "action":step.action,
                "material_delta":step.material_delta,
            }));
        }
        Ok(json!({"id":id,"depth":depth,"frames":frames}))
    }
    pub(crate) fn start_analysis(&mut self, v: &Value) -> Result<Value, RuleError> {
        let layout = self
            .layout
            .as_ref()
            .ok_or_else(|| invalid("分析需要已批准的129位运行配置"))?;
        let landing = self
            .landing
            .as_ref()
            .ok_or_else(|| invalid("缺少已批准落子棋位"))?;
        let runtime = self
            .runtime
            .as_ref()
            .ok_or_else(|| invalid("缺少已批准运行棋盘"))?;
        let standard = match v.get("rules_profile") {
            Some(value) if value == "standard" => true,
            Some(value) if value == "legacy" => false,
            Some(_) => return Err(invalid("分析规则档须为 standard 或 legacy")),
            None => v.get("order").is_none() && v.get("node_budget").is_none(),
        };
        let requested = if standard && v.get("root_seat").is_none() {
            self.default_analysis_seat()
        } else {
            u8::try_from(number(v, "root_seat")?).map_err(|_| invalid("行动方越界"))?
        };
        let (_, saved_rules, mut info) = self.open_context(requested)?;
        let rules = if standard {
            RulesConfig::standard()
        } else {
            saved_rules.clone()
        };
        let configured_contacts = !standard && v["configured_contacts"] == true;
        let commander_reveals = if standard {
            None
        } else {
            v.get("commander_reveals")
                .map(|value| {
                    value
                        .as_bool()
                        .ok_or_else(|| invalid("司令亮旗试算须为布尔值"))
                })
                .transpose()?
        };
        if commander_reveals.is_some() && !configured_contacts {
            return Err(invalid("请先选择按棋局实验配置推演同级和亮旗"));
        }
        let domain = if standard {
            let domain = VisibleDomain::new(runtime.clone(), rules.clone(), landing.clone())?
                .using_standard_rules();
            info = standard_context(runtime, &domain, info)?;
            domain
        } else {
            visible_domain(
                runtime,
                &rules,
                landing,
                configured_contacts,
                commander_reveals,
            )?
        };
        let root_seat = info.viewer;
        let order = if standard {
            std::array::from_fn(|index| (root_seat + index as u8) % 4)
        } else {
            serde_json::from_value(v["order"].clone())
                .map_err(|_| invalid("请明确选择四方分析顺序，不能采用未确认的默认顺序"))?
        };
        let time_ms = if v.get("time_ms").is_some() {
            let millis = number(v, "time_ms")?;
            if millis == 0 {
                return Err(invalid("时间预算须大于 0 毫秒"));
            }
            Some(millis)
        } else {
            standard.then_some(5000)
        };
        let quiet_plies = if standard {
            self.analysis_quiet_plies()
        } else {
            0
        };
        let control = SearchControl {
            time_limit: time_ms.map(Duration::from_millis),
            initial_quiet_plies: quiet_plies,
        };
        let parameters = Parameters {
            root_seat,
            order,
            seat_teams: rules.seat_teams,
            max_depth: if standard && v.get("max_depth").is_none() {
                4
            } else {
                u8::try_from(number(v, "max_depth")?).map_err(|_| invalid("深度越界"))?
            },
            node_budget: if standard && v.get("node_budget").is_none() {
                MAX_PRESSURE_NODES
            } else {
                number(v, "node_budget")?
            },
        };
        let style = SearchStyle::Pressure;
        parameters.validate_for_style(style)?;
        domain.validate(&info)?;
        let parameter_fingerprint = if standard || time_ms.is_some() {
            fingerprint(&(
                &parameters,
                configured_contacts,
                standard,
                time_ms,
                quiet_plies,
            ))
        } else {
            fingerprint(&(&parameters, configured_contacts))
        };
        let fingerprints = json!({"snapshot":fingerprint(&info),"board_profile":fingerprint(&(runtime,layout)),
            "rules":fingerprint(&(&rules, commander_reveals)), "parameters":parameter_fingerprint});
        let key = AnalysisKey {
            position: info.clone(),
            rules,
            parameters: parameters.clone(),
            configured_contacts,
            commander_reveals,
            standard,
            time_ms,
            quiet_plies,
        };
        let use_tablebase = v["use_tablebase"] != false;
        let reused = (v["reuse"] == true && use_tablebase)
            .then(|| self.analysis.reuse(&key, self.revision))
            .flatten();
        if let Some(report) = reused {
            return Ok(json!({"analysis":report,"reused":true}));
        }
        self.analysis.remember_current();
        self.analysis.stop();
        self.analysis.next_id += 1;
        let id = self.analysis.next_id;
        let revision = self.revision;
        let cancel = Arc::new(AtomicBool::new(false));
        let stale = Arc::new(AtomicBool::new(false));
        let metadata = json!({"id":id,"revision":revision,"fingerprints":fingerprints,
            "program_version":env!("CARGO_PKG_VERSION"),"build_commit":option_env!("VPLAY_BUILD_COMMIT").unwrap_or("development"),
            "board_profile":"vplay-0.1.1-129-v1","experimental":!standard,
            "rules_profile":if standard {"standard"} else {"legacy"}, "time_ms":time_ms,
            "requested_root_seat":requested,"initial_quiet_plies":quiet_plies,
            "configured_contacts": configured_contacts, "commander_reveals": commander_reveals});
        if use_tablebase && !standard && time_ms.is_none() && self.board_v3.is_some() {
            if let Some(mut report) = endgames::lookup(runtime, landing, &key) {
                for (field, value) in metadata.as_object().expect("metadata object") {
                    report[field] = value.clone();
                }
                self.analysis.task = Some(Task {
                    id,
                    key,
                    cancel,
                    stale,
                    value: Arc::new(Mutex::new(report.clone())),
                });
                return Ok(json!({"analysis":report}));
            }
        }
        let mut initial = metadata.clone();
        initial["status"] = json!("running");
        initial["parameters"] = json!(parameters);
        initial["candidates"] = json!([]);
        initial["root_scores"] = json!([]);
        initial["completed_depth"] = json!(0);
        initial["working_depth"] = json!(0);
        initial["elapsed_ms"] = json!(0);
        initial["stats"] = json!(Stats::default());
        let value = Arc::new(Mutex::new(initial));
        let output = value.clone();
        let obsolete = stale.clone();
        let flag = cancel.clone();
        std::thread::Builder::new()
            .name(format!("vplay-analysis-{id}"))
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    analyze_with_control(
                        &domain,
                        &info,
                        parameters,
                        style,
                        control,
                        flag,
                        |report| {
                            let mut next =
                                serde_json::to_value(report).expect("analysis report JSON");
                            for (key, val) in metadata.as_object().expect("metadata object") {
                                next[key] = val.clone();
                            }
                            let mut target = output.lock().unwrap_or_else(|p| p.into_inner());
                            if obsolete.load(Ordering::Relaxed) {
                                next["status"] = json!("stale");
                                next["candidates"] = json!([]);
                                next["root_scores"] = json!([]);
                            }
                            *target = next;
                        },
                    )
                }));
                let error = match result {
                    Ok(Ok(_)) => None,
                    Ok(Err(e)) => Some(e.to_string()),
                    Err(_) => Some("分析线程异常退出；未生成推荐".into()),
                };
                if let Some(error) = error {
                    let mut target = output.lock().unwrap_or_else(|p| p.into_inner());
                    target["status"] = json!(if obsolete.load(Ordering::Relaxed) {
                        "stale"
                    } else {
                        "failed"
                    });
                    target["stop_reason"] = json!(error);
                    target["candidates"] = json!([]);
                    target["root_scores"] = json!([]);
                }
            })
            .map_err(|e| invalid(format!("无法启动分析线程：{e}")))?;
        self.analysis.task = Some(Task {
            id,
            key,
            cancel,
            stale,
            value,
        });
        Ok(json!({"analysis":self.analysis_status()}))
    }
}
