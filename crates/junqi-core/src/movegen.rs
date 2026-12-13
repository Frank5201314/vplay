use crate::{Board, BoardNode, NodeKind, RailBlockers, RuleError, RulesConfig};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoverClass {
    Immobile,
    Engineer,
    Ordinary,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Occupant {
    pub seat: u8,
    pub class: MoverClass,
    pub defeated: bool,
}
pub trait Occupancy {
    fn at(&self, node: u16) -> Option<Occupant>;
}
impl Occupancy for BTreeMap<u16, Occupant> {
    fn at(&self, node: u16) -> Option<Occupant> {
        self.get(&node).copied()
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveKind {
    Road,
    Rail,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Move {
    pub from: u16,
    pub to: u16,
    pub kind: MoveKind,
}

/// One path actually admitted by the same traversal used by `generate_moves`.
/// Intermediate rail nodes are retained, including nodes used only for routing.
/// A path is a legal witness, not a claim that it is the only possible route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifiedMove {
    pub action: Move,
    pub path: Vec<u16>,
}

/// A reusable node lookup for move generation on the same immutable board.
pub struct MoveGenerator<'a> {
    board: &'a Board,
    sparse_nodes: Option<HashMap<u16, &'a BoardNode>>,
}

impl<'a> MoveGenerator<'a> {
    pub fn new(board: &'a Board) -> Self {
        let dense = board
            .nodes
            .iter()
            .enumerate()
            .all(|(index, node)| index == usize::from(node.id));
        Self {
            board,
            sparse_nodes: (!dense).then(|| board.nodes.iter().map(|n| (n.id, n)).collect()),
        }
    }

    pub fn node(&self, id: u16) -> Option<&'a BoardNode> {
        match &self.sparse_nodes {
            Some(nodes) => nodes.get(&id).copied(),
            None => self.board.nodes.get(usize::from(id)),
        }
    }

    pub fn generate_moves(
        &self,
        rules: &RulesConfig,
        occupancy: &impl Occupancy,
        seat: u8,
    ) -> Result<Vec<Move>, RuleError> {
        let mut moves = BTreeSet::new();
        visit_moves(self, rules, occupancy, seat, false, |action, _| {
            moves.insert(action);
        })?;
        Ok(moves.into_iter().collect())
    }

    pub fn generate_moves_with_paths(
        &self,
        rules: &RulesConfig,
        occupancy: &impl Occupancy,
        seat: u8,
    ) -> Result<Vec<VerifiedMove>, RuleError> {
        let mut moves = BTreeMap::new();
        visit_moves(self, rules, occupancy, seat, true, |action, path| {
            moves.entry(action).or_insert_with(|| path.to_vec());
        })?;
        Ok(moves
            .into_iter()
            .map(|(action, path)| VerifiedMove { action, path })
            .collect())
    }
}

fn can_land(
    r: &RulesConfig,
    seat: u8,
    kind: NodeKind,
    target: Option<Occupant>,
) -> Result<bool, RuleError> {
    let Some(target) = target else {
        return Ok(true);
    };
    if target.seat >= 4 {
        return Err(RuleError::Invalid("invalid occupant seat".into()));
    }
    if target.defeated
        && !r
            .defeated_pieces_capturable
            .ok_or(RuleError::UnresolvedRule("defeated_pieces_capturable"))?
    {
        return Ok(false);
    }
    if target.seat == seat {
        return Ok(false);
    }
    if r.seat_teams[target.seat as usize] == r.seat_teams[seat as usize] {
        return Ok(r.allow_allied_capture);
    }
    Ok(kind != NodeKind::Camp)
}

/// Uses only movement classes, owner seats, occupancy and explicit adjacency.
/// Coordinates and concrete piece identities are never consulted. Explicit arc
/// edges count once; legacy virtual-arc through pairs are not counted twice.
pub fn generate_moves(
    board: &Board,
    rules: &RulesConfig,
    occupancy: &impl Occupancy,
    seat: u8,
) -> Result<Vec<Move>, RuleError> {
    MoveGenerator::new(board).generate_moves(rules, occupancy, seat)
}

/// Returns the legacy action set plus a verified path for every action.
/// Actions are sorted by `Move`; for multiple legal paths the first breadth-first
/// route in the supplied adjacency order is retained. Repeated inputs therefore
/// produce identical paths. The legacy API does not allocate path vectors.
pub fn generate_moves_with_paths(
    board: &Board,
    rules: &RulesConfig,
    occupancy: &impl Occupancy,
    seat: u8,
) -> Result<Vec<VerifiedMove>, RuleError> {
    MoveGenerator::new(board).generate_moves_with_paths(rules, occupancy, seat)
}

fn visit_moves(
    graph: &MoveGenerator<'_>,
    rules: &RulesConfig,
    occupancy: &impl Occupancy,
    seat: u8,
    capture_paths: bool,
    mut emit: impl FnMut(Move, &[u16]),
) -> Result<(), RuleError> {
    if seat >= 4 {
        return Err(RuleError::Invalid("seat must be 0..3".into()));
    }
    if rules.rail_blockers != RailBlockers::AnyPiece {
        return Err(RuleError::Unsupported("rail_blockers"));
    }
    if !rules.rail_capture_only_at_destination {
        return Err(RuleError::Unsupported("rail_capture_only_at_destination"));
    }
    for source in &graph.board.nodes {
        let Some(piece) = occupancy.at(source.id) else {
            continue;
        };
        if piece.seat != seat
            || piece.defeated
            || piece.class == MoverClass::Immobile
            || source.kind == NodeKind::Headquarters
        {
            continue;
        }
        for &to in &source.roads {
            let target = graph
                .node(to)
                .ok_or_else(|| RuleError::Invalid(format!("unknown road node {to}")))?;
            if to != source.id && can_land(rules, seat, target.kind, occupancy.at(to))? {
                emit(
                    Move {
                        from: source.id,
                        to,
                        kind: MoveKind::Road,
                    },
                    &[source.id, to],
                );
            }
        }
        let mut queue = VecDeque::new();
        for edge in &source.rails {
            let count = if piece.class == MoverClass::Engineer {
                Some(0)
            } else {
                advance_arcs(rules, 0, u8::from(edge.arc))?
            };
            if let Some(count) = count {
                queue.push_back((
                    source.id,
                    edge.to,
                    count,
                    capture_paths.then(|| vec![source.id, edge.to]),
                ));
            }
        }
        let mut visited = BTreeSet::new();
        while let Some((prev, current, turn_count, path)) = queue.pop_front() {
            let key = if piece.class == MoverClass::Engineer {
                (current, current, 0)
            } else {
                (prev, current, turn_count)
            };
            if !visited.insert(key) || current == source.id {
                continue;
            }
            let node = graph
                .node(current)
                .ok_or_else(|| RuleError::Invalid(format!("unknown rail node {current}")))?;
            let target = occupancy.at(current);
            if can_land(rules, seat, node.kind, target)? {
                emit(
                    Move {
                        from: source.id,
                        to: current,
                        kind: MoveKind::Rail,
                    },
                    path.as_deref().unwrap_or(&[]),
                );
            }
            if let Some(target) = target {
                if !target.defeated
                    || !rules
                        .defeated_pieces_passable
                        .ok_or(RuleError::UnresolvedRule("defeated_pieces_passable"))?
                {
                    continue;
                }
            }
            for edge in &node.rails {
                if edge.to == prev {
                    continue;
                }
                if piece.class == MoverClass::Engineer
                    || node.rail_through.contains(&[prev, edge.to])
                {
                    let mut cost = u8::from(edge.arc);
                    if piece.class == MoverClass::Ordinary
                        && (!rules.allow_multiple_arcs || !rules.arc_continues_straight)
                    {
                        let turns = node
                            .rail_turns
                            .as_ref()
                            .ok_or(RuleError::UnresolvedRule("rail_turns"))?;
                        let is_turn = turns.contains(&[prev, edge.to]);
                        let incoming_arc = node.rails.iter().any(|e| e.to == prev && e.arc);
                        cost += u8::from(is_turn && !incoming_arc && !edge.arc);
                    }
                    let count = if piece.class == MoverClass::Engineer {
                        Some(0)
                    } else {
                        advance_arcs(rules, turn_count, cost)?
                    };
                    if let Some(count) = count {
                        let next_path = path.as_ref().map(|path| {
                            let mut next = path.clone();
                            next.push(edge.to);
                            next
                        });
                        queue.push_back((current, edge.to, count, next_path));
                    }
                }
            }
        }
    }
    Ok(())
}

fn advance_arcs(rules: &RulesConfig, used: u8, cost: u8) -> Result<Option<u8>, RuleError> {
    if cost > 0 && !rules.arc_continues_straight {
        return Err(RuleError::Unsupported("arc_continues_straight"));
    }
    if rules.allow_multiple_arcs {
        Ok(Some(0))
    } else {
        Ok((used + cost <= 1).then_some(used + cost))
    }
}
