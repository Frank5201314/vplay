use crate::{
    dark::{DarkView, Mark, Projection, StudyPiece, Turn},
    invalid, number,
    quick_play::ForkPosition,
    supported, App,
};
use junqi_core::{Board, Piece, RuleError, RulesConfig};
use junqi_engine::dark::{analyze_with_reply_scope, DarkParameters, ReplyScope, TokenConstraint};
use junqi_info::InfoState;
use junqi_replay::decode_jgs_replay;
use junqi_sim::{PlacedPiece, PlayAction};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const JGS_LIMIT: usize = 128 * 1024;

#[derive(Serialize)]
struct ImportSummary {
    name: String,
    decoded_moves: usize,
    total_moves: usize,
    total_records: usize,
    stop_reason: Option<String>,
}

enum Source {
    Jgs {
        summary: ImportSummary,
        bytes: Vec<u8>,
    },
    Observations {
        perspective: u8,
    },
}

pub(crate) struct Study {
    source: Source,
    pieces: Vec<StudyPiece>,
    turns: Vec<Turn>,
    removed: Vec<u8>,
    cursor: usize,
    rules: RulesConfig,
}

pub(crate) struct OpenStudyPosition<'a> {
    pub rules: &'a RulesConfig,
    pub pieces: Vec<PlacedPiece>,
    pub defeated: u8,
}

impl Study {
    pub(crate) fn next_actor(&self) -> Option<u8> {
        self.turns
            .get(self.cursor)
            .map(|turn| turn.action.seat)
            .or_else(|| {
                self.cursor
                    .checked_sub(1)
                    .map(|index| (self.turns[index].action.seat + 1) % 4)
            })
    }

    pub(crate) fn quiet_plies(&self) -> u16 {
        self.turns[..self.cursor]
            .iter()
            .rev()
            .take_while(|turn| turn.battle.is_none())
            .count()
            .min(usize::from(u16::MAX)) as u16
    }
    pub(crate) fn coordinates(&self) -> (usize, usize) {
        (self.cursor, self.turns.len())
    }

    pub(crate) fn archived_jgs(&self) -> Option<(&str, &[u8], usize)> {
        match &self.source {
            Source::Jgs { summary, bytes } => Some((&summary.name, bytes, self.cursor)),
            Source::Observations { .. } => None,
        }
    }

    fn project(&self, board: &Board, perspective: Option<u8>) -> Result<Projection, RuleError> {
        self.project_at(board, perspective, self.cursor)
    }

    fn project_at(
        &self,
        board: &Board,
        perspective: Option<u8>,
        cursor: usize,
    ) -> Result<Projection, RuleError> {
        let mut projection = Projection::new(board, &self.pieces, perspective);
        for (cursor, turn) in self.turns.iter().take(cursor).enumerate() {
            if let Some(&removed) = self.removed.get(cursor) {
                projection.clear(removed);
            }
            projection.apply(board, &self.rules, *turn)?;
        }
        if let Some(&removed) = self.removed.get(cursor) {
            projection.clear(removed);
        }
        Ok(projection)
    }

    pub(crate) fn fork_position(
        &self,
        board: &Board,
        opening: bool,
    ) -> Result<ForkPosition, RuleError> {
        if self.recording() {
            return Err(invalid(
                "手工观察记录只含已知身份。请选择 JGS 或有完整身份的棋谱续局。",
            ));
        }
        let source_cursor = if opening { 0 } else { self.cursor };
        let projected = self.project_at(board, None, source_cursor)?;
        let pieces = projected
            .tokens
            .iter()
            .filter(|piece| !piece.captured)
            .map(|token| {
                Ok(PlacedPiece {
                    node: token.node,
                    seat: token.seat,
                    piece: token
                        .piece
                        .ok_or_else(|| invalid("棋谱没有完整的棋子身份"))?,
                })
            })
            .collect::<Result<_, RuleError>>()?;
        Ok(ForkPosition {
            pieces,
            source_cursor,
            defeated: projected.defeated,
            next_seat: self
                .turns
                .get(source_cursor)
                .map(|turn| turn.action.seat)
                .or_else(|| {
                    source_cursor
                        .checked_sub(1)
                        .map(|index| (self.turns[index].action.seat + 1) % 4)
                }),
            rules: self.rules.clone(),
        })
    }

    fn recording(&self) -> bool {
        matches!(self.source, Source::Observations { .. })
    }
}

fn seat(request: &Value, field: &str) -> Result<u8, RuleError> {
    u8::try_from(number(request, field)?)
        .ok()
        .filter(|&s| s < 4)
        .ok_or_else(|| invalid("视角或行动方必须是四个座位之一"))
}

fn node(request: &Value, field: &str) -> Result<u16, RuleError> {
    u16::try_from(number(request, field)?).map_err(|_| invalid("棋位编号越界"))
}

fn book_piece(p: &PlacedPiece) -> StudyPiece {
    StudyPiece {
        node: p.node,
        seat: p.seat,
        piece: Some(p.piece),
    }
}

fn display_name(name: &Value) -> String {
    name.as_str()
        .and_then(|name| name.rsplit(['/', '\\']).next())
        .map(|name| {
            name.chars()
                .filter(|c| !c.is_control())
                .take(120)
                .collect::<String>()
        })
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "导入棋谱.jgs".into())
}

pub(crate) struct DarkInformation<'a> {
    pub info: InfoState,
    pub rules: &'a RulesConfig,
    pub constraints: Vec<TokenConstraint>,
}

impl App {
    pub(crate) fn study_board(&self) -> Result<(&Board, &BTreeSet<u16>), RuleError> {
        self.runtime
            .as_ref()
            .zip(self.landing.as_ref())
            .ok_or_else(|| invalid("此功能需要 129 位运行棋盘"))
    }

    pub(crate) fn open_study_position(&self) -> Result<Option<OpenStudyPosition<'_>>, RuleError> {
        let Some(study) = &self.study else {
            return Ok(None);
        };
        if self.dark.perspective.is_some() || study.recording() {
            return Err(invalid("请使用当前视角的四暗分析"));
        }
        let board = self.study_board()?.0;
        let projection = study.project(board, None)?;
        let mut pieces = Vec::new();
        for token in projection.tokens.iter().filter(|token| !token.captured) {
            pieces.push(PlacedPiece {
                node: token.node,
                seat: token.seat,
                piece: token.piece.ok_or_else(|| invalid("棋谱缺少明棋身份"))?,
            });
        }
        pieces.sort_unstable_by_key(|p| p.node);
        Ok(Some(OpenStudyPosition {
            rules: &study.rules,
            pieces,
            defeated: projection.defeated,
        }))
    }

    pub(crate) fn dark_position(
        &self,
        perspective: u8,
    ) -> Result<(Projection, &RulesConfig, usize), RuleError> {
        let (board, _) = self.study_board()?;
        if let Some(study) = &self.study {
            return Ok((
                study.project(board, Some(perspective))?,
                &study.rules,
                study.cursor,
            ));
        }
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| invalid("请先打开棋谱或设置局面"))?;
        let known: Vec<_> = session.initial_pieces().iter().map(book_piece).collect();
        let mut projection = Projection::new(board, &known, Some(perspective));
        projection.defeated = session.initial_defeated_mask();
        for (index, (&action, effect)) in session
            .history()
            .iter()
            .zip(session.effects())
            .take(session.cursor())
            .enumerate()
        {
            projection.apply(
                board,
                session.rules(),
                Turn {
                    action,
                    battle: effect.battle,
                    engineer_only: false,
                },
            )?;
            let defeated = defeat_mask(effect.defeated);
            if session.rules().defeated_pieces_remain == Some(false) {
                projection.clear(defeated);
            } else {
                projection.defeated = defeated;
            }
            // The practice profile makes an explicit flag reveal public.
            // Read the actual flag location only after its seat is revealed.
            if session.practice_status().is_some() && effect.revealed_flags.iter().any(|&flag| flag)
            {
                let visible = session
                    .position_at(index + 1)
                    .expect("position for recorded turn");
                for flag in visible.pieces().iter().filter(|piece| {
                    effect.revealed_flags[usize::from(piece.seat)] && piece.piece == Piece::Flag
                }) {
                    projection.reveal_flag(flag.seat, flag.node)?;
                }
            }
        }
        Ok((projection, session.rules(), session.cursor()))
    }

    pub(crate) fn project_study_state(&self, state: &mut Value) -> Result<(), RuleError> {
        state["jgs"] = self
            .study
            .as_ref()
            .map_or(Value::Null, |study| match &study.source {
                Source::Jgs { summary, .. } => json!(summary),
                Source::Observations { .. } => Value::Null,
            });
        if let Some(study) = &self.study {
            state["has_session"] = json!(true);
            state["rules"] = json!(study.rules);
            state["cursor"] = json!(study.cursor);
            state["history"] = json!(study
                .turns
                .iter()
                .map(|turn| turn.action)
                .collect::<Vec<_>>());
        }
        if let Some(perspective) = self.dark.perspective {
            // Clear inherited open fields even if recomputing a projection fails.
            state["pieces"] = json!([]);
            state["effects"] = json!([]);
            let revealed_flags = self
                .session
                .as_ref()
                .filter(|session| session.practice_status().is_some())
                .map_or([false; 4], |session| session.position().revealed_flags());
            state["revealed_flags"] = json!(revealed_flags);
            state["dark"] = json!({"perspective":perspective, "marks":[], "inferred":[],
                "recording":self.study.as_ref().is_some_and(Study::recording)});
            let (projection, _, cursor) = self.dark_position(perspective)?;
            let mut marks = Vec::new();
            let mut inferred = Vec::new();
            for token in projection
                .tokens
                .iter()
                .filter(|p| !p.captured && p.seat != perspective)
            {
                if let Some(mark) = self.dark.mark_at(perspective, token.id, cursor) {
                    let mut entry = json!(mark);
                    entry["token_id"] = json!(token.id);
                    entry["node"] = json!(token.node);
                    marks.push(entry);
                }
                if let Some(pieces) = &token.inferred {
                    inferred.push(json!({"token_id":token.id,"node":token.node,"pieces":pieces}));
                }
            }
            state["dark"]["marks"] = json!(marks);
            state["dark"]["inferred"] = json!(inferred);
            state["pieces"] = json!(projection.pieces());
            state["effects"] = json!(projection.effects);
            state["defeated"] = json!(defeated_seats(projection.defeated));
        } else if let Some(study) = &self.study {
            let projection = study.project(self.study_board()?.0, None)?;
            state["pieces"] = json!(projection.pieces());
            state["effects"] = json!(projection.effects);
            state["defeated"] = json!(defeated_seats(projection.defeated));
        }
        Ok(())
    }

    pub(crate) fn import_jgs(&mut self, request: &Value) -> Result<(), RuleError> {
        let raw = request["bytes"]
            .as_array()
            .filter(|bytes| bytes.len() <= JGS_LIMIT)
            .ok_or_else(|| invalid("请选择不超过 128 KiB 的 .jgs 文件"))?;
        let bytes: Vec<_> = raw
            .iter()
            .map(|value| {
                value
                    .as_u64()
                    .and_then(|byte| u8::try_from(byte).ok())
                    .ok_or_else(|| invalid("JGS 文件含无效字节"))
            })
            .collect::<Result<_, _>>()?;
        let perspective = request
            .get("perspective")
            .map(|_| seat(request, "perspective"))
            .transpose()?
            .unwrap_or(0);
        let study = self.restore_archived_jgs(bytes, &display_name(&request["name"]), 0)?;
        self.session = None;
        self.study = Some(study);
        self.dark = DarkView::default();
        self.dark.perspective = Some(perspective);
        Ok(())
    }

    pub(crate) fn restore_archived_jgs(
        &self,
        bytes: Vec<u8>,
        name: &str,
        cursor: usize,
    ) -> Result<Study, RuleError> {
        if bytes.len() > JGS_LIMIT {
            return Err(invalid("请选择不超过 128 KiB 的 .jgs 文件"));
        }
        let (board, landing) = self.study_board()?;
        let rules = self.default_rules();
        let imported = decode_jgs_replay(&bytes, board, landing, &rules)
            .map_err(|error| invalid(format!("无法读入 JGS：{error}")))?;
        if cursor > imported.moves.len() {
            return Err(invalid("JGS 复盘手数越界"));
        }
        let summary = ImportSummary {
            name: display_name(&json!(name)),
            decoded_moves: imported.moves.len(),
            total_moves: imported.total_moves,
            total_records: imported.total_records,
            stop_reason: imported.stop_reason,
        };
        let mut removed = vec![0; imported.moves.len() + 1];
        for record in imported.system_records {
            if let (Some(mask), Some(seat)) =
                (removed.get_mut(record.after_move), record.removed_seat)
            {
                *mask |= 1 << seat;
            }
        }
        Ok(Study {
            source: Source::Jgs { summary, bytes },
            pieces: imported
                .initial
                .into_iter()
                .map(|p| StudyPiece {
                    node: p.node,
                    seat: p.seat,
                    piece: Some(p.piece),
                })
                .collect(),
            turns: imported
                .moves
                .into_iter()
                .map(|turn| Turn {
                    action: PlayAction {
                        seat: turn.seat,
                        from: turn.from,
                        to: turn.to,
                    },
                    battle: turn.battle,
                    engineer_only: turn.engineer_only,
                })
                .collect(),
            removed,
            cursor,
            rules,
        })
    }

    pub(crate) fn start_dark_study(&mut self, request: &Value) -> Result<(), RuleError> {
        if request["accepted"] != true {
            return Err(invalid("请先选用本地实验配置"));
        }
        let (board, landing) = self.study_board()?;
        let perspective = seat(request, "perspective")?;
        let rules: RulesConfig =
            serde_json::from_value(request["rules"].clone()).map_err(|e| invalid(e.to_string()))?;
        supported(&rules, self.default_rules().seat_teams)?;
        let mut placements: Vec<StudyPiece> = serde_json::from_value(request["pieces"].clone())
            .map_err(|e| invalid(e.to_string()))?;
        let mut occupied = BTreeSet::new();
        let mut counts = [0; 4];
        let mut known = [0; 12];
        for p in &mut placements {
            if p.seat >= 4 || !landing.contains(&p.node) || !occupied.insert(p.node) {
                return Err(invalid("摆子中有重复或不可落子的棋位"));
            }
            counts[usize::from(p.seat)] += 1;
            if counts[usize::from(p.seat)] > 25 {
                return Err(invalid("每方最多 25 枚棋子"));
            }
            if p.seat == perspective {
                let piece = p
                    .piece
                    .ok_or_else(|| invalid("本方每枚棋子都需要填写身份"))?;
                known[piece as usize] += 1;
                if known[piece as usize] > piece.standard_count() {
                    return Err(invalid("本方的棋子数量超过标准库存"));
                }
            } else {
                p.piece = None;
            }
        }
        if counts[usize::from(perspective)] == 0 {
            return Err(invalid("请至少摆上一枚本方棋子"));
        }
        placements.sort_unstable_by_key(|p| p.node);
        Projection::new(board, &placements, Some(perspective)).info(perspective)?;
        self.study = Some(Study {
            source: Source::Observations { perspective },
            pieces: placements,
            turns: vec![],
            removed: vec![],
            cursor: 0,
            rules,
        });
        self.session = None;
        self.dark = DarkView::default();
        self.dark.perspective = Some(perspective);
        Ok(())
    }

    pub(crate) fn choose_dark_view(&mut self, request: &Value) -> Result<(), RuleError> {
        if self.study.is_none() && self.session.is_none() {
            return Err(invalid("请先打开或开始一局棋"));
        }
        let next = if request["perspective"].is_null() {
            None
        } else {
            Some(seat(request, "perspective")?)
        };
        if let Some(Study {
            source: Source::Observations { perspective },
            ..
        }) = &self.study
        {
            if next != Some(*perspective) {
                return Err(invalid("手工四暗记录只有已选视角，可新建棋局选择其他视角"));
            }
        }
        if let Some(perspective) = next {
            self.dark_position(perspective)?;
        }
        self.dark.perspective = next;
        Ok(())
    }

    pub(crate) fn edit_dark_mark(&mut self, request: &Value) -> Result<(), RuleError> {
        let perspective = self
            .dark
            .perspective
            .ok_or_else(|| invalid("请先选择四暗视角"))?;
        let (projection, _, cursor) = self.dark_position(perspective)?;
        let token = (if request.get("token_id").is_some() {
            let id = node(request, "token_id")?;
            projection.tokens.iter().find(|p| p.id == id && !p.captured)
        } else {
            projection.token_at(node(request, "node")?)
        })
        .filter(|p| p.seat != perspective)
        .ok_or_else(|| invalid("请在当前棋盘选择一枚未公开身份的棋子"))?;
        let mark: Option<Mark> = serde_json::from_value(request["mark"].clone())
            .map_err(|e| invalid(format!("标记格式错误：{e}")))?;
        if let Some(mark) = mark {
            let possible = mark.pieces()?;
            if token
                .inferred
                .as_ref()
                .is_some_and(|known| !possible.iter().any(|p| known.contains(p)))
            {
                return Err(invalid("这条标记与已经记录的实际战果冲突"));
            }
        }
        self.dark.mark(perspective, token.id, cursor, mark);
        Ok(())
    }

    pub(crate) fn record_dark_turn(&mut self, request: &Value) -> Result<(), RuleError> {
        let perspective = self
            .dark
            .perspective
            .ok_or_else(|| invalid("请先选择四暗视角"))?;
        if self.study.as_ref().is_some_and(|study| !study.recording()) {
            return Err(invalid("导入棋谱仅供复盘，请先新建实战记录"));
        }
        let (board, landing) = self.study_board()?;
        let mut turn = Turn {
            action: PlayAction {
                seat: seat(request, "seat")?,
                from: node(request, "from")?,
                to: node(request, "to")?,
            },
            battle: serde_json::from_value(request["battle"].clone())
                .map_err(|_| invalid("请选择观察到的实际战果"))?,
            engineer_only: false,
        };
        if !landing.contains(&turn.action.from) || !landing.contains(&turn.action.to) {
            return Err(invalid("请使用可落子的起点和终点"));
        }
        let (mut projection, rules, cursor) = self.dark_position(perspective)?;
        turn.engineer_only = projection.infer_rail_turn(board, rules, &turn)?;
        projection.apply(board, rules, turn)?;

        if self.study.is_none() {
            let session = self
                .session
                .take()
                .expect("dark position requires a source");
            self.study = Some(Study {
                source: Source::Observations { perspective },
                pieces: session
                    .initial_pieces()
                    .iter()
                    .map(book_piece)
                    .map(|mut p| {
                        if p.seat != perspective {
                            p.piece = None;
                        }
                        p
                    })
                    .collect(),
                turns: session
                    .history()
                    .iter()
                    .zip(session.effects())
                    .map(|(&action, effect)| Turn {
                        action,
                        battle: effect.battle,
                        engineer_only: false,
                    })
                    .collect(),
                removed: if session.rules().defeated_pieces_remain == Some(false) {
                    std::iter::once(0)
                        .chain(
                            session
                                .effects()
                                .iter()
                                .take(cursor)
                                .map(|effect| defeat_mask(effect.defeated)),
                        )
                        .collect()
                } else {
                    vec![]
                },
                cursor,
                rules: session.rules().clone(),
            });
        }
        let study = self.study.as_mut().expect("recording requires a study");
        study.turns.truncate(cursor);
        self.dark.discard_after(cursor);
        study.turns.push(turn);
        study.cursor += 1;
        Ok(())
    }

    pub(crate) fn seek_study(&mut self, cursor: usize) -> Result<bool, RuleError> {
        let Some(study) = &mut self.study else {
            return Ok(false);
        };
        if cursor > study.turns.len() {
            return Err(invalid("回放手数超出棋谱范围"));
        }
        study.cursor = cursor;
        Ok(true)
    }

    pub(crate) fn dark_information(
        &self,
        perspective: u8,
    ) -> Result<DarkInformation<'_>, RuleError> {
        let (projection, rules, cursor) = self.dark_position(perspective)?;
        let info = projection.info(perspective)?;
        let mut constraints = Vec::new();
        for token in projection.tokens.iter().filter(|p| p.seat != perspective) {
            let mut allowed = token.inferred.clone();
            if let Some(mark) = self.dark.mark_at(perspective, token.id, cursor) {
                let mark = mark.pieces()?;
                if let Some(pieces) = &mut allowed {
                    pieces.retain(|p| mark.contains(p));
                } else {
                    allowed = Some(mark);
                }
            }
            if let Some(pieces) = allowed {
                if pieces.is_empty() {
                    return Err(invalid("棋子标记与实际战果冲突，请修改或清除该标记"));
                }
                constraints.push(TokenConstraint {
                    token_id: token.id,
                    pieces,
                });
            }
        }
        Ok(DarkInformation {
            info,
            rules,
            constraints,
        })
    }

    pub(crate) fn analyze_dark(&self, request: &Value) -> Result<Value, RuleError> {
        let perspective = self
            .dark
            .perspective
            .ok_or_else(|| invalid("请先选择四暗视角"))?;
        if request.get("root_seat").is_some() && seat(request, "root_seat")? != perspective {
            return Err(invalid("四暗分析的走棋方须与当前视角一致"));
        }
        let (board, landing) = self.study_board()?;
        let dark = self.dark_information(perspective)?;
        let reply_scope = match request.get("reply_scope") {
            None => ReplyScope::Selected,
            Some(value) if value == "all_enemies" => ReplyScope::AnyOpponent,
            Some(_) => return Err(invalid("无法识别反击检查范围")),
        };
        let samples = request
            .get("samples")
            .map(|_| number(request, "samples"))
            .transpose()?
            .unwrap_or(32);
        let parameters = DarkParameters {
            samples: u16::try_from(samples)
                .ok()
                .filter(|s| (8..=64).contains(s))
                .ok_or_else(|| invalid("采样数必须在 8 至 64 之间"))?,
            seed: 0x4a47535f5633,
            reply_seat: request
                .get("reply_seat")
                .filter(|value| !value.is_null())
                .map(|_| seat(request, "reply_seat"))
                .transpose()?,
        };
        let report = analyze_with_reply_scope(
            board,
            landing,
            &dark.info,
            dark.rules,
            &parameters,
            &dark.constraints,
            reply_scope,
        )?;
        let mut report = json!(report);
        if let Some(target) = request.get("target").filter(|value| !value.is_null()) {
            let from = node(target, "from")?;
            let to = node(target, "to")?;
            report["inspected"] = report
                .get("root_scores")
                .or_else(|| report.get("candidates"))
                .and_then(Value::as_array)
                .and_then(|rows| {
                    rows.iter()
                        .find(|row| row["action"]["from"] == from && row["action"]["to"] == to)
                })
                .cloned()
                .unwrap_or(Value::Null);
        }
        Ok(json!({"dark_analysis":report,"revision":self.revision}))
    }
}

fn defeat_mask(seats: [bool; 4]) -> u8 {
    seats
        .into_iter()
        .enumerate()
        .fold(0, |mask, (seat, defeated)| {
            mask | ((defeated as u8) << seat)
        })
}

fn defeated_seats(mask: u8) -> [bool; 4] {
    std::array::from_fn(|seat| mask & (1 << seat) != 0)
}
