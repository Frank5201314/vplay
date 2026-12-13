use crate::{invalid, save, supported, App, VplayBoard};
use junqi_core::{Board, RuleError};
use junqi_sim::PlaySession;
use serde::Deserialize;
use serde_json::{json, Value};

const MAX_SAFE_SEQUENCE: u64 = (1 << 53) - 1;

#[derive(Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct LiveFeed {
    format: String,
    live_version: u32,
    game_id: String,
    sequence: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    active_seat: Option<u8>,
    turn_order: Option<[u8; 4]>,
    save: Value,
}

impl LiveFeed {
    fn parse(value: &Value) -> Result<Self, RuleError> {
        let mut feed = Self::deserialize(value)
            .map_err(|error| invalid(format!("直播棋谱 JSON 无效：{error}")))?;
        if feed.format != "junqi-vplay-live" || feed.live_version != 1 {
            return Err(invalid("不支持的直播棋谱格式或版本"));
        }
        if feed.game_id.trim().is_empty()
            || feed.sequence > MAX_SAFE_SEQUENCE
            || feed.active_seat.is_some_and(|seat| seat > 3)
        {
            return Err(invalid("直播棋谱的棋局标识、序号或行动座位无效"));
        }
        if !feed.save.is_object() {
            return Err(invalid("直播棋谱缺少完整的 V-Play 复盘存档"));
        }
        if let Some(order) = &mut feed.turn_order {
            let mut distinct = *order;
            distinct.sort_unstable();
            if distinct != [0, 1, 2, 3] {
                return Err(invalid("直播棋谱的四方行动顺序须列出四个不同座位"));
            }
            let start = order.iter().position(|&seat| seat == 0).unwrap_or_default();
            order.rotate_left(start);
        }
        Ok(feed)
    }

    fn analysis_context(&self) -> LiveAnalysisContext {
        LiveAnalysisContext {
            active_seat: self.active_seat,
            turn_order: self.turn_order,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LiveAnalysisContext {
    active_seat: Option<u8>,
    turn_order: Option<[u8; 4]>,
}

pub(crate) struct LiveFollow {
    feed: LiveFeed,
    local_session: Option<PlaySession>,
    local_computer: Option<crate::computer_game::ComputerGame>,
    paused_at: Option<LiveAnalysisContext>,
}

impl LiveFollow {
    pub(crate) fn following_latest(&self) -> bool {
        self.paused_at.is_none()
    }

    pub(crate) fn state(&self) -> Value {
        let mut state = json!({
            "game_id": self.feed.game_id,
            "sequence": self.feed.sequence,
            "active_seat": self.feed.active_seat,
            "following_latest": self.following_latest(),
        });
        if let Some(order) = self.feed.turn_order {
            state["turn_order"] = json!(order);
        }
        state
    }
}

fn load_live_session(
    feed: &LiveFeed,
    runtime: Option<&Board>,
    board: Option<&VplayBoard>,
) -> Result<PlaySession, RuleError> {
    let (Some(runtime), Some(board)) = (runtime, board) else {
        return Err(invalid("直播跟随需要棋盘 v3"));
    };
    let mut session = save::load_v3(runtime.clone(), board, &feed.save.to_string())?;
    supported(session.rules(), board.seat_teams())?;
    session.seek(session.history().len())?;
    Ok(session)
}

impl App {
    pub(crate) fn start_live(&mut self, value: &Value) -> Result<(), RuleError> {
        if self.live.is_some() {
            return Err(invalid("请先停止当前直播跟随"));
        }
        let feed = LiveFeed::parse(value)?;
        let session = load_live_session(&feed, self.runtime.as_ref(), self.board_v3.as_ref())?;
        let local_session = self.session.replace(session);
        self.live = Some(LiveFollow {
            feed,
            local_session,
            local_computer: self.computer.take(),
            paused_at: None,
        });
        Ok(())
    }

    /// Reports whether the displayed position or its live analysis context changed.
    pub(crate) fn update_live(&mut self, value: &Value) -> Result<bool, RuleError> {
        let (Some(follow), Some(current)) = (&mut self.live, &self.session) else {
            return Err(invalid("请先开始直播跟随"));
        };
        let feed = LiveFeed::parse(value)?;
        if feed.game_id != follow.feed.game_id {
            return Err(invalid("直播来源已切换棋局，请停止后重新连接"));
        }
        if feed == follow.feed {
            return Ok(false);
        }
        if feed.sequence <= follow.feed.sequence {
            return Err(invalid("直播棋谱序号过旧或与已接受内容冲突"));
        }
        let context_changed = feed.analysis_context() != follow.feed.analysis_context();
        if feed.save == follow.feed.save {
            // A publisher may advance just the feed sequence or turn metadata.
            // The identical save already passed a full replay on acceptance.
            follow.feed = feed;
            return Ok(follow.following_latest() && context_changed);
        }
        let mut next = load_live_session(&feed, self.runtime.as_ref(), self.board_v3.as_ref())?;
        if next.initial_pieces() != current.initial_pieces() || next.rules() != current.rules() {
            return Err(invalid("直播棋谱的初始局面或规则发生变化"));
        }
        if !next.history().starts_with(current.history()) {
            return Err(invalid("直播棋谱缩短或改写了已接受的走棋历史"));
        }
        let changed =
            follow.following_latest() && (next.cursor() != current.cursor() || context_changed);
        if !follow.following_latest() {
            next.seek(current.cursor())?;
        }
        follow.feed = feed;
        self.session = Some(next);
        Ok(changed)
    }

    pub(crate) fn pause_live(&mut self) -> Result<(), RuleError> {
        let follow = self
            .live
            .as_mut()
            .ok_or_else(|| invalid("尚未开始直播跟随"))?;
        follow
            .paused_at
            .get_or_insert_with(|| follow.feed.analysis_context());
        Ok(())
    }

    pub(crate) fn resume_live(&mut self) -> Result<bool, RuleError> {
        let (Some(follow), Some(session)) = (&mut self.live, &mut self.session) else {
            return Err(invalid("尚未开始直播跟随"));
        };
        let latest = session.history().len();
        let changed = session.cursor() != latest
            || follow
                .paused_at
                .is_some_and(|paused| paused != follow.feed.analysis_context());
        session.seek(latest)?;
        follow.paused_at = None;
        Ok(changed)
    }

    pub(crate) fn stop_live(&mut self) -> Result<(), RuleError> {
        let follow = self
            .live
            .take()
            .ok_or_else(|| invalid("尚未开始直播跟随"))?;
        self.session = follow.local_session;
        self.computer = follow.local_computer;
        Ok(())
    }
}
