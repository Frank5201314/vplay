//! Isolated authority for a LAN game. A room never changes the desktop's local study.
use crate::{computer_game::practice_rules, invalid, number, App, VisualLayout, VplayBoard};
use junqi_core::RuleError;
use rand::{rngs::OsRng, RngCore};
use serde::Serialize;
use serde_json::{json, Value};

const ORDER: [u8; 4] = [0, 1, 2, 3];

#[derive(Clone, Serialize)]
pub struct RoomInvite {
    pub seats: Vec<u8>,
    pub key: String,
}

struct ViewAnalysis {
    room_revision: u64,
    cursor: usize,
    app: App,
}

struct Player {
    invite: RoomInvite,
    analysis: Option<ViewAnalysis>,
}

#[derive(Serialize)]
struct UndoVote {
    requester: usize,
    approved: Vec<bool>,
}

pub struct LanRoom {
    app: App,
    board: VplayBoard,
    layout: VisualLayout,
    players: Vec<Player>,
    revision: u64,
    undo: Option<UndoVote>,
}

impl LanRoom {
    pub fn new(
        board: VplayBoard,
        layout: VisualLayout,
        player_count: u8,
        seed: u64,
    ) -> Result<Self, RuleError> {
        let groups: &[&[u8]] = match player_count {
            2 => &[&[0, 2], &[1, 3]],
            4 => &[&[0], &[1], &[2], &[3]],
            _ => return Err(invalid("联机房间仅支持 2 人各控一队或 4 人各控一方")),
        };
        let mut app = App::with_board_v3(board.clone(), layout.clone())?;
        let pieces = app.quick_position(seed)?;
        let mut game = app.session_new(practice_rules(app.default_rules()), pieces)?;
        game.enable_practice(0)?;
        app.session = Some(game);
        let players = groups
            .iter()
            .map(|seats| Player {
                invite: RoomInvite {
                    seats: seats.to_vec(),
                    key: new_room_key(),
                },
                analysis: None,
            })
            .collect();
        Ok(Self {
            app,
            board,
            layout,
            players,
            revision: 0,
            undo: None,
        })
    }

    pub fn invites(&self) -> Vec<RoomInvite> {
        self.players
            .iter()
            .map(|player| player.invite.clone())
            .collect()
    }

    fn player(&self, key: &str) -> Result<usize, RuleError> {
        self.players
            .iter()
            .position(|player| player.invite.key == key)
            .ok_or_else(|| invalid("房间凭证无效"))
    }

    fn require_revision(&self, request: &Value) -> Result<(), RuleError> {
        if number(request, "revision")? != self.revision {
            return Err(invalid("房间状态已更新，请同步后再操作"));
        }
        Ok(())
    }

    fn cursor(&self, request: &Value) -> Result<usize, RuleError> {
        let head = self.session().cursor();
        if request["cursor"].is_null() {
            return Ok(head);
        }
        let cursor =
            usize::try_from(number(request, "cursor")?).map_err(|_| invalid("复盘手数无效"))?;
        if cursor > head {
            return Err(invalid("复盘手数越界，请重新同步房间"));
        }
        Ok(cursor)
    }

    fn session(&self) -> &junqi_sim::PlaySession {
        self.app
            .session
            .as_ref()
            .expect("room always owns its game")
    }

    fn session_mut(&mut self) -> &mut junqi_sim::PlaySession {
        self.app
            .session
            .as_mut()
            .expect("room always owns its game")
    }

    fn snapshot(
        &self,
        player: usize,
        cursor: usize,
        include_layout: bool,
    ) -> Result<Value, RuleError> {
        let session = self.session();
        let latest = session.cursor();
        let positions = session
            .position_at(cursor)
            .ok_or_else(|| invalid("复盘手数无效"))?;
        let turn = session.practice_status().expect("room uses practice turns");
        let analysis_seat = session
            .history()
            .get(cursor)
            .filter(|_| cursor < latest)
            .map(|action| action.seat)
            .or(turn.active_seat);
        let seats = &self.players[player].invite.seats;
        let can_move = cursor == latest
            && turn
                .active_seat
                .is_some_and(|active| seats.contains(&active));
        let legal = if can_move {
            session.legal_moves(turn.active_seat.expect("controlled active seat"))?
        } else {
            vec![]
        };
        let mut value = json!({
            "room_protocol": 1, "revision": self.revision,
            "player": player, "seats_controlled": seats,
            "cursor": cursor, "latest": latest, "pieces": positions.pieces(),
            "evaluation": self.app.open_evaluation_at(cursor)?,
            "turn": turn, "analysis_seat": analysis_seat, "undo": self.undo,
            "history": &session.history()[..latest],
            "legal": legal,
        });
        if include_layout {
            value["layout"] = json!(self.app.layout);
            value["drawing"] = json!(self.app.drawing);
            value["seats"] = json!(self.board.seats);
        }
        Ok(value)
    }

    fn changed(&mut self) {
        self.revision += 1;
        // Dropping the App cancels its own in-progress engine worker through AnalysisManager.
        for player in &mut self.players {
            player.analysis = None;
        }
    }

    fn play(&mut self, player: usize, request: &Value) -> Result<(), RuleError> {
        self.require_revision(request)?;
        let seat = self
            .session()
            .practice_status()
            .and_then(|status| status.active_seat)
            .ok_or_else(|| invalid("房间棋局已经结束"))?;
        if !self.players[player].invite.seats.contains(&seat) {
            return Err(invalid("当前还没有轮到你控制的座位"));
        }
        let from = u16::try_from(number(request, "from")?).map_err(|_| invalid("起点无效"))?;
        let to = u16::try_from(number(request, "to")?).map_err(|_| invalid("终点无效"))?;
        self.session_mut().play(seat, from, to)?;
        self.undo = None;
        self.changed();
        Ok(())
    }

    fn undo_vote(&mut self, player: usize, request: &Value) -> Result<(), RuleError> {
        self.require_revision(request)?;
        match request["vote"].as_str() {
            Some("request") => {
                if self.session().cursor() == 0 || self.undo.is_some() {
                    return Err(invalid("当前无法再提出悔棋"));
                }
                let mut approved = vec![false; self.players.len()];
                approved[player] = true;
                self.undo = Some(UndoVote {
                    requester: player,
                    approved,
                });
            }
            Some("agree") => {
                let vote = self
                    .undo
                    .as_mut()
                    .ok_or_else(|| invalid("当前没有待确认的悔棋"))?;
                vote.approved[player] = true;
                if vote.approved.iter().all(|&approved| approved) {
                    let cursor = self.session().cursor() - 1;
                    self.session_mut().seek(cursor)?;
                    self.undo = None;
                }
            }
            Some("deny") if self.undo.is_some() => self.undo = None,
            _ => return Err(invalid("没有可处理的悔棋请求")),
        }
        self.changed();
        Ok(())
    }

    fn analysis_start(
        &mut self,
        player: usize,
        request: &Value,
        cursor: usize,
    ) -> Result<Value, RuleError> {
        self.require_revision(request)?;
        let mut source = self.session().clone();
        let seat = source
            .history()
            .get(cursor)
            .filter(|_| cursor < source.cursor())
            .map(|action| action.seat)
            .or_else(|| {
                source
                    .practice_status()
                    .and_then(|status| status.active_seat)
            })
            .ok_or_else(|| invalid("终局后请向前回看一手再分析"))?;
        source.seek(cursor)?;
        let depth = number(request, "depth")?;
        let budget = match depth {
            1..=3 => 20_000,
            4..=6 => 100_000,
            7..=10 => 500_000,
            _ => return Err(invalid("搜索深度须为 1–10 层")),
        };
        let mut app = App::with_board_v3(self.board.clone(), self.layout.clone())?;
        app.session = Some(source);
        let analysis = app.start_analysis(&json!({
            "root_seat": seat, "order": ORDER, "max_depth": depth, "node_budget": budget,
            "configured_contacts": true
        }))?;
        self.players[player].analysis = Some(ViewAnalysis {
            room_revision: self.revision,
            cursor,
            app,
        });
        Ok(analysis)
    }

    pub fn dispatch(&mut self, key: &str, request: Value) -> Result<Value, RuleError> {
        let player = self.player(key)?;
        if request["room_protocol"] != 1 {
            return Err(invalid("联机房间协议版本不兼容"));
        }
        let latest = self.session().cursor();
        match request["op"].as_str() {
            Some("state") => {
                let cursor = self.cursor(&request)?;
                if request["layout"] != true
                    && request["since_revision"].as_u64() == Some(self.revision)
                {
                    return Ok(json!({"unchanged":true,"room_protocol":1}));
                }
                self.snapshot(player, cursor, request["layout"] == true)
            }
            Some("play") => {
                self.play(player, &request)?;
                self.snapshot(player, self.session().cursor(), false)
            }
            Some("undo_vote") => {
                self.undo_vote(player, &request)?;
                self.snapshot(player, self.session().cursor(), false)
            }
            Some("analysis_start") => self.analysis_start(player, &request, self.cursor(&request)?),
            Some("analysis" | "analysis_preview" | "analysis_stop") => {
                let cursor = self.cursor(&request)?;
                let Some(view) = self.players[player]
                    .analysis
                    .as_ref()
                    .filter(|view| view.room_revision == self.revision && view.cursor == cursor)
                else {
                    return Ok(json!({"analysis": null}));
                };
                match request["op"].as_str() {
                    Some("analysis_preview") => view.app.preview_analysis_line(&request),
                    Some("analysis_stop") => {
                        view.app.analysis.stop();
                        Ok(json!({"analysis": view.app.analysis_status()}))
                    }
                    _ => Ok(json!({"analysis": view.app.analysis_status()})),
                }
            }
            Some("save") => {
                let mut save: Value = serde_json::from_str(&self.app.save()?)
                    .map_err(|error| invalid(error.to_string()))?;
                save["actions"]
                    .as_array_mut()
                    .expect("V-Play saves have actions")
                    .truncate(latest);
                Ok(save)
            }
            _ => Err(invalid("未知房间操作")),
        }
    }
}

fn new_room_key() -> String {
    let mut entropy = [0u8; 24];
    OsRng.fill_bytes(&mut entropy);
    entropy.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(count: u8) -> LanRoom {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        LanRoom::new(
            VplayBoard::load(root.join("vplay-board.json")).unwrap(),
            VisualLayout::from_json(
                &std::fs::read_to_string(root.join("board-layout.json")).unwrap(),
            )
            .unwrap(),
            count,
            1049,
        )
        .unwrap()
    }

    #[test]
    fn two_players_cannot_move_each_others_pieces_and_undo_requires_agreement() {
        let mut room = room(2);
        let [host, guest] = room.invites().try_into().ok().unwrap();
        let state = room
            .dispatch(&host.key, json!({"room_protocol":1,"op":"state"}))
            .unwrap();
        assert_eq!(state["seats_controlled"], json!([0, 2]));
        let action = &state["legal"][0];
        let play = json!({"room_protocol":1,"op":"play","revision":0,"from":action["from"],"to":action["to"]});
        assert!(room.dispatch("invalid", play.clone()).is_err());
        assert!(room.dispatch(&guest.key, play.clone()).is_err());
        let moved = room.dispatch(&host.key, play.clone()).unwrap();
        assert_eq!(moved["latest"], 1);
        assert_eq!(moved["turn"]["active_seat"], 1);
        assert!(room.dispatch(&host.key, play).is_err());
        let pending = room
            .dispatch(
                &host.key,
                json!({"room_protocol":1,"op":"undo_vote","revision":1,"vote":"request"}),
            )
            .unwrap();
        assert_eq!(pending["latest"], 1);
        let restored = room
            .dispatch(
                &guest.key,
                json!({"room_protocol":1,"op":"undo_vote","revision":2,"vote":"agree"}),
            )
            .unwrap();
        assert_eq!(restored["latest"], 0);
        assert_eq!(restored["history"], json!([]));
        assert_eq!(restored["pieces"], state["pieces"]);
        assert_eq!(
            room.dispatch(&guest.key, json!({"room_protocol":1,"op":"save"}))
                .unwrap()["actions"],
            json!([])
        );
    }

    #[test]
    fn four_players_own_distinct_seats() {
        let mut room = room(4);
        let invites = room.invites();
        for (index, invite) in invites.iter().enumerate() {
            let snapshot = room
                .dispatch(&invite.key, json!({"room_protocol":1,"op":"state"}))
                .unwrap();
            assert_eq!(snapshot["seats_controlled"], json!([index]));
            assert_eq!(snapshot["pieces"].as_array().unwrap().len(), 100);
            assert_eq!(snapshot["legal"].as_array().unwrap().is_empty(), index != 0);
        }
        let keys: std::collections::BTreeSet<_> =
            invites.iter().map(|invite| &invite.key).collect();
        assert_eq!(keys.len(), 4);
    }
}
