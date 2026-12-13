//! Local transport/application adapter. All board rules execute in core/sim.
pub mod analysis;
mod analysis_task;
mod board_v3;
mod computer_game;
mod dark;
mod drawing;
mod evaluation;
mod live;
mod opening_template;
mod quick_play;
pub mod room;
mod save;
mod study;
mod variations;
mod visual_layout;
pub use analysis_task::endgames::build_endgame_library;
pub use board_v3::VplayBoard;
pub use computer_game::practice_rules;
pub use drawing::Drawing;
use junqi_core::{Board, Piece, RailBlockers, RuleError, RulesConfig};
use junqi_sim::{ManualPosition, PlacedPiece, PlaySession};
use live::LiveFollow;
use opening_template::{layout_from_pieces, validate_layout, OpeningTemplate};
use save::PLAY_PROFILE;
use serde_json::{json, Value};
use std::collections::BTreeSet;
pub use visual_layout::VisualLayout;

pub struct App {
    analysis: analysis_task::AnalysisManager,
    board: Board,
    runtime: Option<Board>,
    board_v3: Option<VplayBoard>,
    landing: Option<BTreeSet<u16>>,
    layout: Option<VisualLayout>,
    drawing: Option<Drawing>,
    session: Option<PlaySession>,
    study: Option<study::Study>,
    dark: dark::DarkView,
    live: Option<LiveFollow>,
    computer: Option<computer_game::ComputerGame>,
    branches: variations::Variations,
    revision: u64,
}
fn invalid(s: impl Into<String>) -> RuleError {
    RuleError::Invalid(s.into())
}
fn number(v: &Value, key: &str) -> Result<u64, RuleError> {
    v[key]
        .as_u64()
        .ok_or_else(|| invalid(format!("缺少有效字段：{key}")))
}
fn supported(r: &RulesConfig, teams: [u8; 4]) -> Result<(), RuleError> {
    r.validate().map_err(|e| invalid(e.to_string()))?;
    if r.seat_teams != teams
        || r.allow_allied_capture
        || r.rail_blockers != RailBlockers::AnyPiece
        || !r.rail_capture_only_at_destination
        || !r.arc_continues_straight
    {
        return Err(invalid("0.1界面仅支持已展示的本地队伍/阻挡/弧线实验策略"));
    }
    Ok(())
}
impl App {
    pub fn new(board: Board) -> Self {
        Self {
            analysis: analysis_task::AnalysisManager::default(),
            board,
            session: None,
            study: None,
            dark: dark::DarkView::default(),
            live: None,
            computer: None,
            branches: Default::default(),
            revision: 0,
            runtime: None,
            board_v3: None,
            landing: None,
            layout: None,
            drawing: None,
        }
    }
    pub fn with_layout(board: Board, layout: VisualLayout) -> Result<Self, RuleError> {
        let runtime = layout.runtime_board(&board)?;
        Self::with_runtime(board, runtime, layout, None)
    }

    pub fn with_board_v3(board: VplayBoard, layout: VisualLayout) -> Result<Self, RuleError> {
        board.validate()?;
        let runtime = board.runtime_board();
        Self::with_runtime(runtime.clone(), runtime, layout, Some(board))
    }

    fn with_runtime(
        board: Board,
        runtime: Board,
        layout: VisualLayout,
        board_v3: Option<VplayBoard>,
    ) -> Result<Self, RuleError> {
        let landing = board_v3
            .as_ref()
            .map_or_else(|| layout.landing_nodes(), VplayBoard::landing_nodes);
        layout.validate_positions(&runtime, &landing)?;
        let drawing = Drawing::from_runtime(&runtime, &layout, &landing)?;
        Ok(Self {
            analysis: analysis_task::AnalysisManager::default(),
            board,
            runtime: Some(runtime),
            board_v3,
            landing: Some(landing),
            layout: Some(layout),
            drawing: Some(drawing),
            session: None,
            study: None,
            dark: dark::DarkView::default(),
            live: None,
            computer: None,
            branches: Default::default(),
            revision: 0,
        })
    }
    fn default_rules(&self) -> RulesConfig {
        let mut rules = RulesConfig {
            allow_multiple_arcs: false,
            ..RulesConfig::default()
        };
        if let Some(board) = &self.board_v3 {
            rules.seat_teams = board.seat_teams();
        }
        rules
    }
    fn session_new(
        &self,
        rules: RulesConfig,
        pieces: Vec<PlacedPiece>,
    ) -> Result<PlaySession, RuleError> {
        if let (Some(runtime), Some(landing)) = (&self.runtime, &self.landing) {
            PlaySession::with_policy(
                self.board.clone(),
                runtime.clone(),
                rules,
                pieces,
                landing.clone(),
                PLAY_PROFILE.into(),
            )
        } else {
            PlaySession::new(self.board.clone(), rules, pieces)
        }
    }
    pub fn state(&self) -> Value {
        let rules = self.default_rules();
        let board = self
            .board_v3
            .as_ref()
            .map_or_else(|| json!(self.board), |board| json!(board));
        let mut state = match &self.session {
            None => {
                json!({"board":board,"has_session":false,"revision":self.revision,"rules":rules,"pieces":[],"cursor":0,"history":[],"effects":[],"defeated":[false,false,false,false]})
            }
            Some(s) => {
                json!({"board":board,"has_session":true,"revision":self.revision,"rules":s.rules(),"pieces":s.position().pieces(),"cursor":s.cursor(),"history":s.history(),"effects":s.effects(),"defeated":s.position().defeated(),"revealed_flags":s.position().revealed_flags()})
            }
        };
        state["catalog"] = json!(Piece::ALL
            .iter()
            .map(|p| json!({"piece":p,"count":p.standard_count()}))
            .collect::<Vec<_>>());
        state["layout"] = json!(self.layout);
        state["drawing"] = json!(self.drawing);
        state["live"] = self.live.as_ref().map_or(Value::Null, LiveFollow::state);
        state["computer"] = self.computer_state();
        state["branch"] = self.branch_state();
        state["variation_tree"] = self.variation_state();
        if let Some(board) = &self.board_v3 {
            state["seats"] = json!(board.seats);
        }
        if let Err(error) = self.project_study_state(&mut state) {
            state["study_error"] = json!(error.to_string());
        }
        state
    }
    pub fn save(&self) -> Result<String, RuleError> {
        if let Some(tree) = self.save_variations()? {
            return Ok(tree);
        }
        let sealed_practice = self.computer.is_some() && self.computer_state()["finished"] != true;
        if self.study.is_some()
            || self.dark.perspective.is_some() && (self.computer.is_none() || sealed_practice)
        {
            return Err(invalid("当前四暗信息仍封存，棋谱可在练习结束后另存"));
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| invalid("请先开始本地局面"))?;
        match &self.board_v3 {
            Some(board) => save::save_v3(session, board),
            None => session.save_json(),
        }
    }

    fn checked_position(&self, pieces: &Value) -> Result<ManualPosition, RuleError> {
        let pieces: Vec<PlacedPiece> =
            serde_json::from_value(pieces.clone()).map_err(|e| invalid(e.to_string()))?;
        if let Some(landing) = &self.landing {
            if pieces.iter().any(|piece| !landing.contains(&piece.node)) {
                return Err(invalid("不可落子的路径点或旧公路扩展点，摆棋已拒绝"));
            }
        }
        ManualPosition::new(&self.board, pieces)
    }

    fn load_session_json(&self, content: &str) -> Result<PlaySession, RuleError> {
        let session = match (&self.runtime, &self.landing, &self.board_v3) {
            (Some(runtime), _, Some(board)) => save::load_v3(runtime.clone(), board, content)?,
            (Some(runtime), Some(landing), None) => PlaySession::load_with_policy(
                self.board.clone(),
                runtime.clone(),
                landing.clone(),
                PLAY_PROFILE.into(),
                content,
            )?,
            _ => PlaySession::load_json(self.board.clone(), content)?,
        };
        supported(session.rules(), self.default_rules().seat_teams)?;
        Ok(session)
    }

    pub fn command(&mut self, v: Value) -> Result<Value, RuleError> {
        let op = v["op"].as_str().ok_or_else(|| invalid("缺少操作名称"))?;
        if op == "check_position" || op == "validate_opening" {
            let position = self.checked_position(&v["pieces"])?;
            if op == "validate_opening" {
                let rules = self.default_rules();
                for seat in 0..4 {
                    let layout = layout_from_pieces(&self.board, seat, position.pieces())?;
                    validate_layout(self.board_v3.as_ref(), &rules, seat, &layout)?;
                }
            }
            return Ok(json!({"pieces": position.pieces()}));
        }
        if matches!(op, "export_opening_template" | "import_opening_template") {
            let board = self
                .board_v3
                .as_ref()
                .ok_or_else(|| invalid("布阵模板需要棋盘 v3"))?;
            let seat = u8::try_from(number(&v, "seat")?)
                .ok()
                .filter(|&seat| usize::from(seat) < board.seats.len())
                .ok_or_else(|| invalid("布阵座位无效"))?;
            let rules = self.default_rules();
            if op == "export_opening_template" {
                let position = self.checked_position(&v["pieces"])?;
                let layout = layout_from_pieces(&self.board, seat, position.pieces())?;
                let template = OpeningTemplate::export(board, &rules, seat, layout)?;
                return Ok(json!({"template": template}));
            }
            let template: OpeningTemplate = serde_json::from_value(v["template"].clone())
                .map_err(|error| invalid(format!("布阵模板 JSON 无效：{error}")))?;
            let pieces = template.import(board, &rules, seat)?;
            return Ok(json!({"pieces": pieces}));
        }
        if op == "legal" {
            let seat = u8::try_from(number(&v, "seat")?).map_err(|_| invalid("行动方越界"))?;
            if self.computer.is_some() {
                let computer = self.computer_state();
                if computer["human_seat"] != seat
                    || computer["active_seat"] != seat
                    || computer["finished"] == true
                {
                    return Err(invalid("请在本方轮到行动时查询合法走法"));
                }
            } else if self.study.is_some() || self.dark.perspective.is_some() {
                return Err(invalid("复盘视角请使用分析或实战观察记录"));
            }
            let s = self
                .session
                .as_ref()
                .ok_or_else(|| invalid("请先开始操作"))?;
            return Ok(json!({"moves":s.legal_moves(seat)?}));
        }
        if number(&v, "revision")? != self.revision {
            return Err(invalid(
                "会话已变化，请刷新状态后重试；另一标签页可能正在操作",
            ));
        }
        if op == "dark_analyze" {
            return self.analyze_dark(&v);
        }
        if op == "analysis_start" {
            return self.start_analysis(&v);
        }
        if op == "analysis_preview" {
            return self.preview_analysis_line(&v);
        }
        if op == "analysis_stop" {
            let id = v.get("id").map(|_| number(&v, "id")).transpose()?;
            self.analysis.stop_task(id);
            return Ok(json!({"analysis":self.analysis_status()}));
        }
        if let Some(follow) = &self.live {
            if matches!(
                op,
                "new"
                    | "load"
                    | "play"
                    | "reset"
                    | "import_jgs"
                    | "dark_setup"
                    | "dark_view"
                    | "dark_mark"
                    | "dark_record"
                    | "quick_start"
                    | "fork_game"
                    | "restore_replay"
                    | "branch_switch"
                    | "branch_delete"
                    | "computer_play"
                    | "computer_step"
                    | "computer_undo"
            ) {
                return Err(invalid("直播跟随为只读模式，停止跟随后可编辑本地棋局"));
            }
            if op == "seek" && follow.following_latest() {
                return Err(invalid("实时跟随为只读模式，暂停后可回看棋谱"));
            }
        }
        if (self.study.is_some() || self.dark.perspective.is_some())
            && matches!(op, "play" | "reset" | "live_start")
        {
            return Err(invalid("当前为复盘或观察模式，请先开始常规局面"));
        }
        if self.computer.is_some() && matches!(op, "play" | "reset" | "dark_view" | "dark_record") {
            return Err(invalid("本机练习按当前对局的座位及规则推进"));
        }
        match op {
            "quick_start" => self.quick_start(&v)?,
            "fork_game" => self.fork_game(&v)?,
            "restore_replay" => self.restore_replay()?,
            "branch_switch" => self.switch_branch(Self::branch_id(&v)?)?,
            "branch_delete" => self.delete_branch(Self::branch_id(&v)?)?,
            "computer_play" => self.computer_play(&v)?,
            "computer_step" => self.computer_step()?,
            "computer_undo" => self.computer_undo()?,
            "import_jgs" => {
                self.import_jgs(&v)?;
                self.computer = None;
                self.branches = Default::default();
            }
            "dark_setup" => {
                self.start_dark_study(&v)?;
                self.computer = None;
                self.branches = Default::default();
            }
            "dark_view" => self.choose_dark_view(&v)?,
            "dark_mark" => self.edit_dark_mark(&v)?,
            "dark_record" => self.record_dark_turn(&v)?,
            "live_start" => self.start_live(&v["feed"])?,
            "live_update" => {
                if !self.update_live(&v["feed"])? {
                    return Ok(self.state());
                }
            }
            "live_pause" => {
                self.pause_live()?;
                return Ok(self.state());
            }
            "live_resume" => {
                if !self.resume_live()? {
                    return Ok(self.state());
                }
            }
            "live_stop" => self.stop_live()?,
            "new" => {
                if v["accepted"] != true {
                    return Err(invalid("请明确勾选采用本地实验配置"));
                }
                let rules: RulesConfig = serde_json::from_value(v["rules"].clone())
                    .map_err(|e| invalid(e.to_string()))?;
                supported(&rules, self.default_rules().seat_teams)?;
                let pieces = serde_json::from_value(v["pieces"].clone())
                    .map_err(|e| invalid(e.to_string()))?;
                let s = self.session_new(rules, pieces)?;
                self.session = Some(s);
                self.study = None;
                self.dark = dark::DarkView::default();
                self.computer = None;
                self.branches = Default::default();
            }
            "load" => {
                let content = v["json"].as_str().ok_or_else(|| invalid("缺少JSON存档"))?;
                let parsed: Value =
                    serde_json::from_str(content).map_err(|error| invalid(error.to_string()))?;
                if parsed["format"] == variations::VARIATION_FORMAT {
                    self.load_variations(parsed)?;
                } else {
                    let session = self.load_session_json(content)?;
                    self.session = Some(session);
                    self.study = None;
                    self.dark = dark::DarkView::default();
                    self.computer = None;
                    self.branches = Default::default();
                }
            }
            "play" => {
                let seat = u8::try_from(number(&v, "seat")?).map_err(|_| invalid("行动方越界"))?;
                let from = u16::try_from(number(&v, "from")?).map_err(|_| invalid("节点越界"))?;
                let to = u16::try_from(number(&v, "to")?).map_err(|_| invalid("节点越界"))?;
                let session = self
                    .session
                    .as_mut()
                    .ok_or_else(|| invalid("请先开始操作"))?;
                let cursor = session.cursor();
                session.play(seat, from, to)?;
                self.dark.discard_after(cursor);
            }
            "seek" => {
                let cursor =
                    usize::try_from(number(&v, "cursor")?).map_err(|_| invalid("游标越界"))?;
                if !self.seek_study(cursor)? {
                    let session = self
                        .session
                        .as_mut()
                        .ok_or_else(|| invalid("请先开始操作"))?;
                    if self.live.is_some() && cursor == session.cursor() {
                        return Ok(self.state());
                    }
                    session.seek(cursor)?;
                }
            }
            "reset" => {
                self.session
                    .as_mut()
                    .ok_or_else(|| invalid("请先开始操作"))?
                    .reset();
                self.dark = dark::DarkView::default();
            }
            _ => return Err(invalid("未知操作")),
        }
        self.analysis.invalidate();
        self.revision += 1;
        Ok(self.state())
    }
}
