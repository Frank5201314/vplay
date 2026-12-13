//! A replay projection from the selected seat. Only recorded consequences and own
//! ranks enter the dark version of this projection.
use crate::invalid;
use junqi_core::{
    movegen::{generate_moves, MoverClass, Occupant},
    resolve_battle, BattleResult, Board, NodeKind, Piece, RuleError, RulesConfig,
};
use junqi_info::{InfoState, KnownToken, OppToken};
use junqi_sim::PlayAction;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StudyPiece {
    pub node: u16,
    pub seat: u8,
    pub piece: Option<Piece>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Turn {
    #[serde(flatten)]
    pub action: PlayAction,
    pub battle: Option<BattleResult>,
    pub engineer_only: bool,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(tag = "kind", content = "piece", rename_all = "snake_case")]
pub(crate) enum Mark {
    Exact(Piece),
    Beat(Piece),
}
impl Mark {
    pub fn pieces(self) -> Result<Vec<Piece>, RuleError> {
        const RANKS: [Piece; 9] = [
            Piece::Commander,
            Piece::General,
            Piece::Division,
            Piece::Brigade,
            Piece::Regiment,
            Piece::Battalion,
            Piece::Company,
            Piece::Platoon,
            Piece::Engineer,
        ];
        match self {
            Self::Exact(piece) => Ok(vec![piece]),
            Self::Beat(piece) => {
                let possible: Vec<_> = RANKS.into_iter().take_while(|&p| p != piece).collect();
                if possible.is_empty() || possible.len() == RANKS.len() {
                    return Err(invalid("请选一枚有更高军阶的棋子"));
                }
                Ok(possible)
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct DarkView {
    pub perspective: Option<u8>,
    marks: BTreeMap<(u8, u16, usize), Option<Mark>>,
}

pub(crate) type StoredMark = ((u8, u16, usize), Option<Mark>);

impl DarkView {
    pub(crate) fn stored_marks(&self) -> Vec<StoredMark> {
        self.marks.iter().map(|(&key, &mark)| (key, mark)).collect()
    }

    pub(crate) fn from_stored(
        perspective: Option<u8>,
        marks: Vec<StoredMark>,
        length: usize,
    ) -> Result<Self, RuleError> {
        if perspective.is_some_and(|seat| seat >= 4) {
            return Err(invalid("变例存档的四暗视角无效"));
        }
        let mut view = Self {
            perspective,
            ..Self::default()
        };
        for (key @ (seat, _, cursor), mark) in marks {
            if seat >= 4 || cursor > length || view.marks.insert(key, mark).is_some() {
                return Err(invalid("变例存档的暗子标记无效"));
            }
            if let Some(mark) = mark {
                mark.pieces()?;
            }
        }
        Ok(view)
    }
    pub fn mark(&mut self, view: u8, token: u16, cursor: usize, mark: Option<Mark>) {
        self.marks.insert((view, token, cursor), mark);
    }

    pub fn discard_after(&mut self, cursor: usize) {
        self.marks.retain(|&(_, _, ply), _| ply <= cursor);
    }

    pub fn mark_at(&self, view: u8, token: u16, cursor: usize) -> Option<Mark> {
        self.marks
            .range((view, token, 0)..=(view, token, cursor))
            .next_back()
            .and_then(|(_, &mark)| mark)
    }
}

#[derive(Clone)]
pub(crate) struct Token {
    pub id: u16,
    pub seat: u8,
    initial_slot: u8,
    pub node: u16,
    pub piece: Option<Piece>,
    moved: bool,
    entered_hq: bool,
    pub captured: bool,
    pub inferred: Option<Vec<Piece>>,
}

impl Token {
    fn constrain(&mut self, possible: &[Piece]) -> Result<(), RuleError> {
        if let Some(piece) = self.piece {
            if !possible.contains(&piece) {
                return Err(invalid("观测战果与已知棋子身份冲突"));
            }
            return Ok(());
        }
        let mut next: Vec<_> = self
            .inferred
            .as_deref()
            .unwrap_or(&Piece::ALL)
            .iter()
            .copied()
            .filter(|piece| possible.contains(piece))
            .collect();
        if self.moved {
            next.retain(|&piece| is_mobile(piece));
        }
        if next.is_empty() {
            return Err(invalid("观测战果与先前观察冲突，请检查走子或战果"));
        }
        self.inferred = Some(next);
        Ok(())
    }

    fn possibilities(&self, attacker: bool) -> impl Iterator<Item = Piece> + '_ {
        let options = self.piece.as_slice();
        let all = if options.is_empty() {
            self.inferred.as_deref().unwrap_or(&Piece::ALL)
        } else {
            options
        };
        all.iter()
            .copied()
            .filter(move |&p| !(attacker || self.moved) || is_mobile(p))
    }
}

fn is_mobile(piece: Piece) -> bool {
    !matches!(piece, Piece::Flag | Piece::Mine)
}

pub(crate) struct Projection {
    viewer: Option<u8>,
    pub tokens: Vec<Token>,
    pub defeated: u8,
    pub effects: Vec<Value>,
}

impl Projection {
    pub fn new(board: &Board, initial: &[StudyPiece], viewer: Option<u8>) -> Self {
        let mut counts = [0; 4];
        let mut placed_in_slots = [true; 4];
        for placement in initial {
            let seat = usize::from(placement.seat);
            counts[seat] += 1;
            placed_in_slots[seat] &= board.node(placement.node).is_some_and(|node| {
                node.seat == Some(placement.seat)
                    && node.layout_slot.is_some()
                    && node.kind != NodeKind::Camp
            });
        }
        let mut ordinals = [0; 4];
        let tokens = initial
            .iter()
            .map(|placement| {
                let node = board.node(placement.node).expect("validated placement");
                let seat = usize::from(placement.seat);
                let initial_slot = if counts[seat] == 25 && placed_in_slots[seat] {
                    node.layout_slot.expect("validated slot")
                } else {
                    junqi_info::open::MANUAL_INITIAL_SLOT
                };
                let id = if initial_slot == junqi_info::open::MANUAL_INITIAL_SLOT {
                    let ordinal = ordinals[seat];
                    ordinals[seat] += 1;
                    junqi_info::open::MANUAL_TOKEN_BASE + u16::from(placement.seat) * 256 + ordinal
                } else {
                    u16::from(placement.seat) * 30 + u16::from(initial_slot)
                };
                Token {
                    id,
                    seat: placement.seat,
                    initial_slot,
                    node: placement.node,
                    piece: if viewer.is_none_or(|viewer| placement.seat == viewer) {
                        placement.piece
                    } else {
                        None
                    },
                    moved: false,
                    entered_hq: node.kind == NodeKind::Headquarters,
                    captured: false,
                    inferred: None,
                }
            })
            .collect();
        Self {
            viewer,
            tokens,
            defeated: 0,
            effects: Vec::new(),
        }
    }

    pub fn token_at(&self, node: u16) -> Option<&Token> {
        self.tokens.iter().find(|p| !p.captured && p.node == node)
    }

    pub fn reveal_flag(&mut self, seat: u8, node: u16) -> Result<(), RuleError> {
        let token = self
            .tokens
            .iter_mut()
            .find(|token| token.seat == seat && token.node == node && !token.captured)
            .ok_or_else(|| invalid("亮旗棋位不在当前局面内"))?;
        token.constrain(&[Piece::Flag])?;
        token.piece = Some(Piece::Flag);
        Ok(())
    }

    pub fn clear(&mut self, seats: u8) {
        self.defeated |= seats;
        for token in &mut self.tokens {
            if seats & (1 << token.seat) != 0 {
                token.captured = true;
            }
        }
    }

    pub fn infer_rail_turn(
        &self,
        board: &Board,
        rules: &RulesConfig,
        turn: &Turn,
    ) -> Result<bool, RuleError> {
        let action = turn.action;
        let attacker = self
            .token_at(action.from)
            .ok_or_else(|| invalid("记录的起点没有棋子"))?;
        if attacker.seat != action.seat {
            return Err(invalid("走子方与起点座位不符"));
        }
        let destination = self.token_at(action.to);
        if destination.is_some() != turn.battle.is_some() {
            return Err(invalid("根据终点是否有棋子，选择走空或实际战果"));
        }
        let mut occupied: BTreeMap<_, _> = self
            .tokens
            .iter()
            .filter(|p| !p.captured)
            .map(|p| {
                (
                    p.node,
                    Occupant {
                        seat: p.seat,
                        class: MoverClass::Immobile,
                        defeated: false,
                    },
                )
            })
            .collect();
        let can_move = |class, occupancy: &mut BTreeMap<u16, Occupant>| {
            occupancy
                .get_mut(&action.from)
                .expect("source validated")
                .class = class;
            Ok::<_, RuleError>(
                generate_moves(board, rules, occupancy, action.seat)?
                    .iter()
                    .any(|m| m.from == action.from && m.to == action.to),
            )
        };
        let available: Vec<_> = attacker.possibilities(true).collect();
        if available.iter().any(|&p| p != Piece::Engineer)
            && can_move(MoverClass::Ordinary, &mut occupied)?
        {
            return Ok(false);
        }
        if available.contains(&Piece::Engineer) && can_move(MoverClass::Engineer, &mut occupied)? {
            return Ok(true);
        }
        Err(invalid("这条线路与已观测信息、铁路或行营规则不符"))
    }

    pub fn apply(
        &mut self,
        board: &Board,
        rules: &RulesConfig,
        turn: Turn,
    ) -> Result<(), RuleError> {
        let action = turn.action;
        let attacker = self
            .tokens
            .iter()
            .position(|p| !p.captured && p.node == action.from && p.seat == action.seat)
            .ok_or_else(|| invalid("复盘走子起点不存在"))?;
        let defender = self
            .tokens
            .iter()
            .position(|p| !p.captured && p.node == action.to);
        if turn.engineer_only {
            self.tokens[attacker].constrain(&[Piece::Engineer])?;
        }
        let attacker_piece = self.tokens[attacker].piece;
        let defender_piece = defender.and_then(|index| self.tokens[index].piece);
        if let Some(result) = turn.battle {
            let defender = defender.ok_or_else(|| invalid("复盘记录了战斗，终点为空"))?;
            let mut attacking_ranks = Vec::new();
            let mut defending_ranks = Vec::new();
            for a in self.tokens[attacker].possibilities(true) {
                for d in self.tokens[defender].possibilities(false) {
                    if resolve_battle(a, d, rules) == result {
                        if !attacking_ranks.contains(&a) {
                            attacking_ranks.push(a);
                        }
                        if !defending_ranks.contains(&d) {
                            defending_ranks.push(d);
                        }
                    }
                }
            }
            // A fight between two unknown sides is not a fixed pair of ranks. A
            // single-domain deduction is kept only if one combatant was known.
            if attacker_piece.is_some() {
                self.tokens[defender].constrain(&defending_ranks)?;
            }
            if defender_piece.is_some() {
                self.tokens[attacker].constrain(&attacking_ranks)?;
            }
            if attacking_ranks.is_empty() {
                return Err(invalid("战果与已观察到的棋子身份不相容"));
            }
            self.tokens[defender].captured = result != BattleResult::DefenderWins;
        } else if defender.is_some() {
            return Err(invalid("复盘走空终点有子"));
        }
        let mover = &mut self.tokens[attacker];
        mover.moved = true;
        mover.captured = turn.battle.is_some_and(|b| b != BattleResult::AttackerWins);
        if !mover.captured {
            mover.node = action.to;
            mover.entered_hq |= board
                .node(action.to)
                .is_some_and(|n| n.kind == NodeKind::Headquarters);
        }
        self.effects.push(
            json!({"battle":turn.battle,"attacker":attacker_piece,"defender":defender_piece}),
        );
        Ok(())
    }

    pub fn info(&self, viewer: u8) -> Result<InfoState, RuleError> {
        if self.viewer != Some(viewer) {
            return Err(invalid("只允许把当前观察视角交给四暗引擎"));
        }
        let mut info = InfoState::new(viewer)?;
        info.defeated = self.defeated;
        for p in &self.tokens {
            if p.seat == viewer {
                info.own.push(KnownToken {
                    token_id: p.id,
                    owner_seat: p.seat,
                    initial_slot: p.initial_slot,
                    node: p.node,
                    moved: p.moved,
                    entered_hq: p.entered_hq,
                    piece: p.piece.ok_or_else(|| invalid("本方棋子必须填写身份"))?,
                    captured: p.captured,
                });
            } else {
                info.opponents.push(OppToken {
                    token_id: p.id,
                    owner_seat: p.seat,
                    initial_slot: p.initial_slot,
                    node: p.node,
                    moved: p.moved,
                    entered_hq: p.entered_hq,
                    known: p.piece,
                    captured: p.captured,
                });
            }
        }
        Ok(info)
    }

    pub fn pieces(&self) -> Vec<Value> {
        let mut visible: Vec<_> = self.tokens.iter().filter(|token| !token.captured).collect();
        visible.sort_unstable_by_key(|token| token.node);
        visible
            .into_iter()
            .map(|token| {
                json!({
                    "node":token.node, "seat":token.seat, "piece":token.piece, "token_id":token.id
                })
            })
            .collect()
    }
}
