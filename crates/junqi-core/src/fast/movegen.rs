use super::{Move, MoveList, PieceEntry, BANK_WIDTH, EMPTY, MAX_NODES, MAX_NODE_ID, MAX_PIECES};
use crate::{
    movegen::{Move as Route, MoveKind, MoverClass, Occupancy},
    resolve_battle, BattleResult, Board, BoardNode, NodeKind, Piece, RuleError, RulesConfig,
};
use std::collections::{BTreeMap, BTreeSet};

type NodeMask = [u128; 4];

#[derive(Debug, PartialEq, Eq)]
struct RailStep {
    target: u8,
    // End of this branch, including every continuation through target.
    after: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Node {
    id: u16,
    headquarters: bool,
    roads: NodeMask,
    rail_edges: NodeMask,
    ordinary_rails: Vec<RailStep>,
}

/// Tables compiled once from the validated runtime board and its landing set.
#[derive(Debug, PartialEq, Eq)]
pub struct Topology {
    nodes: Vec<Node>,
    dense_ids: bool,
    landing: NodeMask,
    camps: NodeMask,
    teams: [u8; 4],
    battle: [[BattleResult; 12]; 12],
}

impl Topology {
    pub fn new(board: &Board, landing: &BTreeSet<u16>) -> Result<Self, RuleError> {
        board
            .validate_structure()
            .map_err(|error| RuleError::Invalid(error.to_string()))?;
        if board.nodes.is_empty() || board.nodes.len() > MAX_NODES {
            return Err(RuleError::Invalid(format!(
                "fast topology requires 1 to {MAX_NODES} nodes"
            )));
        }
        let mut sources: Vec<_> = board.nodes.iter().collect();
        sources.sort_unstable_by_key(|node| node.id);
        let indices: BTreeMap<_, _> = sources
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id, index as u8))
            .collect();
        if sources.last().expect("non-empty board").id > MAX_NODE_ID {
            return Err(RuleError::Invalid(format!(
                "fast move encoding supports node ids up to {MAX_NODE_ID}"
            )));
        }
        let landing_mask = landing.iter().try_fold([0; 4], |mut mask, node| {
            let index = indices
                .get(node)
                .ok_or_else(|| RuleError::Invalid(format!("unknown landing node {node}")))?;
            insert(&mut mask, *index);
            Ok::<_, RuleError>(mask)
        })?;
        let dense_ids = sources
            .iter()
            .enumerate()
            .all(|(index, node)| index == usize::from(node.id));
        let mut camps = [0; 4];
        let mut nodes = Vec::with_capacity(sources.len());
        for (index, source) in sources.iter().enumerate() {
            if source.kind == NodeKind::Camp {
                insert(&mut camps, index as u8);
            }
            let roads = mask_of(source.roads.iter().map(|id| indices[id]));
            let rail_edges = mask_of(source.rails.iter().map(|edge| indices[&edge.to]));
            let ordinary_rails = RailCompiler::new(&sources, &indices, index as u8).compile()?;
            nodes.push(Node {
                id: source.id,
                headquarters: source.kind == NodeKind::Headquarters,
                roads,
                rail_edges,
                ordinary_rails,
            });
        }
        let rules = RulesConfig::standard();
        Ok(Self {
            nodes,
            dense_ids,
            landing: landing_mask,
            camps,
            teams: rules.seat_teams,
            battle: std::array::from_fn(|a| {
                std::array::from_fn(|d| resolve_battle(Piece::ALL[a], Piece::ALL[d], &rules))
            }),
        })
    }

    pub(super) fn index(&self, node: u16) -> Option<u8> {
        if self.dense_ids {
            (usize::from(node) < self.nodes.len()).then_some(node as u8)
        } else {
            self.nodes
                .binary_search_by_key(&node, |entry| entry.id)
                .ok()
                .map(|index| index as u8)
        }
    }

    pub(super) fn node(&self, index: u8) -> u16 {
        self.nodes[usize::from(index)].id
    }

    pub(super) fn landing(&self, index: u8) -> bool {
        contains(&self.landing, index)
    }

    pub(super) fn headquarters(&self, index: u8) -> bool {
        self.nodes[usize::from(index)].headquarters
    }

    fn is_mover(&self, piece: &PieceEntry, slot: usize, cells: &[u8; MAX_NODES], seat: u8) -> bool {
        piece.owner == seat
            && piece.node != EMPTY
            && cells[usize::from(piece.node)] == slot as u8
            && !matches!(piece.kind, Piece::Mine | Piece::Flag)
            && !self.headquarters(piece.node)
    }

    fn targets(&self, from: u8, engineer: bool, occupied: &NodeMask) -> (NodeMask, NodeMask) {
        let rail = if engineer {
            self.engineer_rail(from, occupied)
        } else {
            let mut rail = [0; 4];
            self.ordinary_rail(from, occupied, |target| {
                insert(&mut rail, target);
                false
            });
            rail
        };
        let roads = &self.nodes[usize::from(from)].roads;
        let all = std::array::from_fn(|lane| {
            (roads[lane] | rail[lane]) & self.landing[lane] & !(self.camps[lane] & occupied[lane])
        });
        (all, rail)
    }

    /// Emit both kinds for dual road/rail edges. Analysis counts railway access
    /// separately, while a search move is unique by its endpoints.
    pub fn visit_routes(
        &self,
        occupancy: &impl Occupancy,
        mut visit: impl FnMut(u8, Route),
    ) -> Result<(), RuleError> {
        let mut occupied = [0; 4];
        let mut sides = [[0; 4]; 2];
        let mut sources = [None; MAX_NODES];
        for (i, node) in self.nodes.iter().enumerate() {
            let Some(piece) = occupancy.at(node.id) else {
                continue;
            };
            if piece.defeated {
                continue;
            }
            let team = *self
                .teams
                .get(usize::from(piece.seat))
                .ok_or_else(|| RuleError::Invalid("invalid occupant seat".into()))?;
            insert(&mut occupied, i as u8);
            insert(&mut sides[usize::from(team)], i as u8);
            if piece.class != MoverClass::Immobile && !node.headquarters {
                sources[i] = Some(piece);
            }
        }
        for (index, source) in sources.iter().enumerate() {
            let Some(piece) = source else { continue };
            let node = &self.nodes[index];
            let allies = &sides[usize::from(self.teams[usize::from(piece.seat)])];
            let (mut targets, rail) =
                self.targets(index as u8, piece.class == MoverClass::Engineer, &occupied);
            for (bits, friendly) in targets.iter_mut().zip(allies) {
                *bits &= !friendly;
            }
            for target in drain(targets) {
                let from = node.id;
                let to = self.node(target);
                if contains(&node.roads, target) {
                    visit(
                        piece.seat,
                        Route {
                            from,
                            to,
                            kind: MoveKind::Road,
                        },
                    );
                }
                if contains(&rail, target) {
                    visit(
                        piece.seat,
                        Route {
                            from,
                            to,
                            kind: MoveKind::Rail,
                        },
                    );
                }
            }
        }
        Ok(())
    }

    pub(super) fn generate(
        &self,
        cells: &[u8; MAX_NODES],
        pieces: &[PieceEntry; MAX_PIECES],
        occupied: &NodeMask,
        seat: u8,
        captures_only: bool,
        out: &mut MoveList,
    ) {
        for (slot, piece) in pieces.iter().enumerate() {
            if !self.is_mover(piece, slot, cells, seat) {
                continue;
            }
            let from = piece.node;
            let (mut targets, _) = self.targets(from, piece.kind == Piece::Engineer, occupied);
            if captures_only {
                for (bits, taken) in targets.iter_mut().zip(occupied) {
                    *bits &= taken;
                }
            }
            let node = self.node(from);
            for target in drain(targets) {
                let victim = cells[usize::from(target)];
                let (battle, flag) = if victim == EMPTY {
                    (None, false)
                } else {
                    let defender = &pieces[usize::from(victim)];
                    if self.teams[usize::from(seat)] == self.teams[usize::from(defender.owner)] {
                        continue;
                    }
                    (
                        Some(self.battle[piece.kind as usize][defender.kind as usize]),
                        defender.kind == Piece::Flag,
                    )
                };
                out.push(Move::encode(node, self.node(target), battle, flag));
            }
        }
    }

    pub(super) fn has_move(
        &self,
        cells: &[u8; MAX_NODES],
        pieces: &[PieceEntry; MAX_PIECES],
        occupied: &NodeMask,
        seat: u8,
    ) -> bool {
        let legal_target = |node: u8| {
            if !self.landing(node) {
                return false;
            }
            let victim = cells[usize::from(node)];
            victim == EMPTY
                || (!contains(&self.camps, node)
                    && self.teams[usize::from(seat)]
                        != self.teams[usize::from(pieces[usize::from(victim)].owner)])
        };
        for (slot, piece) in pieces.iter().enumerate() {
            if !self.is_mover(piece, slot, cells, seat) {
                continue;
            }
            let from = piece.node;
            let node = &self.nodes[usize::from(from)];
            if drain(node.roads).any(legal_target) {
                return true;
            }
            if piece.kind == Piece::Engineer {
                if drain(self.engineer_rail(from, occupied)).any(legal_target) {
                    return true;
                }
            } else if self.ordinary_rail(from, occupied, legal_target) {
                return true;
            }
        }
        false
    }

    fn ordinary_rail(
        &self,
        source: u8,
        occupied: &NodeMask,
        mut stop_at: impl FnMut(u8) -> bool,
    ) -> bool {
        let steps = &self.nodes[usize::from(source)].ordinary_rails;
        let mut index = 0;
        while let Some(step) = steps.get(index) {
            if stop_at(step.target) {
                return true;
            }
            index = if contains(occupied, step.target) {
                step.after
            } else {
                index + 1
            };
        }
        false
    }

    fn engineer_rail(&self, source: u8, occupied: &NodeMask) -> NodeMask {
        let mut reached = self.nodes[usize::from(source)].rail_edges;
        let (lane, source_bit) = bit(source);
        reached[lane] |= source_bit;
        let mut frontier = std::array::from_fn(|i| reached[i] & !occupied[i]);
        while frontier.iter().any(|bits| *bits != 0) {
            let mut neighbors = [0; 4];
            for node in drain(frontier) {
                let edges = self.nodes[usize::from(node)].rail_edges;
                for lane in 0..neighbors.len() {
                    neighbors[lane] |= edges[lane];
                }
            }
            for lane in 0..neighbors.len() {
                let fresh = neighbors[lane] & !reached[lane];
                reached[lane] |= fresh;
                frontier[lane] = fresh & !occupied[lane];
            }
        }
        reached[lane] &= !source_bit;
        reached
    }
}

struct RailCompiler<'a> {
    nodes: &'a [&'a BoardNode],
    indices: &'a BTreeMap<u16, u8>,
    source: u8,
    path: Vec<(u8, u8, u8)>,
    steps: Vec<RailStep>,
}

impl<'a> RailCompiler<'a> {
    fn new(nodes: &'a [&'a BoardNode], indices: &'a BTreeMap<u16, u8>, source: u8) -> Self {
        Self {
            nodes,
            indices,
            source,
            path: Vec::new(),
            steps: Vec::new(),
        }
    }

    fn compile(mut self) -> Result<Vec<RailStep>, RuleError> {
        for edge in &self.nodes[usize::from(self.source)].rails {
            self.append(self.source, self.indices[&edge.to], u8::from(edge.arc))?;
        }
        Ok(self.steps)
    }

    fn append(&mut self, prev: u8, at: u8, used: u8) -> Result<(), RuleError> {
        let state = (prev, at, used);
        // Different routes to a state can have different blockers. Eliminate
        // loops within a route without pruning its separately reachable siblings.
        if at == self.source || self.path.contains(&state) {
            return Ok(());
        }
        self.path.push(state);
        let entry = self.steps.len();
        self.steps.push(RailStep {
            target: at,
            after: 0,
        });
        let node = self.nodes[usize::from(at)];
        let before = self.nodes[usize::from(prev)].id;
        let incoming_arc = node.rails.iter().any(|edge| edge.to == before && edge.arc);
        for edge in &node.rails {
            if edge.to == before || !node.rail_through.contains(&[before, edge.to]) {
                continue;
            }
            let turns = node
                .rail_turns
                .as_ref()
                .ok_or(RuleError::UnresolvedRule("rail_turns"))?;
            let classified_turn = turns.contains(&[before, edge.to]) && !incoming_arc && !edge.arc;
            let arcs = used + u8::from(edge.arc) + u8::from(classified_turn);
            if arcs <= 1 {
                self.append(at, self.indices[&edge.to], arcs)?;
            }
        }
        self.steps[entry].after = self.steps.len();
        self.path.pop();
        Ok(())
    }
}

fn bit(node: u8) -> (usize, u128) {
    let index = usize::from(node);
    (index / BANK_WIDTH, 1 << (index % BANK_WIDTH))
}

fn contains(mask: &NodeMask, node: u8) -> bool {
    let (lane, bit) = bit(node);
    mask[lane] & bit != 0
}

fn insert(mask: &mut NodeMask, node: u8) {
    let (lane, bit) = bit(node);
    mask[lane] |= bit;
}

fn mask_of(nodes: impl Iterator<Item = u8>) -> NodeMask {
    let mut mask = [0; 4];
    for node in nodes {
        insert(&mut mask, node);
    }
    mask
}

fn drain(mask: NodeMask) -> impl Iterator<Item = u8> {
    mask.into_iter().enumerate().flat_map(|(lane, mut bits)| {
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let index = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            Some((lane * BANK_WIDTH + index) as u8)
        })
    })
}
