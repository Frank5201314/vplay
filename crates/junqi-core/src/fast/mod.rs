//! Reversible, fully specified standard positions. Geometry comes from the caller's board.
mod movegen;

pub use movegen::Topology;

use crate::{BattleResult, Piece, RuleError, RulesConfig};

const MAX_NODES: usize = 145;
const MAX_PIECES: usize = 100;
const EMPTY: u8 = u8::MAX;
const MAX_NODE_ID: u16 = (1 << 14) - 1;
const BANK_WIDTH: usize = MAX_NODES.div_ceil(4);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameResult {
    TeamWin(u8),
    Draw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub node: u16,
    pub seat: u8,
    pub piece: Piece,
}

/// Endpoints use board IDs. Contact outcomes are resolved during generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Move(u32);

impl Move {
    const ATTACKER_DIES: u32 = 1 << 28;
    const DEFENDER_DIES: u32 = 1 << 29;
    const FLAG: u32 = 1 << 30;

    fn encode(from: u16, to: u16, battle: Option<BattleResult>, flag: bool) -> Self {
        let effects = match battle {
            Some(BattleResult::BothDie) => Self::ATTACKER_DIES | Self::DEFENDER_DIES,
            Some(BattleResult::AttackerWins) => Self::DEFENDER_DIES,
            Some(BattleResult::DefenderWins) => Self::ATTACKER_DIES,
            None => 0,
        };
        let contact = if flag { effects | Self::FLAG } else { effects };
        Self(u32::from(from) | (u32::from(to) << 14) | contact)
    }

    pub fn from(self) -> u16 {
        self.0 as u16 & MAX_NODE_ID
    }

    pub fn to(self) -> u16 {
        (self.0 >> 14) as u16 & MAX_NODE_ID
    }

    pub fn attacker_dies(self) -> bool {
        self.0 & Self::ATTACKER_DIES != 0
    }

    pub fn defender_dies(self) -> bool {
        self.0 & Self::DEFENDER_DIES != 0
    }

    pub fn captures_flag(self) -> bool {
        self.0 & Self::FLAG != 0
    }

    pub fn is_capture(self) -> bool {
        self.attacker_dies() || self.defender_dies()
    }
}

pub struct MoveList {
    entries: [Move; 512],
    len: usize,
}

impl Default for MoveList {
    fn default() -> Self {
        Self {
            entries: [Move(0); 512],
            len: 0,
        }
    }
}

impl MoveList {
    fn push(&mut self, mv: Move) {
        self.entries[self.len] = mv;
        self.len += 1;
    }

    pub fn as_slice(&self) -> &[Move] {
        &self.entries[..self.len]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PieceEntry {
    owner: u8,
    kind: Piece,
    node: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Turn {
    actor: u8,
    defeated: u8,
    quiet: u16,
    result: Option<GameResult>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Undo {
    turn: Turn,
    key: u64,
    mover: u8,
    from: u8,
    removed: u128,
}

/// A live entry is identified by cells[entry.node] == slot. Removed entries keep
/// their previous square for restoration, including every seat cleared in a turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position<'a> {
    topology: &'a Topology,
    cells: [u8; MAX_NODES],
    pieces: [PieceEntry; MAX_PIECES],
    occupied: [u128; 4],
    turn: Turn,
    key: u64,
    history: Vec<Undo>,
    draw_limit: u16,
}

impl<'a> Position<'a> {
    pub fn new(
        topology: &'a Topology,
        pieces: &[Placement],
        actor: u8,
        defeated: u8,
        quiet: u16,
    ) -> Result<Self, RuleError> {
        if actor >= 4 || defeated > 15 || pieces.len() > MAX_PIECES {
            return Err(RuleError::Invalid(
                "invalid standard position header".into(),
            ));
        }
        let draw_limit = RulesConfig::standard().no_capture_draw_steps;
        let mut pos = Self {
            topology,
            cells: [EMPTY; MAX_NODES],
            pieces: [PieceEntry {
                owner: EMPTY,
                kind: Piece::Flag,
                node: EMPTY,
            }; MAX_PIECES],
            occupied: [0; 4],
            turn: Turn {
                actor,
                defeated,
                quiet,
                result: None,
            },
            key: 0,
            // Each contact removes at least one piece. Between contacts the
            // draw clock bounds the entire run, including its final move.
            history: Vec::with_capacity(usize::from(draw_limit) * pieces.len()),
            draw_limit,
        };
        let mut counts = [[0u8; 12]; 4];
        for (i, placement) in pieces.iter().enumerate() {
            let node = topology
                .index(placement.node)
                .filter(|&node| topology.landing(node))
                .ok_or_else(|| RuleError::Invalid(format!("invalid landing {}", placement.node)))?;
            if placement.seat >= 4 || defeated & (1 << placement.seat) != 0 {
                return Err(RuleError::Invalid(
                    "piece belongs to an inactive seat".into(),
                ));
            }
            if pos.cells[usize::from(node)] != EMPTY {
                return Err(RuleError::Invalid("two pieces occupy one node".into()));
            }
            let count = &mut counts[usize::from(placement.seat)][placement.piece as usize];
            *count += 1;
            if *count > placement.piece.standard_count() {
                return Err(RuleError::Invalid("piece inventory exceeded".into()));
            }
            pos.pieces[i] = PieceEntry {
                owner: placement.seat,
                kind: placement.piece,
                node,
            };
            pos.place(i as u8, node);
        }
        let mut removed = 0;
        pos.adjudicate(&mut removed);
        Ok(pos)
    }

    pub fn actor(&self) -> u8 {
        self.turn.actor
    }
    pub fn defeated(&self) -> u8 {
        self.turn.defeated
    }
    pub fn quiet_plies(&self) -> u16 {
        self.turn.quiet
    }
    pub fn result(&self) -> Option<GameResult> {
        self.turn.result
    }

    pub fn piece_at(&self, node: u16) -> Option<Placement> {
        let index = self.topology.index(node)?;
        let slot = self.cells[usize::from(index)];
        let piece = self.pieces.get(usize::from(slot))?;
        Some(Placement {
            node,
            seat: piece.owner,
            piece: piece.kind,
        })
    }

    pub fn placements(&self) -> impl Iterator<Item = Placement> + '_ {
        self.pieces
            .iter()
            .enumerate()
            .filter(|(slot, piece)| {
                piece.node != EMPTY && self.cells[usize::from(piece.node)] == *slot as u8
            })
            .map(|(_, piece)| Placement {
                node: self.topology.node(piece.node),
                seat: piece.owner,
                piece: piece.kind,
            })
    }

    pub fn generate(&self, out: &mut MoveList) {
        out.len = 0;
        if self.result().is_none() {
            self.generate_for(self.actor(), out);
        }
    }

    pub fn generate_for(&self, seat: u8, out: &mut MoveList) {
        out.len = 0;
        if seat < 4 && self.defeated() & (1 << seat) == 0 {
            self.topology
                .generate(&self.cells, &self.pieces, &self.occupied, seat, false, out);
        }
    }

    pub fn generate_captures(&self, out: &mut MoveList) {
        out.len = 0;
        if self.result().is_none() {
            self.topology.generate(
                &self.cells,
                &self.pieces,
                &self.occupied,
                self.actor(),
                true,
                out,
            );
            let mut first = 0;
            for index in 0..out.len {
                if out.entries[index].captures_flag() {
                    out.entries.swap(first, index);
                    first += 1;
                }
            }
        }
    }

    /// Apply a move returned by generate for this exact position.
    pub fn make(&mut self, mv: Move) {
        let from = self.topology.index(mv.from()).expect("generated source");
        let to = self.topology.index(mv.to()).expect("generated destination");
        let mover = self.cells[usize::from(from)];
        let victim = self.cells[usize::from(to)];
        debug_assert_eq!(self.pieces[usize::from(mover)].owner, self.actor());
        debug_assert_eq!(mv.is_capture(), victim != EMPTY);
        debug_assert!(self.result().is_none());
        let mut undo = Undo {
            turn: self.turn,
            key: self.key,
            mover,
            from,
            removed: 0,
        };
        self.lift(mover);
        if mv.defender_dies() {
            self.lift(victim);
            undo.removed |= 1 << victim;
        }
        if !mv.attacker_dies() {
            self.place(mover, to);
        }
        if mv.captures_flag() {
            self.eliminate(self.pieces[usize::from(victim)].owner, &mut undo.removed);
        }
        self.turn.quiet = if mv.is_capture() {
            0
        } else {
            self.turn.quiet + 1
        };
        self.turn.actor = (self.turn.actor + 1) % 4;
        self.adjudicate(&mut undo.removed);
        self.history.push(undo);
    }

    pub fn unmake(&mut self) {
        let mut undo = self.history.pop().expect("no move to undo");
        let mover = self.pieces[usize::from(undo.mover)];
        if self.cells[usize::from(mover.node)] == undo.mover {
            self.lift(undo.mover);
        }
        self.place(undo.mover, undo.from);
        undo.removed &= !(1 << undo.mover);
        while undo.removed != 0 {
            let slot = undo.removed.trailing_zeros() as u8;
            undo.removed &= undo.removed - 1;
            self.place(slot, self.pieces[usize::from(slot)].node);
        }
        self.turn = undo.turn;
        debug_assert_eq!(self.key, undo.key);
    }

    fn place(&mut self, slot: u8, node: u8) {
        let index = usize::from(node);
        debug_assert_eq!(self.cells[index], EMPTY);
        let piece = &mut self.pieces[usize::from(slot)];
        piece.node = node;
        self.cells[index] = slot;
        self.occupied[index / BANK_WIDTH] |= 1 << (index % BANK_WIDTH);
        self.key ^= piece_key(*piece);
    }

    fn lift(&mut self, slot: u8) {
        let piece = self.pieces[usize::from(slot)];
        let index = usize::from(piece.node);
        debug_assert_eq!(self.cells[index], slot);
        self.cells[index] = EMPTY;
        self.occupied[index / BANK_WIDTH] &= !(1 << (index % BANK_WIDTH));
        self.key ^= piece_key(piece);
    }

    fn eliminate(&mut self, seat: u8, removed: &mut u128) {
        self.turn.defeated |= 1 << seat;
        for slot in 0..self.pieces.len() {
            let piece = self.pieces[slot];
            if piece.owner == seat && self.cells[usize::from(piece.node)] == slot as u8 {
                self.lift(slot as u8);
                *removed |= 1 << slot;
            }
        }
    }

    fn adjudicate(&mut self, removed: &mut u128) {
        loop {
            let east_west_out = self.turn.defeated & 0b0101 == 0b0101;
            let north_south_out = self.turn.defeated & 0b1010 == 0b1010;
            self.turn.result = match (east_west_out, north_south_out) {
                (false, true) => Some(GameResult::TeamWin(0)),
                (true, false) => Some(GameResult::TeamWin(1)),
                (true, true) => Some(GameResult::Draw),
                (false, false) => None,
            };
            if self.turn.result.is_some() {
                return;
            }
            let seat = self.turn.actor;
            if self.turn.defeated & (1 << seat) == 0 {
                if self
                    .topology
                    .has_move(&self.cells, &self.pieces, &self.occupied, seat)
                {
                    if self.turn.quiet >= self.draw_limit {
                        self.turn.result = Some(GameResult::Draw);
                    }
                    return;
                }
                self.eliminate(seat, removed);
            }
            self.turn.actor = (seat + 1) % 4;
        }
    }

    /// Repetition ignores the no-contact clock, while cached evaluations must include it.
    pub fn repetition_key(&self) -> u64 {
        self.key ^ mix(0x10000 | u64::from(self.actor()) | (u64::from(self.defeated()) << 2))
    }

    pub fn zobrist_key(&self) -> u64 {
        self.repetition_key() ^ mix(0x20000 | u64::from(self.quiet_plies()))
    }
}

// Stateless SplitMix64 supplies reproducible Zobrist words without a runtime RNG.
fn mix(input: u64) -> u64 {
    let mut value = input.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn piece_key(piece: PieceEntry) -> u64 {
    mix(u64::from(piece.node) | ((piece.kind as u64) << 8) | (u64::from(piece.owner) << 12))
}

/// Count legal sequences of exactly depth plies. Only the root is copied.
pub fn perft(pos: &Position<'_>, depth: u32) -> u64 {
    fn visit(pos: &mut Position<'_>, depth: u32) -> u64 {
        if depth == 0 {
            return 1;
        }
        let mut legal = MoveList::default();
        pos.generate(&mut legal);
        if depth == 1 {
            return legal.len as u64;
        }
        let mut leaves = 0;
        for &mv in legal.as_slice() {
            pos.make(mv);
            leaves += visit(pos, depth - 1);
            pos.unmake();
        }
        leaves
    }
    let mut working = pos.clone();
    working.history.reserve(depth as usize);
    visit(&mut working, depth)
}
