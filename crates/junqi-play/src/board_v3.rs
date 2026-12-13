use junqi_core::{Board, BoardNode, NodeKind, RailEdge, RuleError};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};

pub const BOARD_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VplaySeat {
    pub id: u8,
    pub key: String,
    pub name: String,
    pub color: String,
    pub team: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deployment {
    pub flag_slots: Vec<u8>,
    pub mine_slots: Vec<u8>,
    pub bomb_slots: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VplayNode {
    pub id: u16,
    pub x: i32,
    pub y: i32,
    pub kind: NodeKind,
    pub seat: Option<u8>,
    pub layout_slot: Option<u8>,
    pub landing: bool,
    pub roads: Vec<u16>,
    pub rails: Vec<RailEdge>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rail_through: Vec<[u16; 2]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VplayBoard {
    pub board_version: u32,
    pub seats: [VplaySeat; 4],
    pub deployment: Deployment,
    pub nodes: Vec<VplayNode>,
}

fn invalid(message: impl Into<String>) -> RuleError {
    RuleError::Invalid(message.into())
}

fn between(position: i32, a: i32, b: i32) -> bool {
    a.min(b) < position && position < a.max(b)
}

impl VplayBoard {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, RuleError> {
        let path = path.as_ref();
        let json = std::fs::read_to_string(path).map_err(|error| {
            invalid(format!("无法读取 V-Play 棋盘 {}：{error}", path.display()))
        })?;
        Self::from_json(&json)
            .map_err(|error| invalid(format!("V-Play 棋盘 {} 校验失败：{error}", path.display())))
    }

    pub fn from_json(json: &str) -> Result<Self, RuleError> {
        let board: Self =
            serde_json::from_str(json).map_err(|error| invalid(format!("棋盘 JSON：{error}")))?;
        board.validate()?;
        Ok(board)
    }

    pub fn seat_teams(&self) -> [u8; 4] {
        self.seats.each_ref().map(|seat| seat.team)
    }

    pub fn landing_nodes(&self) -> BTreeSet<u16> {
        self.nodes
            .iter()
            .filter(|node| node.landing)
            .map(|node| node.id)
            .collect()
    }

    fn as_core_board(&self) -> Board {
        Board {
            schema_version: 2,
            synthetic: false,
            nodes: self
                .nodes
                .iter()
                .map(|node| BoardNode {
                    id: node.id,
                    x: node.x,
                    y: node.y,
                    kind: node.kind,
                    seat: node.seat,
                    layout_slot: node.layout_slot,
                    roads: node.roads.clone(),
                    rails: node.rails.clone(),
                    rail_through: node.rail_through.clone(),
                    rail_turns: Some(Vec::new()),
                })
                .collect(),
        }
    }

    /// Compiles the validated graph to the core move generator's continuation table.
    pub fn runtime_board(&self) -> Board {
        let nodes: HashMap<_, _> = self.nodes.iter().map(|node| (node.id, node)).collect();
        let mut board = self.as_core_board();
        for node in &mut board.nodes {
            if nodes[&node.id].landing {
                let straight_neighbors: Vec<_> = node
                    .rails
                    .iter()
                    .filter(|edge| !edge.arc)
                    .filter_map(|edge| nodes.get(&edge.to).copied())
                    .collect();
                for a in &straight_neighbors {
                    for b in &straight_neighbors {
                        if (a.x == node.x && b.x == node.x && between(node.y, a.y, b.y))
                            || (a.y == node.y && b.y == node.y && between(node.x, a.x, b.x))
                        {
                            node.rail_through.push([a.id, b.id]);
                        }
                    }
                }
            }
            node.rail_through.sort_unstable();
            node.rail_through.dedup();
        }
        board
    }

    pub fn validate(&self) -> Result<(), RuleError> {
        if self.board_version != BOARD_VERSION {
            return Err(invalid(format!(
                "不支持的 board_version {}，需要 {BOARD_VERSION}",
                self.board_version
            )));
        }
        if self.nodes.len() != 145 || self.landing_nodes().len() != 129 {
            return Err(invalid("V-Play 棋盘需要 145 个节点和 129 个落点"));
        }
        self.as_core_board()
            .validate_for_play()
            .map_err(|error| invalid(error.to_string()))?;
        for node in self.nodes.iter().filter(|node| !node.landing) {
            if node.seat.is_some()
                || !node.roads.is_empty()
                || !matches!(node.rails.len(), 0 | 2)
                || node.rails.len() != node.rail_through.len()
            {
                return Err(invalid(format!("内部节点 {} 的路线或落点错误", node.id)));
            }
        }
        self.validate_center()?;
        self.validate_seats()?;
        self.validate_deployment()?;
        self.validate_rotation()
    }

    fn validate_center(&self) -> Result<(), RuleError> {
        let mut columns = BTreeSet::new();
        let mut rows = BTreeSet::new();
        let mut count = 0;
        for node in self
            .nodes
            .iter()
            .filter(|node| node.landing && node.seat.is_none())
        {
            columns.insert(i64::from(node.x));
            rows.insert(i64::from(node.y));
            count += 1;
        }
        let columns: Vec<_> = columns.into_iter().collect();
        let rows: Vec<_> = rows.into_iter().collect();
        // Coordinates are unique, so nine points here occupy the whole grid.
        let valid = match (columns.as_slice(), rows.as_slice()) {
            ([left, middle_x, right], [top, middle_y, bottom]) => {
                let spacing = middle_x - left;
                count == 9 && [right - middle_x, middle_y - top, bottom - middle_y] == [spacing; 3]
            }
            _ => false,
        };
        if !valid {
            return Err(invalid("中央落点必须构成等距的 3×3 九宫格"));
        }
        Ok(())
    }

    fn validate_seats(&self) -> Result<(), RuleError> {
        let mut keys = HashSet::new();
        for (id, seat) in self.seats.iter().enumerate() {
            if usize::from(seat.id) != id
                || seat.key.is_empty()
                || !keys.insert(&seat.key)
                || seat.name.trim().is_empty()
                || seat.color.len() != 7
                || !seat.color.starts_with('#')
                || !seat.color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
            {
                return Err(invalid(format!("座位 {id} 的编号、名称或颜色无效")));
            }
        }
        let teams = self.seat_teams();
        if teams.iter().filter(|&&team| team == 0).count() != 2
            || teams.iter().filter(|&&team| team == 1).count() != 2
        {
            return Err(invalid("座位配置需要两支队伍，每队两个座位"));
        }
        Ok(())
    }

    fn validate_deployment(&self) -> Result<(), RuleError> {
        for (label, slots) in [
            ("flag_slots", &self.deployment.flag_slots),
            ("mine_slots", &self.deployment.mine_slots),
            ("bomb_slots", &self.deployment.bomb_slots),
        ] {
            if slots.is_empty()
                || slots.iter().any(|&slot| slot >= 30)
                || slots.iter().collect::<HashSet<_>>().len() != slots.len()
            {
                return Err(invalid(format!("布阵位置 {label} 为空、越界或重复")));
            }
        }
        if self.nodes.iter().any(|node| {
            node.layout_slot
                .is_some_and(|slot| self.deployment.flag_slots.contains(&slot))
                && node.kind != NodeKind::Headquarters
        }) {
            return Err(invalid("军旗布阵位置必须是大本营"));
        }
        Ok(())
    }

    fn validate_rotation(&self) -> Result<(), RuleError> {
        let positions: HashMap<_, _> = self
            .nodes
            .iter()
            .map(|node| ((i64::from(node.x), i64::from(node.y)), node))
            .collect();
        let min_x = positions.keys().map(|&(x, _)| x).min().unwrap_or_default();
        let max_x = positions.keys().map(|&(x, _)| x).max().unwrap_or_default();
        let min_y = positions.keys().map(|&(_, y)| y).min().unwrap_or_default();
        let max_y = positions.keys().map(|&(_, y)| y).max().unwrap_or_default();
        if max_x - min_x != max_y - min_y {
            return Err(invalid("棋盘无法旋转 90°：横纵跨度不同"));
        }
        let rotated: HashMap<_, _> = self
            .nodes
            .iter()
            .map(|node| {
                let point = (
                    min_x + max_y - i64::from(node.y),
                    min_y + i64::from(node.x) - min_x,
                );
                let target = positions.get(&point).copied().ok_or_else(|| {
                    invalid(format!("节点 {} 缺少旋转 90° 后的对应位置", node.id))
                })?;
                Ok((node.id, target))
            })
            .collect::<Result<_, RuleError>>()?;
        for node in &self.nodes {
            let target = rotated[&node.id];
            let seat = node.seat.map(|seat| (seat + 3) % 4);
            let slot = node.layout_slot.map(|slot| {
                if matches!(node.seat, Some(0 | 2)) {
                    slot / 5 * 5 + (4 - slot % 5)
                } else {
                    slot
                }
            });
            if target.seat != seat
                || target.layout_slot != slot
                || target.kind != node.kind
                || target.landing != node.landing
                || target.roads.len() != node.roads.len()
                || node
                    .roads
                    .iter()
                    .any(|id| !target.roads.contains(&rotated[id].id))
                || target.rails.len() != node.rails.len()
                || node.rails.iter().any(|edge| {
                    !target
                        .rails
                        .iter()
                        .any(|rail| rail.to == rotated[&edge.to].id && rail.arc == edge.arc)
                })
                || target.rail_through.len() != node.rail_through.len()
                || node.rail_through.iter().any(|[a, b]| {
                    !target
                        .rail_through
                        .contains(&[rotated[a].id, rotated[b].id])
                })
            {
                return Err(invalid(format!(
                    "节点 {} 旋转 90° 后与节点 {} 的阵地、落点或线路不对称",
                    node.id, target.id
                )));
            }
        }
        Ok(())
    }
}
