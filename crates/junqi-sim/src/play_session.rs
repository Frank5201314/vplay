//! Versioned manual-session history. Cached outcomes are never trusted on load.
use crate::{ManualEffect, ManualPosition, PlacedPiece};
use junqi_core::{
    movegen::Move, Board, RuleError, RulesConfig, StepCounting, TeamVictory, TurnDirection,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const SAVE_VERSION: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayAction {
    pub seat: u8,
    pub from: u16,
    pub to: u16,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Save<B = Board> {
    format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schema_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    save_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    board_version: Option<u32>,
    mode: String,
    experimental_rules_accepted: bool,
    board: B,
    rules: RulesConfig,
    initial_pieces: Vec<PlacedPiece>,
    actions: Vec<PlayAction>,
    cursor: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    play_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    practice_first_seat: Option<u8>,
    #[serde(default, skip_serializing_if = "is_zero")]
    initial_defeated: u8,
}

fn is_zero(mask: &u8) -> bool {
    *mask == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PracticeStatus {
    pub active_seat: Option<u8>,
    pub winner_team: Option<u8>,
    pub finished: bool,
    pub quiet_plies: u16,
}

#[derive(Debug, Clone, Copy)]
struct PracticeFrame {
    status: PracticeStatus,
    quiet_by: [u16; 4],
}

#[derive(Debug, Clone)]
struct Practice {
    first_seat: u8,
    frames: Vec<PracticeFrame>,
}

#[derive(Debug, Clone)]
pub struct PlaySession {
    board: Board,
    rules: RulesConfig,
    actions: Vec<PlayAction>,
    effects: Vec<ManualEffect>,
    states: Vec<ManualPosition>,
    cursor: usize,
    source_board: Option<Board>,
    landing_nodes: Option<BTreeSet<u16>>,
    play_profile: Option<String>,
    practice: Option<Practice>,
}
fn invalid(s: impl Into<String>) -> RuleError {
    RuleError::Invalid(s.into())
}

impl<B: DeserializeOwned> Save<B> {
    fn parse(json: &str) -> Result<Self, RuleError> {
        if json.len() > 4 * 1024 * 1024 {
            return Err(invalid("存档超过4MB限制"));
        }
        let save: Self =
            serde_json::from_str(json).map_err(|e| invalid(format!("存档JSON无效：{e}")))?;
        if save.format != "junqi-vplay"
            || save.mode != "manual_open_test"
            || !save.experimental_rules_accepted
        {
            return Err(invalid("不支持的存档类型、模式或未接受实验配置"));
        }
        if save.actions.len() > 10_000 || save.cursor > save.actions.len() {
            return Err(invalid("存档历史或游标超出限制"));
        }
        Ok(save)
    }

    fn require_profile(&self, profile: &str) -> Result<(), RuleError> {
        if self.play_profile.as_deref() != Some(profile) {
            return Err(invalid("存档运行配置与本机V-Play实验配置不兼容"));
        }
        Ok(())
    }
}

impl PlaySession {
    /// Caller must obtain explicit acceptance of the supplied experimental configuration.
    pub fn new(
        board: Board,
        rules: RulesConfig,
        pieces: Vec<PlacedPiece>,
    ) -> Result<Self, RuleError> {
        rules.validate().map_err(|e| invalid(e.to_string()))?;
        let initial = ManualPosition::new(&board, pieces)?;
        Ok(Self {
            board,
            rules,
            actions: vec![],
            effects: vec![],
            states: vec![initial],
            cursor: 0,
            source_board: None,
            landing_nodes: None,
            play_profile: None,
            practice: None,
        })
    }
    pub fn with_policy(
        source: Board,
        runtime: Board,
        rules: RulesConfig,
        pieces: Vec<PlacedPiece>,
        landing: BTreeSet<u16>,
        profile: String,
    ) -> Result<Self, RuleError> {
        source
            .validate_for_play()
            .map_err(|e| invalid(e.to_string()))?;
        if landing.iter().any(|id| runtime.node(*id).is_none())
            || pieces.iter().any(|p| !landing.contains(&p.node))
        {
            return Err(invalid(
                "不兼容棋位：棋子位于不可落子的路径点或旧扩展点，拒绝修改原存档",
            ));
        }
        let mut s = Self::new(runtime, rules, pieces)?;
        s.source_board = Some(source);
        s.landing_nodes = Some(landing);
        s.play_profile = Some(profile);
        Ok(s)
    }
    pub fn legal_moves(&self, seat: u8) -> Result<Vec<Move>, RuleError> {
        self.moves_at(self.position(), seat)
    }

    fn moves_at(&self, position: &ManualPosition, seat: u8) -> Result<Vec<Move>, RuleError> {
        Ok(position
            .legal_moves(&self.board, &self.rules, seat)?
            .into_iter()
            .filter(|m| {
                self.landing_nodes
                    .as_ref()
                    .is_none_or(|nodes| nodes.contains(&m.from) && nodes.contains(&m.to))
            })
            .collect())
    }
    pub fn board(&self) -> &Board {
        &self.board
    }
    pub fn rules(&self) -> &RulesConfig {
        &self.rules
    }
    pub fn position(&self) -> &ManualPosition {
        &self.states[self.cursor]
    }
    pub fn position_at(&self, cursor: usize) -> Option<&ManualPosition> {
        self.states.get(cursor)
    }

    /// Apply publicly known prior eliminations before starting a resumed game.
    pub fn set_initial_defeated(&mut self, mask: u8) -> Result<(), RuleError> {
        if mask & !15 != 0 || !self.actions.is_empty() || self.practice.is_some() {
            return Err(invalid("只能在开局前设置有效的已败席位"));
        }
        let mut position = self.states[0].clone();
        for seat in 0..4 {
            if mask & (1 << seat) != 0 {
                position.eliminate(&self.rules, seat)?;
            }
        }
        self.states[0] = position;
        Ok(())
    }

    /// Enable turn order and adjudication under this session's explicit rules.
    pub fn enable_practice(&mut self, first_seat: u8) -> Result<(), RuleError> {
        if first_seat >= 4 || !self.actions.is_empty() || self.practice.is_some() {
            return Err(invalid("练习模式只能在有效开局时启用"));
        }
        self.turn_step()?;
        if self.rules.no_capture_counting == StepCounting::Unconfirmed {
            return Err(RuleError::UnresolvedRule("no_capture_counting"));
        }
        let mut position = self.states[0].clone();
        let frame = self.adjudicate(&mut position, first_seat, 0, [0; 4], false)?;
        self.rules.first_seat = Some(first_seat);
        self.states[0] = position;
        self.practice = Some(Practice {
            first_seat,
            frames: vec![frame],
        });
        Ok(())
    }

    pub fn practice_status(&self) -> Option<PracticeStatus> {
        self.practice_status_at(self.cursor)
    }

    pub fn practice_status_at(&self, cursor: usize) -> Option<PracticeStatus> {
        self.practice
            .as_ref()?
            .frames
            .get(cursor)
            .map(|frame| frame.status)
    }

    fn turn_step(&self) -> Result<u8, RuleError> {
        match self.rules.turn_direction {
            TurnDirection::CounterClockwise => Ok(1),
            TurnDirection::Clockwise => Ok(3),
            TurnDirection::Unconfirmed => Err(RuleError::UnresolvedRule("turn_direction")),
        }
    }

    fn adjudicate(
        &self,
        position: &mut ManualPosition,
        mut actor: u8,
        quiet_plies: u16,
        quiet_by: [u16; 4],
        draw: bool,
    ) -> Result<PracticeFrame, RuleError> {
        if self.rules.team_victory != TeamVictory::BothOpponentsDefeated {
            return Err(RuleError::UnresolvedRule("team_victory"));
        }
        let step = self.turn_step()?;
        loop {
            let active_teams = [0, 1].map(|team| {
                (0..4).any(|seat| !position.defeated()[seat] && self.rules.seat_teams[seat] == team)
            });
            if active_teams != [true, true] {
                let winner_team = match active_teams {
                    [true, false] => Some(0),
                    [false, true] => Some(1),
                    _ => None,
                };
                return Ok(PracticeFrame {
                    status: PracticeStatus {
                        active_seat: None,
                        winner_team,
                        finished: true,
                        quiet_plies,
                    },
                    quiet_by,
                });
            }
            if !position.defeated()[usize::from(actor)] {
                if !self.moves_at(position, actor)?.is_empty() {
                    return Ok(PracticeFrame {
                        status: PracticeStatus {
                            active_seat: (!draw).then_some(actor),
                            winner_team: None,
                            finished: draw,
                            quiet_plies,
                        },
                        quiet_by,
                    });
                }
                position.eliminate(&self.rules, actor)?;
            }
            actor = (actor + step) % 4;
        }
    }

    pub fn initial_defeated_mask(&self) -> u8 {
        self.states[0]
            .defeated()
            .into_iter()
            .enumerate()
            .fold(0, |mask, (seat, defeated)| {
                mask | (u8::from(defeated) << seat)
            })
    }

    pub fn initial_pieces(&self) -> &[PlacedPiece] {
        self.states[0].pieces()
    }
    pub fn history(&self) -> &[PlayAction] {
        &self.actions
    }
    pub fn effects(&self) -> &[ManualEffect] {
        &self.effects
    }
    pub fn cursor(&self) -> usize {
        self.cursor
    }
    pub fn play(&mut self, seat: u8, from: u16, to: u16) -> Result<ManualEffect, RuleError> {
        if self
            .landing_nodes
            .as_ref()
            .is_some_and(|nodes| !nodes.contains(&from) || !nodes.contains(&to))
        {
            return Err(invalid("不可落子的路径点或旧公路扩展点，操作已拒绝"));
        }
        if self.cursor >= 10_000 {
            return Err(invalid("0.1单局最多10000步，请另存后新建"));
        }
        if self
            .practice_status()
            .is_some_and(|status| status.active_seat != Some(seat))
        {
            return Err(invalid("当前并非该方的走子回合"));
        }
        let mut next = self.position().clone();
        let mut effect = next.apply(&self.board, &self.rules, seat, from, to)?;
        if let Some(practice) = &self.practice {
            let prior = practice.frames[self.cursor];
            let quiet_plies = if effect.battle.is_none() {
                prior.status.quiet_plies + 1
            } else {
                0
            };
            let mut quiet_by = if effect.battle.is_none() {
                prior.quiet_by
            } else {
                [0; 4]
            };
            quiet_by[usize::from(seat)] += u16::from(effect.battle.is_none());
            let draw_steps = match self.rules.no_capture_counting {
                StepCounting::GlobalPlies => quiet_plies,
                StepCounting::PerPlayerMoves => quiet_by[usize::from(seat)],
                StepCounting::Unconfirmed => {
                    return Err(RuleError::UnresolvedRule("no_capture_counting"))
                }
            };
            let actor = (seat + self.turn_step()?) % 4;
            let frame = self.adjudicate(
                &mut next,
                actor,
                quiet_plies,
                quiet_by,
                draw_steps >= self.rules.no_capture_draw_steps,
            )?;
            effect.defeated = next.defeated();
            let practice = self.practice.as_mut().expect("practice frame exists");
            practice.frames.truncate(self.cursor + 1);
            practice.frames.push(frame);
        }
        self.actions.truncate(self.cursor);
        self.effects.truncate(self.cursor);
        self.states.truncate(self.cursor + 1);
        self.actions.push(PlayAction { seat, from, to });
        self.effects.push(effect.clone());
        self.states.push(next);
        self.cursor += 1;
        Ok(effect)
    }
    pub fn seek(&mut self, cursor: usize) -> Result<(), RuleError> {
        if cursor > self.actions.len() {
            return Err(invalid("回放步数超出历史"));
        }
        self.cursor = cursor;
        Ok(())
    }
    pub fn reset(&mut self) {
        self.cursor = 0;
        self.actions.clear();
        self.effects.clear();
        self.states.truncate(1);
        if let Some(practice) = &mut self.practice {
            practice.frames.truncate(1);
        }
    }
    pub fn save_json(&self) -> Result<String, RuleError> {
        self.serialize_save(
            self.source_board.as_ref().unwrap_or(&self.board),
            Some(if self.play_profile.is_some() { 2 } else { 1 }),
            None,
        )
    }

    /// Exports a versioned application board independently of the move generator's representation.
    pub fn save_versioned(
        &self,
        board: &impl Serialize,
        board_version: u32,
    ) -> Result<String, RuleError> {
        self.serialize_save(board, None, Some(board_version))
    }

    fn serialize_save(
        &self,
        board: &impl Serialize,
        schema_version: Option<u32>,
        board_version: Option<u32>,
    ) -> Result<String, RuleError> {
        serde_json::to_string_pretty(&Save {
            format: "junqi-vplay".into(),
            schema_version,
            save_version: board_version.map(|_| SAVE_VERSION),
            board_version,
            mode: "manual_open_test".into(),
            experimental_rules_accepted: true,
            board,
            rules: self.rules.clone(),
            initial_pieces: self.initial_pieces().to_vec(),
            actions: self.actions.clone(),
            cursor: self.cursor,
            play_profile: self.play_profile.clone(),
            practice_first_seat: self.practice.as_ref().map(|practice| practice.first_seat),
            initial_defeated: self.initial_defeated_mask(),
        })
        .map_err(|e| invalid(e.to_string()))
    }
    /// Replays the complete future branch, not just the visible cursor prefix.
    pub fn load_json(board: Board, json: &str) -> Result<Self, RuleError> {
        let save: Save = Save::parse(json)?;
        if (save.schema_version, save.save_version, save.board_version) != (Some(1), None, None) {
            return Err(invalid("不支持的存档版本"));
        }
        if save.board != board {
            return Err(invalid("存档棋盘与本机data/board.json不一致，拒绝替换拓扑"));
        }
        let mut session = Self::new(board, save.rules, save.initial_pieces)?;
        session.set_initial_defeated(save.initial_defeated)?;
        if let Some(seat) = save.practice_first_seat {
            session.enable_practice(seat)?;
        }
        for (index, a) in save.actions.iter().enumerate() {
            session
                .play(a.seat, a.from, a.to)
                .map_err(|e| invalid(format!("第{}步重放失败：{e}", index + 1)))?;
        }
        session.seek(save.cursor)?;
        Ok(session)
    }

    pub fn load_with_policy(
        source: Board,
        runtime: Board,
        landing: BTreeSet<u16>,
        profile: String,
        json: &str,
    ) -> Result<Self, RuleError> {
        let save: Save = Save::parse(json)?;
        match (save.schema_version, save.save_version, save.board_version) {
            (Some(1), None, None) => (),
            (Some(2), None, None) => save.require_profile(&profile)?,
            _ => return Err(invalid("不支持的存档版本")),
        }
        if save.board != source {
            return Err(invalid("存档原始棋盘与本机board.json不同，拒绝替换"));
        }
        Self::replay_policy_save(source, runtime, landing, profile, save)
    }

    /// Migrates canonical legacy saves and verifies versioned saves against the active board.
    pub fn load_versioned_with_policy(
        runtime: Board,
        landing: BTreeSet<u16>,
        profile: String,
        board: &impl Serialize,
        board_version: u32,
        legacy_source: &Board,
        json: &str,
    ) -> Result<Self, RuleError> {
        let save: Save<serde_json::Value> = Save::parse(json)?;
        match (save.schema_version, save.save_version, save.board_version) {
            (Some(version @ (1 | 2)), None, None) => {
                if version == 2 {
                    save.require_profile(&profile)?;
                }
                let original: Board = serde_json::from_value(save.board.clone())
                    .map_err(|e| invalid(format!("旧存档棋盘无效：{e}")))?;
                if &original != legacy_source {
                    return Err(invalid("旧存档棋盘与兼容棋盘不一致"));
                }
            }
            (None, Some(SAVE_VERSION), Some(version)) if version == board_version => {
                save.require_profile(&profile)?;
                let active = serde_json::to_value(board).map_err(|e| invalid(e.to_string()))?;
                if save.board != active {
                    return Err(invalid("存档棋盘与本机棋盘不一致"));
                }
            }
            _ => return Err(invalid("不支持的存档版本或棋盘版本")),
        }
        Self::replay_policy_save(runtime.clone(), runtime, landing, profile, save)
    }

    fn replay_policy_save<B>(
        source: Board,
        runtime: Board,
        landing: BTreeSet<u16>,
        profile: String,
        save: Save<B>,
    ) -> Result<Self, RuleError> {
        let mut session = Self::with_policy(
            source,
            runtime,
            save.rules,
            save.initial_pieces,
            landing,
            profile,
        )?;
        session.set_initial_defeated(save.initial_defeated)?;
        if let Some(seat) = save.practice_first_seat {
            session.enable_practice(seat)?;
        }
        for (i, a) in save.actions.iter().enumerate() {
            session.play(a.seat, a.from, a.to).map_err(|e| {
                invalid(format!(
                    "第{}步不兼容新棋位/铁路或规则，重放失败：{e}；原存档未修改",
                    i + 1
                ))
            })?;
        }
        session.seek(save.cursor)?;
        Ok(session)
    }
}
