use junqi_core::{
    event::{Event, Reveal},
    Board, NodeKind, Piece, RevealScope, RuleError, RulesConfig,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownToken {
    pub token_id: u16,
    pub owner_seat: u8,
    pub initial_slot: u8,
    pub node: u16,
    pub moved: bool,
    pub entered_hq: bool,
    pub piece: Piece,
    pub captured: bool,
}
/// Contains observed identity only. There is no hidden/true identity field.
/// ```compile_fail
/// use junqi_info::OppToken;
/// fn leak(t: &OppToken) { let _ = t.hidden_identity; }
/// ```
/// ```compile_fail
/// use junqi_info::GameState;
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OppToken {
    pub token_id: u16,
    pub owner_seat: u8,
    pub initial_slot: u8,
    pub node: u16,
    pub moved: bool,
    pub entered_hq: bool,
    pub known: Option<Piece>,
    pub captured: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InfoState {
    pub viewer: u8,
    pub own: Vec<KnownToken>,
    pub opponents: Vec<OppToken>,
    pub defeated: u8,
}

impl InfoState {
    pub fn new(viewer: u8) -> Result<Self, RuleError> {
        if viewer >= 4 {
            return Err(RuleError::Invalid("viewer must be 0..3".into()));
        }
        Ok(Self {
            viewer,
            own: Vec::new(),
            opponents: Vec::new(),
            defeated: 0,
        })
    }
    fn reveal_allowed(
        &self,
        rules: &RulesConfig,
        scope: RevealScope,
        a: u8,
        d: u8,
        field: &'static str,
    ) -> Result<bool, RuleError> {
        Ok(match scope {
            RevealScope::Unconfirmed => return Err(RuleError::UnresolvedRule(field)),
            RevealScope::Nobody => false,
            RevealScope::Everyone => true,
            RevealScope::Participants => self.viewer == a || self.viewer == d,
            RevealScope::ParticipantsAndAllies => {
                rules.seat_teams[self.viewer as usize] == rules.seat_teams[a as usize]
                    || rules.seat_teams[self.viewer as usize] == rules.seat_teams[d as usize]
            }
        })
    }
    fn reveal(&mut self, records: &[Reveal]) {
        for r in records {
            if let Some(token) = self
                .opponents
                .iter_mut()
                .find(|t| t.owner_seat == r.seat && t.node == r.node && !t.captured)
            {
                token.known = Some(r.piece);
            }
        }
    }
    fn owner_at(&self, node: u16) -> Option<u8> {
        self.own
            .iter()
            .find(|t| !t.captured && t.node == node)
            .map(|t| t.owner_seat)
            .or_else(|| {
                self.opponents
                    .iter()
                    .find(|t| !t.captured && t.node == node)
                    .map(|t| t.owner_seat)
            })
    }
    fn move_token(
        &mut self,
        from: u16,
        to: u16,
        attacker_dies: bool,
        defender_dies: bool,
        board: &Board,
    ) -> Result<(), RuleError> {
        let id = self
            .own
            .iter()
            .find(|t| !t.captured && t.node == from)
            .map(|t| t.token_id)
            .or_else(|| {
                self.opponents
                    .iter()
                    .find(|t| !t.captured && t.node == from)
                    .map(|t| t.token_id)
            })
            .ok_or_else(|| RuleError::Invalid("visible source token missing".into()))?;
        if defender_dies {
            for t in self.own.iter_mut().filter(|t| !t.captured && t.node == to) {
                t.captured = true;
            }
            for t in self
                .opponents
                .iter_mut()
                .filter(|t| !t.captured && t.node == to)
            {
                t.captured = true;
            }
        }
        let hq = board
            .node(to)
            .is_some_and(|n| n.kind == NodeKind::Headquarters);
        if let Some(t) = self.own.iter_mut().find(|t| t.token_id == id) {
            t.moved = true;
            t.captured = attacker_dies;
            if !attacker_dies {
                t.node = to;
                t.entered_hq |= hq;
            }
        }
        if let Some(t) = self.opponents.iter_mut().find(|t| t.token_id == id) {
            t.moved = true;
            t.captured = attacker_dies;
            if !attacker_dies {
                t.node = to;
                t.entered_hq |= hq;
            }
        }
        Ok(())
    }
    pub fn apply_event(
        &mut self,
        event: &Event,
        board: &Board,
        rules: &RulesConfig,
    ) -> Result<(), RuleError> {
        event.validate()?;
        match event {
            Event::Setup { seat, layout, .. } => {
                if self.own.iter().any(|t| t.owner_seat == *seat)
                    || self.opponents.iter().any(|t| t.owner_seat == *seat)
                {
                    return Err(RuleError::Invalid("duplicate visible setup".into()));
                }
                let visible = rules.ally_identities_visible
                    && rules.seat_teams[*seat as usize] == rules.seat_teams[self.viewer as usize];
                for (slot, cell) in layout.cells.iter().enumerate() {
                    let Some(piece) = cell else { continue };
                    let node = board
                        .nodes
                        .iter()
                        .find(|n| n.seat == Some(*seat) && n.layout_slot == Some(slot as u8))
                        .ok_or_else(|| RuleError::Invalid("missing layout slot".into()))?;
                    let token_id = *seat as u16 * 30 + slot as u16;
                    let entered_hq = node.kind == NodeKind::Headquarters;
                    if *seat == self.viewer {
                        self.own.push(KnownToken {
                            token_id,
                            owner_seat: *seat,
                            initial_slot: slot as u8,
                            node: node.id,
                            moved: false,
                            entered_hq,
                            piece: *piece,
                            captured: false,
                        });
                    } else {
                        self.opponents.push(OppToken {
                            token_id,
                            owner_seat: *seat,
                            initial_slot: slot as u8,
                            node: node.id,
                            moved: false,
                            entered_hq,
                            known: visible.then_some(*piece),
                            captured: false,
                        });
                    }
                }
                self.own.sort_by_key(|t| t.token_id);
                self.opponents.sort_by_key(|t| t.token_id);
            }
            Event::Move { from, to, .. } => self.move_token(*from, *to, false, false, board)?,
            Event::Battle {
                attacker_seat,
                from,
                to,
                result,
                revealed,
                ..
            } => {
                let defender = self
                    .owner_at(*to)
                    .ok_or_else(|| RuleError::Invalid("missing visible defender".into()))?;
                if self.reveal_allowed(
                    rules,
                    rules.battle_reveal_scope,
                    *attacker_seat,
                    defender,
                    "battle_reveal_scope",
                )? {
                    self.reveal(revealed);
                }
                self.move_token(
                    *from,
                    *to,
                    *result != junqi_core::BattleResult::AttackerWins,
                    *result != junqi_core::BattleResult::DefenderWins,
                    board,
                )?;
            }
            Event::FlagRevealed { seat, node, .. } => self.reveal(&[Reveal {
                seat: *seat,
                node: *node,
                piece: Piece::Flag,
            }]),
            Event::Defeated { seat, revealed, .. } => {
                let remain = rules
                    .defeated_pieces_remain
                    .ok_or(RuleError::UnresolvedRule("defeated_pieces_remain"))?;
                if self.reveal_allowed(
                    rules,
                    rules.defeated_piece_visibility,
                    *seat,
                    *seat,
                    "defeated_piece_visibility",
                )? {
                    // Includes already captured tokens, disambiguated by initial token ownership/node.
                    for t in self.opponents.iter_mut().filter(|t| t.owner_seat == *seat) {
                        if let Some(r) = revealed.iter().find(|r| r.token_id == t.token_id) {
                            t.known = Some(r.piece);
                        }
                    }
                }
                self.defeated |= 1 << seat;
                if !remain {
                    for t in self.own.iter_mut().filter(|t| t.owner_seat == *seat) {
                        t.captured = true;
                    }
                    for t in self.opponents.iter_mut().filter(|t| t.owner_seat == *seat) {
                        t.captured = true;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub fn from_events(
        viewer: u8,
        board: &Board,
        rules: &RulesConfig,
        events: &[Event],
    ) -> Result<Self, RuleError> {
        let mut info = Self::new(viewer)?;
        for event in events {
            info.apply_event(event, board, rules)?;
        }
        Ok(info)
    }
}
