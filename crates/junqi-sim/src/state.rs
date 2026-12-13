use junqi_core::{
    event::{DefeatReason, Event, GameOverReason, Reveal},
    movegen::{generate_moves, Move, MoverClass, Occupant},
    resolve_battle, BattleResult, Board, Layout, NodeKind, Piece, RevealScope, RuleError,
    RulesConfig, StepCounting, SurrenderOutcome, TeamVictory, TimeoutCounting, TurnDirection,
};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::Arc,
};

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimToken {
    pub token_id: u16,
    pub owner_seat: u8,
    pub initial_slot: u8,
    pub node: u16,
    pub piece: Piece,
    pub moved: bool,
    pub entered_hq: bool,
    pub captured: bool,
    pub revealed_to: u8,
}
impl SimToken {
    pub fn class(&self) -> MoverClass {
        if self.entered_hq || matches!(self.piece, Piece::Mine | Piece::Flag) {
            MoverClass::Immobile
        } else if self.piece == Piece::Engineer {
            MoverClass::Engineer
        } else {
            MoverClass::Ordinary
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameResult {
    pub winner_team: Option<u8>,
    pub reason: GameOverReason,
}
#[derive(Debug, Clone)]
struct Position {
    tokens: Vec<SimToken>,
    casualties: u32,
    legal_cache: Option<Vec<Move>>,
    turn: u8,
    setup_mask: u8,
    defeated: u8,
    ply: u32,
    by_seat: [u32; 4],
    quiet: u32,
    quiet_by: [u32; 4],
    timeouts: [u32; 4],
    over: Option<GameResult>,
    hash: u64,
}
#[derive(Debug, Clone)]
pub struct GameState {
    board: Arc<Board>,
    rules: RulesConfig,
    p: Position,
    events: Vec<Event>,
    pending: VecDeque<Event>,
    base_hash: u64,
}
fn invalid(message: impl Into<String>) -> RuleError {
    RuleError::Invalid(message.into())
}
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn token_key(t: &SimToken) -> u64 {
    mix(t.token_id as u64
        | ((t.node as u64) << 8)
        | ((t.piece as u64) << 24)
        | ((t.moved as u64) << 28)
        | ((t.entered_hq as u64) << 29)
        | ((t.captured as u64) << 30)
        | ((t.revealed_to as u64) << 32))
}
fn meta_key(p: &Position) -> u64 {
    let mut h = mix(p.turn as u64 | ((p.setup_mask as u64) << 8) | ((p.defeated as u64) << 16));
    for (i, value) in std::iter::once(p.casualties)
        .chain(std::iter::once(p.ply))
        .chain(std::iter::once(p.quiet))
        .chain(p.by_seat)
        .chain(p.quiet_by)
        .chain(p.timeouts)
        .enumerate()
    {
        h ^= mix((i as u64 + 1) << 40 | value as u64);
    }
    if let Some(result) = p.over {
        h ^= mix(0xfeed_0000_0000_0000
            | ((result.reason as u64) << 8)
            | result.winner_team.map_or(2, u64::from));
    }
    h
}
fn event_matches(expected: &Event, recorded: &Event) -> bool {
    match (expected, recorded) {
        (
            Event::Battle {
                attacker: a,
                defender: d,
                ..
            },
            Event::Battle {
                attacker: ra,
                defender: rd,
                ..
            },
        ) => {
            if ra.is_some() && ra != a || rd.is_some() && rd != d {
                return false;
            }
            let mut normalized = recorded.clone();
            if let Event::Battle {
                attacker, defender, ..
            } = &mut normalized
            {
                *attacker = *a;
                *defender = *d;
            }
            &normalized == expected
        }
        _ => expected == recorded,
    }
}
impl GameState {
    pub fn new(board: Board, rules: RulesConfig, allow_synthetic: bool) -> Result<Self, RuleError> {
        board
            .validate_for_play()
            .map_err(|e| invalid(e.to_string()))?;
        if board.synthetic && !allow_synthetic {
            return Err(invalid("synthetic play requires --allow-synthetic"));
        }
        rules.validate().map_err(|e| invalid(e.to_string()))?;
        let turn = rules
            .first_seat
            .ok_or(RuleError::UnresolvedRule("first_seat"))?;
        let mut base_hash = 0xcbf29ce484222325_u64;
        for byte in serde_json::to_vec(&(&board, &rules)).map_err(|e| invalid(e.to_string()))? {
            base_hash = (base_hash ^ byte as u64).wrapping_mul(0x100000001b3);
        }
        let p = Position {
            tokens: Vec::new(),
            casualties: 0,
            legal_cache: None,
            turn,
            setup_mask: 0,
            defeated: 0,
            ply: 0,
            by_seat: [0; 4],
            quiet: 0,
            quiet_by: [0; 4],
            timeouts: [0; 4],
            over: None,
            hash: 0,
        };
        let mut game = Self {
            board: Arc::new(board),
            rules,
            p,
            events: Vec::new(),
            pending: VecDeque::new(),
            base_hash,
        };
        game.p.hash = game.recompute_hash();
        Ok(game)
    }
    pub fn board(&self) -> &Board {
        &self.board
    }
    pub fn project(
        &self,
        seat: u8,
        rules: &RulesConfig,
    ) -> Result<junqi_info::InfoState, RuleError> {
        if rules != &self.rules {
            return Err(invalid("projection rules differ from game rules"));
        }
        if rules.battle_reveal_scope == RevealScope::Unconfirmed {
            return Err(RuleError::UnresolvedRule("battle_reveal_scope"));
        }
        let mut info = junqi_info::InfoState::new(seat)?;
        info.defeated = self.p.defeated;
        for t in &self.p.tokens {
            if t.owner_seat == seat {
                info.own.push(junqi_info::KnownToken {
                    token_id: t.token_id,
                    owner_seat: t.owner_seat,
                    initial_slot: t.initial_slot,
                    node: t.node,
                    moved: t.moved,
                    entered_hq: t.entered_hq,
                    piece: t.piece,
                    captured: t.captured,
                });
            } else {
                let visible = rules.ally_identities_visible
                    && rules.seat_teams[seat as usize] == rules.seat_teams[t.owner_seat as usize]
                    || t.revealed_to & (1 << seat) != 0;
                info.opponents.push(junqi_info::OppToken {
                    token_id: t.token_id,
                    owner_seat: t.owner_seat,
                    initial_slot: t.initial_slot,
                    node: t.node,
                    moved: t.moved,
                    entered_hq: t.entered_hq,
                    known: visible.then_some(t.piece),
                    captured: t.captured,
                });
            }
        }
        Ok(info)
    }
    pub fn rules(&self) -> &RulesConfig {
        &self.rules
    }
    pub fn tokens(&self) -> &[SimToken] {
        &self.p.tokens
    }
    pub fn events(&self) -> &[Event] {
        &self.events
    }
    pub fn turn(&self) -> u8 {
        self.p.turn
    }
    pub fn defeated(&self) -> u8 {
        self.p.defeated
    }
    pub fn ply(&self) -> u32 {
        self.p.ply
    }
    pub fn is_over(&self) -> bool {
        self.p.over.is_some()
    }
    pub fn result(&self) -> Option<GameResult> {
        self.p.over
    }
    pub fn winner_team(&self) -> Option<u8> {
        self.p.over.and_then(|r| r.winner_team)
    }
    pub fn hash(&self) -> u64 {
        self.p.hash
    }
    pub fn recompute_hash(&self) -> u64 {
        self.p
            .tokens
            .iter()
            .fold(self.base_hash ^ meta_key(&self.p), |h, t| h ^ token_key(t))
    }
    pub fn piece_at(&self, node: u16) -> Option<&SimToken> {
        self.p.tokens.iter().find(|t| !t.captured && t.node == node)
    }
    fn commit(&mut self, mut next: Position, events: Vec<Event>) -> Vec<Event> {
        let mut h = self.p.hash ^ meta_key(&self.p) ^ meta_key(&next);
        // XOR only changed tokens; setup adds tokens and reorders by stable ID.
        if self.p.tokens.len() == next.tokens.len() {
            for (old, new) in self.p.tokens.iter().zip(&next.tokens) {
                if old != new {
                    h ^= token_key(old) ^ token_key(new);
                }
            }
        } else {
            for old in &self.p.tokens {
                if let Some(new) = next.tokens.iter().find(|t| t.token_id == old.token_id) {
                    if new != old {
                        h ^= token_key(old) ^ token_key(new);
                    }
                } else {
                    h ^= token_key(old);
                }
            }
            for new in &next.tokens {
                if !self.p.tokens.iter().any(|t| t.token_id == new.token_id) {
                    h ^= token_key(new);
                }
            }
        }
        next.hash = h;
        self.p = next;
        self.pending.clear();
        self.events.extend(events.iter().cloned());
        events
    }
    pub fn setup(&mut self, seat: u8, layout: Layout) -> Result<Vec<Event>, RuleError> {
        if seat >= 4 || self.p.setup_mask & (1 << seat) != 0 || self.p.ply != 0 {
            return Err(invalid("invalid/duplicate setup"));
        }
        layout
            .validate_with_rules(&self.rules)
            .map_err(|e| invalid(e.to_string()))?;
        let mut next = self.p.clone();
        for (slot, cell) in layout.cells.iter().enumerate() {
            if let Some(piece) = cell {
                let node = self
                    .board
                    .nodes
                    .iter()
                    .find(|n| n.seat == Some(seat) && n.layout_slot == Some(slot as u8))
                    .ok_or_else(|| invalid("missing layout slot"))?;
                next.tokens.push(SimToken {
                    token_id: seat as u16 * 30 + slot as u16,
                    owner_seat: seat,
                    initial_slot: slot as u8,
                    node: node.id,
                    piece: *piece,
                    moved: false,
                    entered_hq: node.kind == NodeKind::Headquarters,
                    captured: false,
                    revealed_to: 0,
                });
            }
        }
        next.tokens.sort_by_key(|t| t.token_id);
        next.setup_mask |= 1 << seat;
        if next.setup_mask == 15 {
            next.legal_cache = Some(self.moves_for(&next, next.turn)?);
        }
        Ok(self.commit(
            next,
            vec![Event::Setup {
                protocol_version: 1,
                seat,
                layout,
            }],
        ))
    }
    fn occupancy(&self, p: &Position) -> BTreeMap<u16, Occupant> {
        p.tokens
            .iter()
            .filter(|t| !t.captured)
            .map(|t| {
                (
                    t.node,
                    Occupant {
                        seat: t.owner_seat,
                        class: t.class(),
                        defeated: p.defeated & (1 << t.owner_seat) != 0,
                    },
                )
            })
            .collect()
    }
    fn moves_for(&self, p: &Position, seat: u8) -> Result<Vec<Move>, RuleError> {
        let mut moves = generate_moves(&self.board, &self.rules, &self.occupancy(p), seat)?;
        let flags: Vec<_> = p
            .tokens
            .iter()
            .filter(|t| !t.captured && t.piece == Piece::Flag)
            .collect();
        let mut filtered = Vec::with_capacity(moves.len());
        for m in moves.drain(..) {
            if let Some(flag) = flags.iter().copied().find(|t| t.node == m.to) {
                if self.rules.flag_capture_requires_cleared_mines.ok_or(
                    RuleError::UnresolvedRule("flag_capture_requires_cleared_mines"),
                )? && p.tokens.iter().any(|t| {
                    !t.captured && t.owner_seat == flag.owner_seat && t.piece == Piece::Mine
                }) {
                    continue;
                }
            }
            filtered.push(m);
        }
        Ok(filtered)
    }
    pub fn legal_moves(&self) -> Result<Vec<Move>, RuleError> {
        if self.p.setup_mask != 15 {
            return Err(invalid("four setup events required"));
        }
        if self.is_over() {
            return Ok(Vec::new());
        }
        if let Some(moves) = &self.p.legal_cache {
            Ok(moves.clone())
        } else {
            self.moves_for(&self.p, self.p.turn)
        }
    }
    fn battle_visibility(&self, attacker: u8, defender: u8) -> Result<u8, RuleError> {
        Ok(match self.rules.battle_reveal_scope {
            RevealScope::Unconfirmed => {
                return Err(RuleError::UnresolvedRule("battle_reveal_scope"))
            }
            RevealScope::Nobody => 0,
            RevealScope::Everyone => 15,
            RevealScope::Participants => (1 << attacker) | (1 << defender),
            RevealScope::ParticipantsAndAllies => (0..4)
                .filter(|&s| {
                    self.rules.seat_teams[s] == self.rules.seat_teams[attacker as usize]
                        || self.rules.seat_teams[s] == self.rules.seat_teams[defender as usize]
                })
                .fold(0, |m, s| m | 1 << s),
        })
    }
    fn defeat(
        &self,
        p: &mut Position,
        seat: u8,
        reason: DefeatReason,
        events: &mut Vec<Event>,
    ) -> Result<(), RuleError> {
        if p.defeated & (1 << seat) != 0 {
            return Ok(());
        }
        let remain = self
            .rules
            .defeated_pieces_remain
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_remain"))?;
        // Resolve all three policies at the moment defeated pieces become relevant.
        self.rules
            .defeated_pieces_passable
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_passable"))?;
        self.rules
            .defeated_pieces_capturable
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_capturable"))?;
        let mask = match self.rules.defeated_piece_visibility {
            RevealScope::Unconfirmed => {
                return Err(RuleError::UnresolvedRule("defeated_piece_visibility"))
            }
            RevealScope::Nobody => 0,
            RevealScope::Everyone => 15,
            RevealScope::Participants => 1 << seat,
            RevealScope::ParticipantsAndAllies => (0..4)
                .filter(|&s| self.rules.seat_teams[s] == self.rules.seat_teams[seat as usize])
                .fold(0, |m, s| m | 1 << s),
        };
        p.defeated |= 1 << seat;
        for t in p.tokens.iter_mut().filter(|t| t.owner_seat == seat) {
            t.revealed_to |= mask;
            if !remain {
                if !t.captured {
                    p.casualties += 1;
                }
                t.captured = true;
            }
        }
        events.push(Event::Defeated {
            protocol_version: 1,
            seat,
            reason,
            revealed: if mask == 0 {
                Vec::new()
            } else {
                p.tokens
                    .iter()
                    .filter(|t| t.owner_seat == seat)
                    .map(|t| junqi_core::event::TokenReveal {
                        token_id: t.token_id,
                        piece: t.piece,
                    })
                    .collect()
            },
        });
        Ok(())
    }
    fn team_end(&self, p: &mut Position, events: &mut Vec<Event>) -> Result<(), RuleError> {
        match self.rules.team_victory {
            TeamVictory::Unconfirmed => return Err(RuleError::UnresolvedRule("team_victory")),
            TeamVictory::BothOpponentsDefeated => {}
        }
        let alive = [0, 1].map(|team| {
            (0..4).any(|s| self.rules.seat_teams[s] == team && p.defeated & (1 << s) == 0)
        });
        if !alive[0] || !alive[1] {
            let winner_team = match alive {
                [true, false] => Some(0),
                [false, true] => Some(1),
                _ => None,
            };
            p.over = Some(GameResult {
                winner_team,
                reason: GameOverReason::OpponentsDefeated,
            });
            events.push(Event::GameOver {
                protocol_version: 1,
                winner_team,
                reason: GameOverReason::OpponentsDefeated,
            });
        }
        Ok(())
    }
    fn advance(&self, p: &mut Position, events: &mut Vec<Event>) -> Result<(), RuleError> {
        self.team_end(p, events)?;
        if p.over.is_some() {
            return Ok(());
        }
        let step = match self.rules.turn_direction {
            TurnDirection::Unconfirmed => return Err(RuleError::UnresolvedRule("turn_direction")),
            TurnDirection::CounterClockwise => 1,
            TurnDirection::Clockwise => 3,
        };
        for _ in 0..4 {
            p.turn = (p.turn + step) % 4;
            if p.defeated & (1 << p.turn) != 0 {
                continue;
            }
            let moves = self.moves_for(p, p.turn)?;
            if !moves.is_empty() {
                p.legal_cache = Some(moves);
                return Ok(());
            }

            self.defeat(p, p.turn, DefeatReason::NoLegalMove, events)?;
            self.team_end(p, events)?;
            if p.over.is_some() {
                return Ok(());
            }
        }
        Err(invalid("no active turn after advance"))
    }
    fn step_count(
        p: &Position,
        mode: StepCounting,
        seat: u8,
        field: &'static str,
    ) -> Result<u32, RuleError> {
        match mode {
            StepCounting::Unconfirmed => Err(RuleError::UnresolvedRule(field)),
            StepCounting::GlobalPlies => Ok(p.ply),
            StepCounting::PerPlayerMoves => Ok(p.by_seat[seat as usize]),
        }
    }
    pub fn apply_move(&mut self, from: u16, to: u16) -> Result<Vec<Event>, RuleError> {
        if self.is_over() {
            return Err(invalid("game already over"));
        }
        if !self
            .legal_moves()?
            .iter()
            .any(|m| m.from == from && m.to == to)
        {
            return Err(invalid(format!("illegal move {from}->{to}")));
        }
        let mut next = self.p.clone();
        next.legal_cache = None;
        let seat = next.turn;
        let a = next
            .tokens
            .iter()
            .position(|t| !t.captured && t.node == from)
            .ok_or_else(|| invalid("missing attacker"))?;
        let d = next.tokens.iter().position(|t| !t.captured && t.node == to);
        let mut events = Vec::new();
        let mut died = Vec::new();
        next.tokens[a].moved = true;
        if let Some(d) = d {
            let attacker = next.tokens[a].piece;
            let defender = next.tokens[d].piece;
            let defender_seat = next.tokens[d].owner_seat;
            let result = resolve_battle(attacker, defender, &self.rules);
            let reveal = self.battle_visibility(seat, defender_seat)?;
            next.tokens[a].revealed_to |= reveal;
            next.tokens[d].revealed_to |= reveal;
            events.push(Event::Battle {
                protocol_version: 1,
                attacker_seat: seat,
                from,
                to,
                attacker: Some(attacker),
                defender: Some(defender),
                result,
                revealed: vec![
                    Reveal {
                        seat,
                        node: from,
                        piece: attacker,
                    },
                    Reveal {
                        seat: defender_seat,
                        node: to,
                        piece: defender,
                    },
                ],
            });
            if result != BattleResult::AttackerWins {
                next.tokens[a].captured = true;
                died.push(a);
            }
            if result != BattleResult::DefenderWins {
                next.tokens[d].captured = true;
                died.push(d);
            }
            if result == BattleResult::AttackerWins {
                next.tokens[a].node = to;
            }
        } else {
            next.tokens[a].node = to;
            events.push(Event::Move {
                protocol_version: 1,
                seat,
                from,
                to,
            });
        }
        if !next.tokens[a].captured
            && self
                .board
                .node(to)
                .is_some_and(|n| n.kind == NodeKind::Headquarters)
        {
            next.tokens[a].entered_hq = true;
        }
        next.casualties += died.len() as u32;
        for &index in &died {
            let t = next.tokens[index].clone();
            if t.piece == Piece::Commander {
                events.push(Event::CommanderDied {
                    protocol_version: 1,
                    seat: t.owner_seat,
                });
                if self
                    .rules
                    .commander_death_reveals_flag
                    .ok_or(RuleError::UnresolvedRule("commander_death_reveals_flag"))?
                {
                    if let Some(flag) = next.tokens.iter_mut().find(|f| {
                        f.owner_seat == t.owner_seat && f.piece == Piece::Flag && !f.captured
                    }) {
                        flag.revealed_to = 15;
                        events.push(Event::FlagRevealed {
                            protocol_version: 1,
                            seat: t.owner_seat,
                            node: flag.node,
                        });
                    }
                }
            }
            if t.piece == Piece::Flag {
                events.push(Event::FlagCaptured {
                    protocol_version: 1,
                    seat: t.owner_seat,
                });
                self.defeat(
                    &mut next,
                    t.owner_seat,
                    DefeatReason::FlagCaptured,
                    &mut events,
                )?;
            }
        }
        next.ply += 1;
        next.by_seat[seat as usize] += 1;
        if died.is_empty() {
            next.quiet += 1;
            next.quiet_by[seat as usize] += 1;
        } else {
            next.quiet = 0;
            next.quiet_by = [0; 4];
        }
        match self.rules.timeout_counting {
            TimeoutCounting::Unconfirmed => {
                return Err(RuleError::UnresolvedRule("timeout_counting"))
            }
            TimeoutCounting::Consecutive => next.timeouts[seat as usize] = 0,
            TimeoutCounting::Total => {}
        }
        let quiet = match self.rules.no_capture_counting {
            StepCounting::Unconfirmed => {
                return Err(RuleError::UnresolvedRule("no_capture_counting"))
            }
            StepCounting::GlobalPlies => next.quiet,
            StepCounting::PerPlayerMoves => next.quiet_by[seat as usize],
        };
        self.advance(&mut next, &mut events)?;
        if next.over.is_none() && quiet >= self.rules.no_capture_draw_steps as u32 {
            next.over = Some(GameResult {
                winner_team: None,
                reason: GameOverReason::NoCapture,
            });
            events.push(Event::GameOver {
                protocol_version: 1,
                winner_team: None,
                reason: GameOverReason::NoCapture,
            });
        }
        Ok(self.commit(next, events))
    }
    pub fn apply_timeout(&mut self, seat: u8) -> Result<Vec<Event>, RuleError> {
        if seat != self.p.turn || self.is_over() || self.p.setup_mask != 15 {
            return Err(invalid("timeout requires current active seat"));
        }
        if self.rules.timeout_counting == TimeoutCounting::Unconfirmed {
            return Err(RuleError::UnresolvedRule("timeout_counting"));
        }
        if self
            .rules
            .auto_move_on_timeout
            .ok_or(RuleError::UnresolvedRule("auto_move_on_timeout"))?
        {
            return Err(RuleError::Unsupported("automatic timeout move"));
        }
        let mut next = self.p.clone();
        next.legal_cache = None;
        next.timeouts[seat as usize] += 1;
        let mut events = vec![Event::Timeout {
            protocol_version: 1,
            seat,
        }];
        if next.timeouts[seat as usize] >= self.rules.timeout_limit as u32 {
            self.defeat(&mut next, seat, DefeatReason::Timeout, &mut events)?;
        }
        self.advance(&mut next, &mut events)?;
        Ok(self.commit(next, events))
    }
    pub fn apply_surrender(&mut self, seat: u8) -> Result<Vec<Event>, RuleError> {
        if seat != self.p.turn || self.is_over() {
            return Err(invalid("surrender requires current active seat"));
        }
        if Self::step_count(
            &self.p,
            self.rules.surrender_counting,
            seat,
            "surrender_counting",
        )? < self.rules.surrender_min_steps as u32
        {
            return Err(invalid("surrender before minimum steps"));
        }
        let outcome = self
            .rules
            .surrender_outcome
            .ok_or(RuleError::UnresolvedRule("surrender_outcome"))?;
        let winner_team = match outcome {
            SurrenderOutcome::TeamLoss => Some(1 - self.rules.seat_teams[seat as usize]),
            SurrenderOutcome::NoScore => None,
        };
        let mut next = self.p.clone();
        next.over = Some(GameResult {
            winner_team,
            reason: GameOverReason::Surrender,
        });
        Ok(self.commit(
            next,
            vec![
                Event::Surrender {
                    protocol_version: 1,
                    seat,
                },
                Event::GameOver {
                    protocol_version: 1,
                    winner_team,
                    reason: GameOverReason::Surrender,
                },
            ],
        ))
    }
    /// Derived records are assertions following a primary action, never applied twice.
    pub fn apply_event(&mut self, event: &Event) -> Result<(), RuleError> {
        event.validate()?;
        if let Some(expected) = self.pending.front() {
            if !event_matches(expected, event) {
                return Err(invalid("derived event differs from recomputed transition"));
            }
            self.pending.pop_front();
            return Ok(());
        }
        let before = self.p.clone();
        let length = self.events.len();
        let generated = match event {
            Event::Setup { seat, layout, .. } => self.setup(*seat, layout.clone())?,
            Event::Move { seat, from, to, .. } => {
                if *seat != self.turn() {
                    return Err(invalid("move seat out of turn"));
                }
                self.apply_move(*from, *to)?
            }
            Event::Battle {
                attacker_seat,
                from,
                to,
                ..
            } => {
                if *attacker_seat != self.turn() {
                    return Err(invalid("battle seat out of turn"));
                }
                self.apply_move(*from, *to)?
            }
            Event::Timeout { seat, .. } => self.apply_timeout(*seat)?,
            Event::Surrender { seat, .. } => self.apply_surrender(*seat)?,
            _ => return Err(invalid("derived event without causative primary action")),
        };
        if !event_matches(&generated[0], event) {
            self.p = before;
            self.events.truncate(length);
            return Err(invalid(
                "recorded event/battle result differs from recomputed transition",
            ));
        }
        self.pending = generated.into_iter().skip(1).collect();
        Ok(())
    }
    pub fn replay(
        board: Board,
        rules: RulesConfig,
        events: &[Event],
        allow_synthetic: bool,
    ) -> Result<Self, RuleError> {
        let mut game = Self::new(board, rules, allow_synthetic)?;
        for event in events {
            game.apply_event(event)?;
        }
        if !game.pending.is_empty() {
            return Err(invalid(
                "truncated event transaction: missing derived records",
            ));
        }
        Ok(game)
    }

    pub fn check_invariants(&self) -> Result<(), RuleError> {
        if self.p.setup_mask != 15 {
            return Err(invalid("invariants require four layouts"));
        }
        if self.p.tokens.len() != 100
            || self.p.tokens.iter().filter(|t| !t.captured).count() as u32 + self.p.casualties
                != 100
        {
            return Err(invalid("piece conservation violated"));
        }
        let mut occupied = std::collections::BTreeSet::new();
        let mut counts = [[0_u8; 12]; 4];
        for t in &self.p.tokens {
            if t.owner_seat >= 4 || self.board.node(t.node).is_none() {
                return Err(invalid("invalid token position/owner"));
            }
            if !t.captured && !occupied.insert(t.node) {
                return Err(invalid("two live tokens occupy one node"));
            }
            if !t.captured {
                counts[t.owner_seat as usize][t.piece as usize] += 1;
            }
        }
        for seat in counts {
            for (p, count) in seat.into_iter().enumerate() {
                if count > junqi_core::STANDARD_COUNTS[p] {
                    return Err(invalid("piece inventory exceeded"));
                }
            }
        }
        if self.hash() != self.recompute_hash() {
            return Err(invalid("incremental hash mismatch"));
        }
        Ok(())
    }

    pub fn score_steps(&self, seat: u8, two_player: bool) -> Result<u32, RuleError> {
        if seat >= 4 {
            return Err(invalid("invalid seat"));
        }
        let (mode, name) = if two_player {
            (
                self.rules.two_player_score_counting,
                "two_player_score_counting",
            )
        } else {
            (
                self.rules.four_player_score_counting,
                "four_player_score_counting",
            )
        };
        Self::step_count(&self.p, mode, seat, name)
    }
}
