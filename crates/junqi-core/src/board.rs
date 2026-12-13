use crate::ValidationError;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Station,
    Camp,
    Headquarters,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RailEdge {
    pub to: u16,
    pub arc: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoardNode {
    pub id: u16,
    pub x: i32,
    pub y: i32,
    pub kind: NodeKind,
    pub seat: Option<u8>,
    #[serde(default)]
    pub roads: Vec<u16>,
    #[serde(default)]
    pub rails: Vec<RailEdge>,
    #[serde(default)]
    pub layout_slot: Option<u8>,
    #[serde(default)]
    pub rail_through: Vec<[u16; 2]>,
    /// None = legacy unknown classification; Some(empty) = no turns at this node.
    #[serde(default)]
    pub rail_turns: Option<Vec<[u16; 2]>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Board {
    pub schema_version: u32,
    pub synthetic: bool,
    pub nodes: Vec<BoardNode>,
}

impl Board {
    pub fn from_json(json: &str) -> Result<Self, ValidationError> {
        let board: Self =
            serde_json::from_str(json).map_err(|e| ValidationError(format!("board JSON: {e}")))?;
        board.validate()?;
        Ok(board)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, ValidationError> {
        Self::load_with_options(path, false)
    }

    pub fn load_with_options(
        path: impl AsRef<Path>,
        allow_synthetic: bool,
    ) -> Result<Self, ValidationError> {
        let path = path.as_ref();
        let data = std::fs::read_to_string(path).map_err(|e| {
            ValidationError(format!(
                "cannot load board {}: {e}; supply board data, no default topology is generated",
                path.display()
            ))
        })?;
        let board = Self::from_json(&data)
            .map_err(|e| ValidationError(format!("{}: {e}", path.display())))?;
        if board.synthetic && !allow_synthetic {
            return Err(ValidationError(
                "synthetic board requires explicit --allow-synthetic".into(),
            ));
        }
        Ok(board)
    }

    pub fn load_default() -> Result<Self, ValidationError> {
        Self::load("data/board.json")
    }

    /// Compatibility alias for standard validation.
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.validate_standard()
    }

    pub fn validate_structure(&self) -> Result<(), ValidationError> {
        let fail = |message: String| Err(ValidationError(message));
        if !matches!(self.schema_version, 1 | 2) {
            return fail(format!(
                "unsupported board schema_version {}",
                self.schema_version
            ));
        }
        let mut nodes = HashMap::new();
        let mut coordinates = HashSet::new();

        for node in &self.nodes {
            if nodes.insert(node.id, node).is_some() {
                return fail(format!("duplicate node id {}", node.id));
            }
            if !coordinates.insert((node.x, node.y)) {
                return fail(format!("duplicate coordinates at node {}", node.id));
            }
            if node.seat.is_some_and(|seat| seat >= 4) {
                return fail(format!("invalid seat at node {}", node.id));
            }
            if node.layout_slot.is_some_and(|slot| slot >= 30)
                || (node.seat.is_none() && node.layout_slot.is_some())
            {
                return fail(format!("invalid layout_slot at node {}", node.id));
            }
        }
        for node in &self.nodes {
            let mut seen = HashSet::new();
            for to in &node.roads {
                if *to == node.id || !seen.insert(*to) {
                    return fail(format!("duplicate/self road {} -> {to}", node.id));
                }
                let Some(other) = nodes.get(to) else {
                    return fail(format!("road {} -> {to}: unknown node", node.id));
                };
                if !other.roads.contains(&node.id) {
                    return fail(format!("asymmetric road {} -> {to}", node.id));
                }
            }
            seen.clear();
            for edge in &node.rails {
                if edge.to == node.id || !seen.insert(edge.to) {
                    return fail(format!("duplicate/self rail {} -> {}", node.id, edge.to));
                }
                let Some(other) = nodes.get(&edge.to) else {
                    return fail(format!("rail {} -> {}: unknown node", node.id, edge.to));
                };
                if !other
                    .rails
                    .iter()
                    .any(|back| back.to == node.id && back.arc == edge.arc)
                {
                    return fail(format!("asymmetric rail/arc {} -> {}", node.id, edge.to));
                }
            }
            let mut through = HashSet::new();
            for pair in &node.rail_through {
                if pair[0] == pair[1]
                    || !through.insert(*pair)
                    || !node.rails.iter().any(|e| e.to == pair[0])
                    || !node.rails.iter().any(|e| e.to == pair[1])
                {
                    return fail(format!(
                        "invalid/duplicate rail_through at node {}: {pair:?}",
                        node.id
                    ));
                }
            }
            if let Some(turns) = &node.rail_turns {
                let mut unique = HashSet::new();
                for pair in turns {
                    if !unique.insert(*pair) || !node.rail_through.contains(pair) {
                        return fail(format!("invalid/duplicate rail_turns at node {}", node.id));
                    }
                }
            }
        }
        Ok(())
    }

    pub fn validate_standard(&self) -> Result<(), ValidationError> {
        self.validate_structure()?;
        let expected_unowned = match self.nodes.len() {
            129 => 9,
            145 if self.schema_version == 2 => 25,
            _ => {
                return Err(ValidationError(format!(
                    "board needs 129 legacy nodes or 145 reported v2 nodes, got {}",
                    self.nodes.len()
                )))
            }
        };
        let mut counts = [[0; 3]; 4];
        let mut center = 0;
        for node in &self.nodes {
            if let Some(seat) = node.seat {
                let kind = match node.kind {
                    NodeKind::Station => 0,
                    NodeKind::Camp => 1,
                    NodeKind::Headquarters => 2,
                };
                counts[seat as usize][kind] += 1;
            } else {
                center += 1;
                if node.kind != NodeKind::Station {
                    return Err(ValidationError("center must contain stations".into()));
                }
            }
        }
        for (seat, count) in counts.iter().enumerate() {
            if *count != [23, 5, 2] {
                return Err(ValidationError(format!("seat {seat} needs 30 nodes (23 stations, 5 camps, 2 headquarters), got {count:?}")));
            }
        }
        if center != expected_unowned {
            return Err(ValidationError(format!(
                "need {expected_unowned} unowned center/ring nodes"
            )));
        }
        Ok(())
    }

    pub fn validate_for_play(&self) -> Result<(), ValidationError> {
        self.validate_standard()?;
        let mut slots = [[false; 30]; 4];
        for node in &self.nodes {
            if let Some(seat) = node.seat {
                let slot = node
                    .layout_slot
                    .ok_or_else(|| ValidationError(format!("node {} lacks layout_slot", node.id)))?
                    as usize;
                if std::mem::replace(&mut slots[seat as usize][slot], true) {
                    return Err(ValidationError(format!(
                        "duplicate slot {slot} for seat {seat}"
                    )));
                }
                let kind = if crate::CAMP_INDICES.contains(&slot) {
                    NodeKind::Camp
                } else if crate::HEADQUARTERS_INDICES.contains(&slot) {
                    NodeKind::Headquarters
                } else {
                    NodeKind::Station
                };
                if kind != node.kind {
                    return Err(ValidationError(format!("slot {slot} has incorrect type")));
                }
            }
        }
        if slots.iter().flatten().any(|&set| !set) {
            return Err(ValidationError(
                "layout slots must cover 0..29 once per seat".into(),
            ));
        }
        Ok(())
    }

    pub fn node(&self, id: u16) -> Option<&BoardNode> {
        self.nodes
            .binary_search_by_key(&id, |n| n.id)
            .ok()
            .map(|i| &self.nodes[i])
            .or_else(|| self.nodes.iter().find(|n| n.id == id))
    }
}
