//! One player against the other three seats. In four-dark games, each
//! computer receives only its own ranks and public observations.
use crate::{analysis::VisibleDomain, invalid, number, App};
use junqi_core::{
    movegen::Move, Board, NodeKind, RevealScope, RuleError, RulesConfig, StepCounting, TeamVictory,
    TurnDirection,
};
use junqi_engine::dark::{analyze_with_reply_scope, DarkParameters, ReplyScope};
use junqi_engine::open::{analyze_with_style, Parameters, SearchStyle};
use junqi_sim::{PlaySession, PracticeStatus};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{atomic::AtomicBool, Arc};

/// Explicit house rules for local V-Play games and rooms. A caller chooses the
/// starting seat separately. Movement and layouts still use the active board.
pub fn practice_rules(mut base: RulesConfig) -> RulesConfig {
    base.flag_capture_requires_cleared_mines = Some(false);
    base.commander_death_reveals_flag = Some(true);
    base.turn_direction = TurnDirection::CounterClockwise;
    base.defeated_pieces_remain = Some(false);
    base.defeated_pieces_passable = Some(false);
    base.defeated_pieces_capturable = Some(false);
    base.battle_reveal_scope = RevealScope::Nobody;
    base.defeated_piece_visibility = RevealScope::Nobody;
    base.team_victory = TeamVictory::BothOpponentsDefeated;
    base.no_capture_counting = StepCounting::GlobalPlies;
    base.ally_identities_visible = false;
    base
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ComputerGame {
    pub(crate) human_seat: u8,
    first_seat: u8,
    seed: u64,
    reports: Vec<Option<EngineWork>>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
enum EngineWork {
    DarkSamples(u16),
    OpenDepth(u8),
}

impl ComputerGame {
    pub(crate) fn valid_for(&self, session: &PlaySession) -> bool {
        self.human_seat < 4
            && session.practice_status().is_some()
            && session.rules().first_seat == Some(self.first_seat)
            && self.reports.len() == session.history().len()
    }

    pub(crate) fn new(human_seat: u8, first_seat: u8, seed: u64) -> Self {
        Self {
            human_seat,
            first_seat,
            seed,
            reports: Vec::new(),
        }
    }

    fn record(&mut self, cursor: usize, work: Option<EngineWork>) {
        self.reports.truncate(cursor);
        self.reports.push(work);
    }

    fn previous_decision(&self, session: &PlaySession) -> Option<usize> {
        session.history()[..session.cursor()]
            .iter()
            .rposition(|action| action.seat == self.human_seat)
    }

    fn display(&self, session: &PlaySession, status: PracticeStatus) -> Value {
        let cursor = session.cursor();
        let in_history = cursor != session.history().len();
        let work = cursor
            .checked_sub(1)
            .and_then(|index| self.reports.get(index))
            .copied()
            .flatten();
        let (last_samples, last_depth) = match work {
            Some(EngineWork::DarkSamples(samples)) => (Some(samples), None),
            Some(EngineWork::OpenDepth(depth)) => (None, Some(depth)),
            None => (None, None),
        };
        json!({
            "human_seat": self.human_seat,
            "first_seat": self.first_seat,
            "active_seat": status.active_seat,
            "winner_team": status.winner_team,
            "finished": status.finished,
            "quiet_plies": status.quiet_plies,
            "thinking": !in_history && status.active_seat.is_some_and(|seat| seat != self.human_seat),
            "can_play": status.active_seat == Some(self.human_seat),
            "can_undo": self.previous_decision(session).is_some(),
            "in_history": in_history,
            "turn_order": turn_order(session.rules()),
            "last_engine_samples": last_samples,
            "last_engine_depth": last_depth,
        })
    }
}

impl App {
    pub(crate) fn computer_state(&self) -> Value {
        let Some((game, session)) = self.computer.as_ref().zip(self.session.as_ref()) else {
            return Value::Null;
        };
        session
            .practice_status()
            .map_or(Value::Null, |status| game.display(session, status))
    }

    pub(crate) fn computer_play(&mut self, request: &Value) -> Result<(), RuleError> {
        let from = node(request, "from")?;
        let to = node(request, "to")?;
        let (game, session) = self
            .computer
            .as_mut()
            .zip(self.session.as_mut())
            .ok_or_else(|| invalid("请先开启人机对局"))?;
        let cursor = session.cursor();
        session.play(game.human_seat, from, to)?;
        game.record(cursor, None);
        self.dark.discard_after(cursor);
        Ok(())
    }

    pub(crate) fn computer_step(&mut self) -> Result<(), RuleError> {
        let (game, session) = self
            .computer
            .as_ref()
            .zip(self.session.as_ref())
            .ok_or_else(|| invalid("请先开启人机对局"))?;
        if session.cursor() != session.history().len() {
            return Err(invalid("复盘位置暂停电脑走子"));
        }
        let seat = session
            .practice_status()
            .and_then(|status| status.active_seat)
            .filter(|&seat| seat != game.human_seat)
            .ok_or_else(|| invalid("当前没有电脑方需要走子"))?;
        let (board, landing) = self.study_board()?;
        let candidates = session.legal_moves(seat)?;
        let (selected, work) = if self.dark.perspective.is_some() {
            self.dark_computer_move(board, landing, game, session, seat, &candidates)?
        } else if let Some((selected, work)) = self.open_computer_move(landing, seat, &candidates) {
            (selected, Some(work))
        } else {
            (
                choose(board, landing, session, seat, &candidates, &BTreeMap::new())
                    .ok_or_else(|| invalid("电脑方没有可执行的合法走法"))?,
                None,
            )
        };

        let (game, session) = self
            .computer
            .as_mut()
            .zip(self.session.as_mut())
            .ok_or_else(|| invalid("人机对局已结束"))?;
        let cursor = session.cursor();
        session.play(seat, selected.from, selected.to)?;
        game.record(cursor, work);
        Ok(())
    }

    fn open_computer_move(
        &self,
        landing: &BTreeSet<u16>,
        seat: u8,
        candidates: &[Move],
    ) -> Option<(Move, EngineWork)> {
        let (board, rules, info) = self.open_context(seat).ok()?;
        let domain = VisibleDomain::new(board.clone(), rules.clone(), landing.clone())
            .ok()?
            .using_configured_contacts();
        let report = analyze_with_style(
            &domain,
            &info,
            Parameters {
                root_seat: seat,
                order: turn_order(rules),
                seat_teams: rules.seat_teams,
                max_depth: 3,
                node_budget: 256,
            },
            SearchStyle::Pressure,
            Arc::new(AtomicBool::new(false)),
            |_| {},
        )
        .ok()?;
        let selected = report.root_scores.iter().find_map(|row| {
            candidates
                .iter()
                .find(|action| action.from == row.action.from && action.to == row.action.to)
        })?;
        Some((*selected, EngineWork::OpenDepth(report.completed_depth)))
    }

    fn dark_computer_move(
        &self,
        board: &Board,
        landing: &BTreeSet<u16>,
        game: &ComputerGame,
        session: &PlaySession,
        seat: u8,
        candidates: &[Move],
    ) -> Result<(Move, Option<EngineWork>), RuleError> {
        let parameters = DarkParameters {
            samples: 12,
            seed: game.seed ^ (session.cursor() as u64).wrapping_mul(0x9e3779b97f4a7c15),
            reply_seat: None,
        };
        let report = self.dark_information(seat).and_then(|dark| {
            analyze_with_reply_scope(
                board,
                landing,
                &dark.info,
                dark.rules,
                &parameters,
                &dark.constraints,
                ReplyScope::AnyOpponent,
            )
        });
        let scores = report
            .as_ref()
            .ok()
            .map(|report| {
                report
                    .candidates
                    .iter()
                    .filter_map(|item| {
                        item.score
                            .map(|score| ((item.action.from, item.action.to), score))
                    })
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or_default();
        let selected = choose(board, landing, session, seat, candidates, &scores)
            .ok_or_else(|| invalid("电脑方没有可执行的合法走法"))?;
        let work = scores
            .contains_key(&(selected.from, selected.to))
            .then_some(EngineWork::DarkSamples(parameters.samples));
        Ok((selected, work))
    }

    pub(crate) fn computer_undo(&mut self) -> Result<(), RuleError> {
        let (game, session) = self
            .computer
            .as_ref()
            .zip(self.session.as_mut())
            .ok_or_else(|| invalid("请先开启人机对局"))?;
        let cursor = game
            .previous_decision(session)
            .ok_or_else(|| invalid("还没有可悔的己方走子"))?;
        session.seek(cursor)?;
        Ok(())
    }
}

fn turn_order(rules: &RulesConfig) -> [u8; 4] {
    if rules.turn_direction == TurnDirection::Clockwise {
        [0, 3, 2, 1]
    } else {
        [0, 1, 2, 3]
    }
}

fn node(request: &Value, field: &str) -> Result<u16, RuleError> {
    u16::try_from(number(request, field)?).map_err(|_| invalid("棋位编号越界"))
}

fn choose(
    board: &Board,
    landing: &BTreeSet<u16>,
    session: &PlaySession,
    seat: u8,
    candidates: &[Move],
    scores: &BTreeMap<(u16, u16), f64>,
) -> Option<Move> {
    let (x, y, n) = board
        .nodes
        .iter()
        .filter(|node| node.seat.is_none() && landing.contains(&node.id))
        .fold((0, 0, 0), |(x, y, n), node| (x + node.x, y + node.y, n + 1));
    let score = |action: &Move| {
        let from = board.node(action.from).expect("legal source");
        let to = board.node(action.to).expect("legal target");
        let distance = |nx, ny| {
            let dx: i32 = nx * n - x;
            let dy: i32 = ny * n - y;
            (dx.abs() + dy.abs()) / n.max(1)
        };
        let territory = distance(from.x, from.y) - distance(to.x, to.y);
        let camp = if to.kind == NodeKind::Camp { 7 } else { 0 };
        let trapped = if to.kind == NodeKind::Headquarters {
            26
        } else {
            0
        };
        let revisits = session.history()[..session.cursor()]
            .iter()
            .rev()
            .filter(|&action| action.seat == seat)
            .take(4)
            .filter(|old| old.from == action.to)
            .count() as i32;
        let tactics = scores
            .get(&(action.from, action.to))
            .copied()
            .unwrap_or(if scores.is_empty() { 0.0 } else { -100_000.0 });
        tactics + f64::from(territory * 3 + camp - trapped - revisits * 19)
    };
    candidates
        .iter()
        .copied()
        .max_by(|a, b| score(a).total_cmp(&score(b)).then_with(|| b.cmp(a)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{VisualLayout, VplayBoard};
    use junqi_core::Piece;
    use junqi_sim::PlacedPiece;

    fn practice() -> App {
        let board = VplayBoard::from_json(include_str!("../../../data/vplay-board.json")).unwrap();
        let layout =
            VisualLayout::from_json(include_str!("../../../data/board-layout.json")).unwrap();
        let mut app = App::with_board_v3(board, layout).unwrap();
        let pieces = app
            .study_board()
            .unwrap()
            .0
            .nodes
            .iter()
            .filter(|node| node.layout_slot == Some(15))
            .map(|node| PlacedPiece {
                node: node.id,
                seat: node.seat.unwrap(),
                piece: Piece::Company,
            })
            .collect::<Vec<_>>();
        let mut session = app
            .session_new(practice_rules(app.default_rules()), pieces)
            .unwrap();
        session.enable_practice(0).unwrap();
        app.session = Some(session);
        app.computer = Some(ComputerGame::new(0, 0, 21147));
        app.dark.perspective = Some(0);
        app
    }

    #[test]
    fn three_engines_take_legal_turns_and_undo_rewinds_the_whole_round() {
        let mut app = practice();
        assert!(app.computer_step().is_err());
        let first = app.session.as_ref().unwrap().legal_moves(0).unwrap()[0];
        app.computer_play(&json!({"from":first.from,"to":first.to}))
            .unwrap();
        assert!(app
            .computer_play(&json!({"from":first.from,"to":first.to}))
            .is_err());
        for expected in [1, 2, 3] {
            assert_eq!(app.computer_state()["active_seat"], expected);
            app.computer_step().unwrap();
            assert_eq!(app.computer_state()["last_engine_samples"], 12);
        }
        let session = app.session.as_ref().unwrap();
        let played = session.history().to_vec();
        assert_eq!(
            played.iter().map(|action| action.seat).collect::<Vec<_>>(),
            [0, 1, 2, 3]
        );
        app.computer_undo().unwrap();
        assert_eq!(app.session.as_ref().unwrap().cursor(), 0);
        assert_eq!(app.session.as_ref().unwrap().history(), played);
        assert_eq!(app.computer_state()["in_history"], true);
        assert!(app.computer_step().is_err());
        app.session.as_mut().unwrap().seek(4).unwrap();
        assert_eq!(app.computer_state()["active_seat"], 0);
        assert_eq!(app.computer_state()["last_engine_samples"], 12);
    }

    #[test]
    fn open_computers_complete_a_visible_search() {
        let mut app = practice();
        app.dark.perspective = None;
        let first = app.session.as_ref().unwrap().legal_moves(0).unwrap()[0];
        app.computer_play(&json!({"from":first.from,"to":first.to}))
            .unwrap();
        app.computer_step().unwrap();
        let state = app.computer_state();
        assert_eq!(state["active_seat"], 2);
        assert!(state["last_engine_depth"]
            .as_u64()
            .is_some_and(|depth| depth >= 2));
        assert!(state["last_engine_samples"].is_null());
    }

    #[test]
    fn flag_reveal_reaches_each_observer_only_after_commander_is_lost() {
        let mut app = practice();
        let board = app.study_board().unwrap().0;
        let flag = board
            .nodes
            .iter()
            .find(|node| node.seat == Some(1) && node.kind == NodeKind::Headquarters)
            .unwrap()
            .id;
        let mut pieces = app.session.as_ref().unwrap().initial_pieces().to_vec();
        pieces.extend([
            PlacedPiece {
                node: 5,
                seat: 0,
                piece: Piece::Bomb,
            },
            PlacedPiece {
                node: 7,
                seat: 1,
                piece: Piece::Commander,
            },
            PlacedPiece {
                node: flag,
                seat: 1,
                piece: Piece::Flag,
            },
        ]);
        let mut session = app
            .session_new(practice_rules(app.default_rules()), pieces)
            .unwrap();
        session.enable_practice(0).unwrap();
        app.session = Some(session);

        let enemy_flag = |app: &App, viewer| {
            app.dark_information(viewer)
                .unwrap()
                .info
                .opponents
                .iter()
                .find(|token| token.node == flag)
                .unwrap()
                .known
        };
        for viewer in [0, 2, 3] {
            assert_eq!(enemy_flag(&app, viewer), None);
        }
        app.computer_play(&json!({"from":5,"to":7})).unwrap();
        for viewer in [0, 2, 3] {
            assert_eq!(enemy_flag(&app, viewer), Some(Piece::Flag));
            let info = app.dark_information(viewer).unwrap().info;
            assert!(info
                .opponents
                .iter()
                .filter(|token| token.node != flag)
                .all(|token| token.known.is_none()));
        }
        app.computer_undo().unwrap();
        assert_eq!(enemy_flag(&app, 0), None);
    }
}
