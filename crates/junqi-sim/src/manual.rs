//! Fully visible, manually arranged test positions. This is not QQ game adjudication.
//! Omniscient data stays in the simulation crate, never in search/info crates.
use junqi_core::{
    movegen::{generate_moves, Move, MoverClass, Occupant},
    resolve_battle, BattleResult, Board, Piece, RuleError, RulesConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManualEffect {
    pub battle: Option<BattleResult>,
    pub attacker: Piece,
    pub defender: Option<Piece>,
    pub defeated: [bool; 4],
    pub revealed_flags: [bool; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedPiece {
    pub node: u16,
    pub seat: u8,
    pub piece: Piece,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManualPosition {
    pieces: Vec<PlacedPiece>,
    defeated: [bool; 4],
    revealed_flags: [bool; 4],
}

/// Shared confirmed contact bookkeeping. Battle rules themselves remain in core.
pub(crate) fn contact_deaths(battle: Option<BattleResult>) -> (bool, bool) {
    (
        battle.is_some_and(|b| b != BattleResult::AttackerWins),
        battle.is_some_and(|b| b != BattleResult::DefenderWins),
    )
}

impl ManualPosition {
    /// Only validates local occupancy/inventory, not reachability or opening placement.
    pub fn new(board: &Board, pieces: Vec<PlacedPiece>) -> Result<Self, RuleError> {
        board
            .validate_for_play()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        if board.synthetic {
            return Err(RuleError::Invalid("人工棋盘不接受合成拓扑".into()));
        }
        let mut occupied = BTreeSet::new();
        let mut counts = [[0u8; 12]; 4];
        for p in &pieces {
            if p.seat >= 4 || board.node(p.node).is_none() {
                return Err(RuleError::Invalid("未知节点或行动方".into()));
            }
            if !occupied.insert(p.node) {
                return Err(RuleError::Invalid("同一节点不能叠放棋子".into()));
            }
            let count = &mut counts[p.seat as usize][p.piece as usize];
            *count += 1;
            if *count > p.piece.standard_count() {
                return Err(RuleError::Invalid("棋子数量超过该方标准库存".into()));
            }
        }
        let mut pieces = pieces;
        pieces.sort_by_key(|p| p.node);
        Ok(Self {
            pieces,
            defeated: [false; 4],
            revealed_flags: [false; 4],
        })
    }

    pub fn pieces(&self) -> &[PlacedPiece] {
        &self.pieces
    }
    pub fn defeated(&self) -> [bool; 4] {
        self.defeated
    }
    pub fn revealed_flags(&self) -> [bool; 4] {
        self.revealed_flags
    }

    pub fn legal_moves(
        &self,
        board: &Board,
        rules: &RulesConfig,
        seat: u8,
    ) -> Result<Vec<Move>, RuleError> {
        rules
            .validate()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        if seat >= 4 {
            return Err(RuleError::Invalid("行动方必须为0到3".into()));
        }
        if self.defeated[seat as usize] {
            return Ok(vec![]);
        }
        let occupancy: BTreeMap<_, _> = self
            .pieces
            .iter()
            .map(|p| {
                (
                    p.node,
                    Occupant {
                        seat: p.seat,
                        defeated: self.defeated[p.seat as usize],
                        class: match p.piece {
                            Piece::Flag | Piece::Mine => MoverClass::Immobile,
                            Piece::Engineer => MoverClass::Engineer,
                            _ => MoverClass::Ordinary,
                        },
                    },
                )
            })
            .collect();
        let moves = generate_moves(board, rules, &occupancy, seat)?;
        let mut filtered = Vec::new();
        for m in moves {
            if let Some(flag) = self
                .pieces
                .iter()
                .find(|p| p.node == m.to && p.piece == Piece::Flag)
            {
                let cleared =
                    rules
                        .flag_capture_requires_cleared_mines
                        .ok_or(RuleError::UnresolvedRule(
                            "flag_capture_requires_cleared_mines",
                        ))?;
                if cleared
                    && self
                        .pieces
                        .iter()
                        .any(|p| p.seat == flag.seat && p.piece == Piece::Mine)
                {
                    continue;
                }
            }
            filtered.push(m);
        }
        Ok(filtered)
    }

    pub(crate) fn eliminate(&mut self, rules: &RulesConfig, seat: u8) -> Result<(), RuleError> {
        let remain = rules
            .defeated_pieces_remain
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_remain"))?;
        rules
            .defeated_pieces_passable
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_passable"))?;
        rules
            .defeated_pieces_capturable
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_capturable"))?;
        self.defeated[seat as usize] = true;
        if !remain {
            self.pieces.retain(|piece| piece.seat != seat);
        }
        Ok(())
    }

    /// Validate first and commit an entire contact and its configured effects atomically.
    /// Manual acting-side selection intentionally does not adjudicate timers/turns/victory.
    pub fn apply(
        &mut self,
        board: &Board,
        rules: &RulesConfig,
        seat: u8,
        from: u16,
        to: u16,
    ) -> Result<ManualEffect, RuleError> {
        if !self
            .legal_moves(board, rules, seat)?
            .iter()
            .any(|m| m.from == from && m.to == to)
        {
            return Err(RuleError::Invalid(
                "非法走法：检查行动方、线路、阻挡、行营或司令部".into(),
            ));
        }
        let attacker = *self
            .pieces
            .iter()
            .find(|p| p.node == from)
            .ok_or_else(|| RuleError::Invalid("起点无子".into()))?;
        let defender = self.pieces.iter().find(|p| p.node == to).copied();
        let battle = defender.map(|p| resolve_battle(attacker.piece, p.piece, rules));
        let (attacker_dies, defender_dies) = contact_deaths(battle);
        let mut next = self.clone();
        let mut died = Vec::new();
        next.pieces.retain(|p| {
            let dead = (p.node == from && attacker_dies) || (p.node == to && defender_dies);
            if dead {
                died.push(*p);
            }
            !dead
        });
        if let Some(a) = next.pieces.iter_mut().find(|p| p.node == from) {
            a.node = to;
        }
        for p in died {
            if p.piece == Piece::Commander
                && rules
                    .commander_death_reveals_flag
                    .ok_or(RuleError::UnresolvedRule("commander_death_reveals_flag"))?
            {
                next.revealed_flags[p.seat as usize] = true;
            }
            if p.piece == Piece::Flag {
                next.eliminate(rules, p.seat)?;
            }
        }
        next.pieces.sort_by_key(|p| p.node);
        let effect = ManualEffect {
            battle,
            attacker: attacker.piece,
            defender: defender.map(|p| p.piece),
            defeated: next.defeated,
            revealed_flags: next.revealed_flags,
        };
        *self = next;
        Ok(effect)
    }
}
