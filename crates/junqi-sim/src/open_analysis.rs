//! Read-only transitions over explicitly visible information for local analysis.
//!
//! No session or hidden identity is read. `validate_info` is the root boundary;
//! descendants produced by this domain preserve its validated provenance.
use crate::manual::contact_deaths;
use junqi_core::{
    fast::Topology,
    movegen::{
        generate_moves, generate_moves_with_paths, Move, MoveGenerator, MoveKind, MoverClass,
        Occupancy, Occupant, VerifiedMove,
    },
    resolve_battle, BattleResult, Board, NodeKind, Piece, RuleError, RulesConfig,
};
use junqi_info::{
    open::{open_pieces, validate_open_info, OpenPiece},
    InfoState,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct OpenDomain {
    board: Board,
    rules: RulesConfig,
    landing: BTreeSet<u16>,
    configured_contacts: bool,
    standard_rules: bool,
    dense_occupancy_len: Option<usize>,
    mobility_topology: Option<Arc<Topology>>,
}

/// Empty legal destinations for each seat. `common_empty` is a per-seat set;
/// its intersection with the teammate's set is the cooperation feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenMobility {
    pub rail_empty: [BTreeSet<u16>; 4],
    pub common_empty: [BTreeSet<u16>; 4],
    pub camp_counts: [i32; 4],
    pub movegen_calls: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenContact {
    pub target: u16,
    pub attacker: Piece,
    pub defender: Piece,
    pub result: BattleResult,
}

/// The immutable snapshot and canonical action batch admitted by core move generation.
pub struct OpenActionPreviews<'a> {
    domain: &'a OpenDomain,
    info: &'a InfoState,
    pieces: Vec<OpenPiece>,
    seat: u8,
    legal: Vec<Move>,
}

impl OpenActionPreviews<'_> {
    pub fn contact(&self, seat: u8, action: &Move) -> Result<Option<OpenContact>, RuleError> {
        self.domain.contact(&self.pieces, seat, action)
    }

    /// Apply only a canonical action generated for this seat and this snapshot.
    /// Contact and its unresolved rule gates are still checked by the domain.
    pub fn advance(&self, seat: u8, action: &Move) -> Result<InfoState, RuleError> {
        if seat != self.seat || self.legal.binary_search(action).is_err() {
            return Err(invalid("action is not in the prepared legal move batch"));
        }
        self.domain
            .apply_legal(self.info, &self.pieces, seat, action)
    }
}

/// Contacts and central access obtained alongside legal mobility for all seats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenPressure {
    pub contacts: [Vec<OpenContact>; 4],
    pub center_reachable: [BTreeSet<u16>; 4],
    pub center_occupied: [i32; 4],
}

impl OpenDomain {
    pub fn new(
        board: Board,
        rules: RulesConfig,
        landing: BTreeSet<u16>,
    ) -> Result<Self, RuleError> {
        if board.synthetic {
            return Err(invalid("open analysis does not accept synthetic topology"));
        }
        board
            .validate_for_play()
            .map_err(|e| invalid(e.to_string()))?;
        rules.validate().map_err(|e| invalid(e.to_string()))?;
        if landing.len() != 129 || landing.iter().any(|id| board.node(*id).is_none()) {
            return Err(invalid(
                "open analysis requires the 129 approved landing nodes",
            ));
        }
        if rules.allow_allied_capture {
            return Err(RuleError::UnresolvedRule("allow_allied_capture"));
        }
        Ok(Self {
            board,
            rules,
            landing,
            configured_contacts: false,
            standard_rules: false,
            dense_occupancy_len: None,
            mobility_topology: None,
        })
    }

    /// Use the explicitly selected local outcomes while keeping unsupported
    /// flag capture, turn adjudication, and unseen effects outside the search.
    pub fn using_configured_contacts(mut self) -> Self {
        self.configured_contacts = true;
        self
    }

    /// Adjudicate the finalized standard profile for fully visible search.
    pub fn using_standard_rules(mut self) -> Self {
        self.rules = RulesConfig::standard();
        self.configured_contacts = true;
        self.standard_rules = true;
        // Older layouts may use IDs outside the compact search format.
        self.mobility_topology = Topology::new(&self.board, &self.landing).ok().map(Arc::new);
        let nodes = &self.board.nodes;
        self.dense_occupancy_len = nodes
            .iter()
            .enumerate()
            .all(|(index, node)| usize::from(node.id) == index)
            .then_some(nodes.len());
        self
    }

    /// Resolve a prospective turn after the previous move (or at the root).
    /// A skipped or newly eliminated seat consumes no ply. `None` means that
    /// at most one team remains; the defeated mask identifies the winner.
    pub fn normalize_standard_turn(
        &self,
        info: &mut InfoState,
        mut seat: u8,
    ) -> Result<Option<u8>, RuleError> {
        if !self.standard_rules {
            return Err(RuleError::Unsupported("standard_turn_adjudication"));
        }
        if seat >= 4 {
            return Err(invalid("seat must be 0..3"));
        }
        if info.defeated != 0 {
            remove_defeated_pieces(info);
        }
        loop {
            let remaining_teams = self
                .rules
                .seat_teams
                .iter()
                .enumerate()
                .filter(|(seat, _)| info.defeated & (1 << seat) == 0)
                .fold(0u8, |teams, (_, team)| teams | (1 << team));
            if remaining_teams.count_ones() < 2 {
                return Ok(None);
            }
            if info.defeated & (1 << seat) == 0 {
                if self.has_standard_move(info, seat)? {
                    return Ok(Some(seat));
                }
                eliminate_seat(info, seat);
            }
            seat = (seat + 1) % 4;
        }
    }

    fn has_standard_move(&self, info: &InfoState, seat: u8) -> Result<bool, RuleError> {
        let pieces = open_pieces(info)?;
        let graph = MoveGenerator::new(&self.board);
        let mut movable = false;
        for piece in &pieces {
            if piece.seat != seat || matches!(piece.piece, Piece::Mine | Piece::Flag) {
                continue;
            }
            let Some(source) = graph.node(piece.node) else {
                continue;
            };
            if source.kind == NodeKind::Headquarters {
                continue;
            }
            movable = true;
            // Every candidate here is a single legal road edge. Only if no
            // such witness exists do we need the full core rail traversal.
            for &target in &source.roads {
                if target == source.id || !self.landing.contains(&target) {
                    continue;
                }
                let can_land = match pieces.binary_search_by_key(&target, |p| p.node) {
                    Err(_) => true,
                    Ok(index) => {
                        self.rules.seat_teams[usize::from(pieces[index].seat)]
                            != self.rules.seat_teams[usize::from(seat)]
                            && graph
                                .node(target)
                                .is_some_and(|node| node.kind != NodeKind::Camp)
                    }
                };
                if can_land {
                    return Ok(true);
                }
            }
        }
        if !movable {
            return Ok(false);
        }
        Ok(graph
            .generate_moves(
                &self.rules,
                &occupancy(&pieces, self.dense_occupancy_len),
                seat,
            )?
            .iter()
            .any(|action| self.landing.contains(&action.to)))
    }

    /// Validate an externally supplied root once, before passing its descendants
    /// between the search and this domain. Graph validation occurs only in `new`.
    pub fn validate_info(&self, info: &InfoState) -> Result<(), RuleError> {
        validate_open_info(&self.board, info)?;
        let pieces = self.pieces(info)?;
        if pieces.iter().any(|p| !self.landing.contains(&p.node)) {
            return Err(invalid("a live piece occupies a non-landing routing node"));
        }
        Ok(())
    }

    pub fn actions(&self, info: &InfoState, seat: u8) -> Result<Vec<VerifiedMove>, RuleError> {
        let pieces = self.pieces(info)?;
        self.actions_for_pieces(&pieces, seat)
    }

    pub fn actions_with_previews<'a>(
        &'a self,
        info: &'a InfoState,
        seat: u8,
    ) -> Result<(Vec<VerifiedMove>, OpenActionPreviews<'a>), RuleError> {
        let pieces = self.pieces(info)?;
        let actions = self.actions_for_pieces(&pieces, seat)?;
        // actions_for_pieces returns one canonical Move per pair, ordered by (from, to).
        let legal = actions.iter().map(|witness| witness.action).collect();
        Ok((
            actions,
            OpenActionPreviews {
                domain: self,
                info,
                pieces,
                seat,
                legal,
            },
        ))
    }

    fn actions_for_pieces(
        &self,
        pieces: &[OpenPiece],
        seat: u8,
    ) -> Result<Vec<VerifiedMove>, RuleError> {
        let occupancy = occupancy(pieces, self.dense_occupancy_len);
        let witnessed = generate_moves_with_paths(&self.board, &self.rules, &occupancy, seat)?;
        let mut unique = BTreeMap::new();
        // Core orders Road before Rail. The first witness therefore canonically
        // represents an adjacent dual road/rail move without duplicate choices.
        for action in witnessed {
            if self.landing.contains(&action.action.to) {
                unique
                    .entry((action.action.from, action.action.to))
                    .or_insert(action);
            }
        }
        Ok(unique.into_values().collect())
    }

    /// Contact preview only: a successful preview does not authorize the route.
    /// `advance` always verifies the action through the core generator first.
    pub fn preview_battle(
        &self,
        info: &InfoState,
        seat: u8,
        action: &Move,
    ) -> Result<Option<BattleResult>, RuleError> {
        Ok(self
            .preview_contact(info, seat, action)?
            .map(|contact| contact.result))
    }

    pub fn preview_contact(
        &self,
        info: &InfoState,
        seat: u8,
        action: &Move,
    ) -> Result<Option<OpenContact>, RuleError> {
        let pieces = self.pieces(info)?;
        self.contact(&pieces, seat, action)
    }

    /// Apply a verified, confirmed contact atomically to a fresh visible copy.
    /// The caller's snapshot, token IDs, and original session are never mutated.
    pub fn advance(
        &self,
        info: &InfoState,
        seat: u8,
        action: &Move,
    ) -> Result<InfoState, RuleError> {
        let pieces = self.pieces(info)?;
        let occupancy = occupancy(&pieces, self.dense_occupancy_len);
        // Move ordering puts Road before Rail for the same pair, as in actions().
        // Verification only needs the canonical move, so it need not build paths.
        if !self.landing.contains(&action.to)
            || generate_moves(&self.board, &self.rules, &occupancy, seat)?
                .into_iter()
                .find(|m| m.from == action.from && m.to == action.to)
                != Some(*action)
        {
            return Err(invalid(
                "action is not a canonical legal open-analysis move",
            ));
        }
        self.apply_legal(info, &pieces, seat, action)
    }

    fn apply_legal(
        &self,
        info: &InfoState,
        pieces: &[OpenPiece],
        seat: u8,
        action: &Move,
    ) -> Result<InfoState, RuleError> {
        let battle = self
            .contact(pieces, seat, action)?
            .map(|contact| contact.result);
        let (attacker_dies, defender_dies) = contact_deaths(battle);
        let attacker = pieces
            .iter()
            .find(|p| p.node == action.from)
            .expect("core validated the source");
        let defender = pieces.iter().find(|p| p.node == action.to);
        let enters_hq = self
            .board
            .node(action.to)
            .expect("core validated the destination")
            .kind
            == NodeKind::Headquarters;
        let mut next = info.clone();
        for token in &mut next.own {
            if token.token_id == attacker.token_id {
                token.moved = true;
                token.captured = attacker_dies;
                if !attacker_dies {
                    token.node = action.to;
                    token.entered_hq |= enters_hq;
                }
            }
            if defender_dies && defender.is_some_and(|d| d.token_id == token.token_id) {
                token.captured = true;
            }
        }
        for token in &mut next.opponents {
            if token.token_id == attacker.token_id {
                token.moved = true;
                token.captured = attacker_dies;
                if !attacker_dies {
                    token.node = action.to;
                    token.entered_hq |= enters_hq;
                }
            }
            if defender_dies && defender.is_some_and(|d| d.token_id == token.token_id) {
                token.captured = true;
            }
        }
        if self.standard_rules && defender_dies {
            if let Some(flag) = defender.filter(|p| p.piece == Piece::Flag) {
                eliminate_seat(&mut next, flag.seat);
            }
        }
        Ok(next)
    }

    pub fn mobility(&self, info: &InfoState) -> Result<OpenMobility, RuleError> {
        self.collect_mobility(info, None)
    }

    pub fn mobility_including_pressure(
        &self,
        info: &InfoState,
    ) -> Result<(OpenMobility, OpenPressure), RuleError> {
        let mut pressure = OpenPressure::default();
        let mobility = self.collect_mobility(info, Some(&mut pressure))?;
        Ok((mobility, pressure))
    }

    fn collect_mobility(
        &self,
        info: &InfoState,
        mut pressure: Option<&mut OpenPressure>,
    ) -> Result<OpenMobility, RuleError> {
        let pieces = self.pieces(info)?;
        let occupancy = occupancy(&pieces, self.dense_occupancy_len);
        let graph = MoveGenerator::new(&self.board);
        let mut result = OpenMobility {
            rail_empty: std::array::from_fn(|_| BTreeSet::new()),
            common_empty: std::array::from_fn(|_| BTreeSet::new()),
            camp_counts: [0; 4],
            movegen_calls: 0,
        };
        for p in &pieces {
            let Some(node) = graph.node(p.node) else {
                continue;
            };
            if node.kind == NodeKind::Camp {
                result.camp_counts[p.seat as usize] += 1;
            }
            if let Some(pressure) = pressure.as_deref_mut() {
                if node.seat.is_none() && self.landing.contains(&node.id) {
                    pressure.center_occupied[p.seat as usize] += 1;
                }
            }
        }
        let mut observe = |seat: u8, action: Move| {
            let index = usize::from(seat);
            if let Some((_, defender)) = occupancy.get(action.to) {
                if let Some(pressure) = pressure.as_deref_mut() {
                    let (_, attacker) = occupancy.get(action.from).expect("legal move source");
                    if let Ok(result @ (BattleResult::AttackerWins | BattleResult::BothDie)) =
                        self.confirmed_contact(attacker, defender)
                    {
                        pressure.contacts[index].push(OpenContact {
                            target: action.to,
                            attacker,
                            defender,
                            result,
                        });
                    }
                }
                return;
            }
            if action.kind == MoveKind::Rail {
                result.rail_empty[index].insert(action.to);
            }
            if let Some(node) = graph.node(action.to) {
                if node.kind != NodeKind::Headquarters {
                    result.common_empty[index].insert(action.to);
                }
                if let Some(pressure) = pressure.as_deref_mut() {
                    if node.seat.is_none() {
                        pressure.center_reachable[index].insert(action.to);
                    }
                }
            }
        };
        if let Some(topology) = &self.mobility_topology {
            topology.visit_routes(&occupancy, observe)?;
            result.movegen_calls = 1;
        } else {
            for seat in 0..4 {
                result.movegen_calls += 1;
                for action in graph.generate_moves(&self.rules, &occupancy, seat)? {
                    if self.landing.contains(&action.to) {
                        observe(seat, action);
                    }
                }
            }
        }
        Ok(result)
    }

    fn pieces(&self, info: &InfoState) -> Result<Vec<OpenPiece>, RuleError> {
        if !self.standard_rules && info.defeated != 0 {
            return Err(RuleError::UnresolvedRule("defeated_position_adjudication"));
        }
        let mut pieces = open_pieces(info)?;
        if info.defeated != 0 {
            pieces.retain(|piece| info.defeated & (1 << piece.seat) == 0);
        }
        Ok(pieces)
    }

    fn contact(
        &self,
        pieces: &[OpenPiece],
        seat: u8,
        action: &Move,
    ) -> Result<Option<OpenContact>, RuleError> {
        if seat >= 4 || !self.landing.contains(&action.to) {
            return Err(invalid("invalid acting seat or destination"));
        }
        // open_pieces orders by node. Find the source and target ranges
        // without walking every team member for each quiet move.
        let attacker = pieces[pieces.partition_point(|p| p.node < action.from)..]
            .iter()
            .take_while(|p| p.node == action.from)
            .find(|p| p.seat == seat)
            .ok_or_else(|| invalid("visible attacker does not belong to the acting seat"))?;
        let Some(defender) = pieces
            .get(pieces.partition_point(|p| p.node < action.to))
            .filter(|p| p.node == action.to)
        else {
            return Ok(None);
        };
        if self.rules.seat_teams[defender.seat as usize] == self.rules.seat_teams[seat as usize] {
            return Err(invalid("cannot contact a teammate's piece"));
        }
        Ok(Some(OpenContact {
            target: defender.node,
            attacker: attacker.piece,
            defender: defender.piece,
            result: self.confirmed_contact(attacker.piece, defender.piece)?,
        }))
    }

    fn confirmed_contact(
        &self,
        attacker: Piece,
        defender: Piece,
    ) -> Result<BattleResult, RuleError> {
        if defender == Piece::Flag && !self.standard_rules {
            return Err(RuleError::UnresolvedRule("flag_capture_adjudication"));
        }
        if attacker == defender && attacker != Piece::Bomb && !self.configured_contacts {
            return Err(RuleError::UnresolvedRule("equal_rank_both_die"));
        }
        let battle = resolve_battle(attacker, defender, &self.rules);
        let (attacker_dies, defender_dies) = contact_deaths(Some(battle));
        // A flag reveal has no additional effect on this fully visible state.
        // A commander casualty still requires the local choice to be supplied.
        let commander_died = (attacker_dies && attacker == Piece::Commander)
            || (defender_dies && defender == Piece::Commander);
        if commander_died
            && (!self.configured_contacts || self.rules.commander_death_reveals_flag.is_none())
        {
            return Err(RuleError::UnresolvedRule("commander_death_reveals_flag"));
        }
        Ok(battle)
    }
}

fn eliminate_seat(info: &mut InfoState, seat: u8) {
    info.defeated |= 1 << seat;
    remove_defeated_pieces(info);
}

fn remove_defeated_pieces(info: &mut InfoState) {
    for token in &mut info.own {
        token.captured |= info.defeated & (1 << token.owner_seat) != 0;
    }
    for token in &mut info.opponents {
        token.captured |= info.defeated & (1 << token.owner_seat) != 0;
    }
}

enum VisibleOccupancy {
    Dense(Vec<Option<(Occupant, Piece)>>),
    Sparse(BTreeMap<u16, (Occupant, Piece)>),
}

impl VisibleOccupancy {
    fn get(&self, node: u16) -> Option<(Occupant, Piece)> {
        match self {
            Self::Dense(nodes) => nodes.get(usize::from(node)).copied().flatten(),
            Self::Sparse(nodes) => nodes.get(&node).copied(),
        }
    }
}

impl Occupancy for VisibleOccupancy {
    fn at(&self, node: u16) -> Option<Occupant> {
        self.get(node).map(|(occupant, _)| occupant)
    }
}

fn occupancy(pieces: &[OpenPiece], dense_len: Option<usize>) -> VisibleOccupancy {
    let entries = || {
        pieces.iter().map(|p| {
            let occupant = Occupant {
                seat: p.seat,
                class: match p.piece {
                    Piece::Flag | Piece::Mine => MoverClass::Immobile,
                    Piece::Engineer => MoverClass::Engineer,
                    _ => MoverClass::Ordinary,
                },
                defeated: false,
            };
            (p.node, (occupant, p.piece))
        })
    };
    if let Some(len) = dense_len {
        let mut nodes = vec![None; len];
        for (node, entry) in entries() {
            if let Some(slot) = nodes.get_mut(usize::from(node)) {
                *slot = Some(entry);
            }
        }
        VisibleOccupancy::Dense(nodes)
    } else {
        VisibleOccupancy::Sparse(entries().collect())
    }
}

fn invalid(message: impl Into<String>) -> RuleError {
    RuleError::Invalid(message.into())
}
