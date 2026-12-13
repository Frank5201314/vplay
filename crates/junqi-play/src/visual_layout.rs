//! Independent display inventory. Pending node/edge rulings never enable play.
use junqi_core::{Board, NodeKind, RailEdge, RuleError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayPosition {
    pub node_id: u16,
    pub x: i32,
    pub y: i32,
    pub region: String,
    pub kind: String,
    pub allows_landing: bool,
    pub orientation: i16,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalNode {
    pub node_id: u16,
    pub proposed_role: String,
    pub allows_landing: Option<bool>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RearRailCorrection {
    pub authorization: String,
    pub road_only_edges: Vec<[u16; 2]>,
    pub promoted_road_edges: Vec<[u16; 2]>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VisualLayout {
    pub schema_version: u32,
    pub ruling_status: String,
    pub source_fingerprint_fnv64: String,
    pub reference_image_sha256: String,
    pub width: i32,
    pub height: i32,
    pub positions: Vec<DisplayPosition>,
    pub internal_nodes: Vec<InternalNode>,
    pub proposed_disabled_rail_edges: Vec<[u16; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rear_rail_correction: Option<RearRailCorrection>,
}
fn invalid(s: &str) -> RuleError {
    RuleError::Invalid(s.into())
}
impl VisualLayout {
    pub fn landing_nodes(&self) -> BTreeSet<u16> {
        self.positions
            .iter()
            .filter(|p| p.allows_landing)
            .map(|p| p.node_id)
            .collect()
    }
    /// User-approved V-Play-only restriction. Never edits the supplied source board.
    pub fn runtime_board(&self, source: &Board) -> Result<Board, RuleError> {
        self.validate_for_play(source)?;
        let landing = self.landing_nodes();
        let mut disabled: BTreeSet<_> = self
            .proposed_disabled_rail_edges
            .iter()
            .map(|&[a, b]| (a.min(b), a.max(b)))
            .collect();
        let mut promoted = BTreeSet::new();
        if let Some(rear) = &self.rear_rail_correction {
            disabled.extend(
                rear.road_only_edges
                    .iter()
                    .map(|&[a, b]| (a.min(b), a.max(b))),
            );
            promoted.extend(
                rear.promoted_road_edges
                    .iter()
                    .map(|&[a, b]| (a.min(b), a.max(b))),
            );
        }
        let mut board = source.clone();
        for node in &mut board.nodes {
            node.roads
                .retain(|to| landing.contains(&node.id) && landing.contains(to));
            node.rails
                .retain(|e| !disabled.contains(&(node.id.min(e.to), node.id.max(e.to))));
            for &(a, b) in &promoted {
                let to = if node.id == a {
                    Some(b)
                } else if node.id == b {
                    Some(a)
                } else {
                    None
                };
                if let Some(to) = to {
                    node.rails.push(RailEdge { to, arc: false });
                }
            }
            node.rails.sort_by_key(|e| e.to);
            let neighbors: BTreeSet<_> = node.rails.iter().map(|e| e.to).collect();
            node.rail_through
                .retain(|[a, b]| neighbors.contains(a) && neighbors.contains(b));
            if let Some(turns) = &mut node.rail_turns {
                turns.retain(|[a, b]| neighbors.contains(a) && neighbors.contains(b));
            }
            // Only straight continuations involving an approved new rail are added.
            // A geometric right angle never authorizes an ordinary piece to turn.
            for &before in &neighbors {
                for &after in &neighbors {
                    if before == after
                        || (!promoted.contains(&(node.id.min(before), node.id.max(before)))
                            && !promoted.contains(&(node.id.min(after), node.id.max(after))))
                    {
                        continue;
                    }
                    let a = source
                        .node(before)
                        .ok_or_else(|| invalid("新增铁路端点缺失"))?;
                    let b = source
                        .node(after)
                        .ok_or_else(|| invalid("新增铁路端点缺失"))?;
                    if (a.x == node.x && b.x == node.x) || (a.y == node.y && b.y == node.y) {
                        node.rail_through.push([before, after]);
                    }
                }
            }
            node.rail_through.sort();
            node.rail_through.dedup();
        }
        board
            .validate_for_play()
            .map_err(|e| RuleError::Invalid(e.to_string()))?;
        for internal in &self.internal_nodes {
            let n = board
                .node(internal.node_id)
                .ok_or_else(|| invalid("内部节点缺失"))?;
            let expected = if internal.proposed_role == "rail_path_support_candidate" {
                2
            } else {
                0
            };
            if n.rails.len() != expected || !n.roads.is_empty() {
                return Err(invalid("路径节点存在未解释分支或旧公路扩展仍可通行"));
            }
        }
        Ok(board)
    }
    pub fn from_json(json: &str) -> Result<Self, RuleError> {
        serde_json::from_str(json).map_err(|e| RuleError::Invalid(format!("显示配置JSON：{e}")))
    }
    /// Reproducible consistency checksum, not a cryptographic authenticity claim.
    pub fn fingerprint(board: &Board) -> Result<String, RuleError> {
        let value = serde_json::to_value(board).map_err(|_| invalid("棋盘序列化失败"))?;
        let mut h = 0xcbf29ce484222325u64;
        for b in serde_json::to_vec(&value).map_err(|_| invalid("棋盘序列化失败"))? {
            h = (h ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        Ok(format!("{h:016x}"))
    }
    pub fn validate_inventory(&self, board: &Board) -> Result<(), RuleError> {
        if self.schema_version != 1
            || self.width <= 0
            || self.height <= 0
            || self.positions.len() != 129
            || self.internal_nodes.len() != 16
        {
            return Err(invalid("显示配置版本、尺寸或129/16分类数量错误"));
        }
        if Self::fingerprint(board)? != self.source_fingerprint_fnv64 {
            return Err(invalid("显示配置与原棋盘不一致"));
        }
        let landing = self.landing_nodes();
        self.validate_positions(board, &landing)?;
        let mut ids = landing.clone();
        for n in &self.internal_nodes {
            if board.node(n.node_id).is_none() || !ids.insert(n.node_id) {
                return Err(invalid("内部节点重复或未追踪"));
            }
            if !matches!(
                n.proposed_role.as_str(),
                "rail_path_support_candidate" | "unexplained_road_only_node"
            ) {
                return Err(invalid("内部节点用途未分类"));
            }
        }
        if ids != board.nodes.iter().map(|n| n.id).collect() {
            return Err(invalid("并非全部145节点都有唯一分类"));
        }
        let mut disabled = BTreeSet::new();
        for &[a, b] in &self.proposed_disabled_rail_edges {
            if !disabled.insert((a.min(b), a.max(b)))
                || !board
                    .node(a)
                    .is_some_and(|n| n.rails.iter().any(|e| e.to == b && !e.arc))
            {
                return Err(invalid("停用铁路提案重复或引用未知/弧线边"));
            }
        }
        if let Some(rear) = &self.rear_rail_correction {
            if rear.authorization != "explicit_user_approval_Q59"
                || rear.road_only_edges.len() != 8
                || rear.promoted_road_edges.len() != 16
            {
                return Err(invalid("后方铁路补充配置缺少明确批准或24段清单不完整"));
            }
            let mut seen = BTreeSet::new();
            for (edges, was_rail) in [
                (&rear.road_only_edges, true),
                (&rear.promoted_road_edges, false),
            ] {
                for &[a, b] in edges {
                    let n = board.node(a).ok_or_else(|| invalid("后方连接端点缺失"))?;
                    if a == b
                        || !landing.contains(&a)
                        || !landing.contains(&b)
                        || !seen.insert((a.min(b), a.max(b)))
                        || !n.roads.contains(&b)
                        || n.rails.iter().any(|e| e.to == b) != was_rail
                        || n.rails.iter().any(|e| e.to == b && e.arc)
                        || disabled.contains(&(a.min(b), a.max(b)))
                    {
                        return Err(invalid(
                            "后方补充连接不是既有公路、铁路属性错误、重复或与已停用边冲突",
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn validate_positions(
        &self,
        board: &Board,
        landing: &BTreeSet<u16>,
    ) -> Result<(), RuleError> {
        if self.schema_version != 1 || self.width <= 0 || self.height <= 0 {
            return Err(invalid("显示配置版本或尺寸错误"));
        }
        let mut ids = BTreeSet::new();
        let mut points = BTreeSet::new();
        let mut counts = [0; 5];
        for p in &self.positions {
            let n = board
                .node(p.node_id)
                .ok_or_else(|| invalid("显示映射引用未知节点"))?;
            if !ids.insert(p.node_id) || !points.insert((p.x, p.y)) {
                return Err(invalid("显示节点重复或坐标重叠"));
            }
            if p.x < 24
                || p.x > self.width - 24
                || p.y < 24
                || p.y > self.height - 24
                || !p.allows_landing
            {
                return Err(invalid("可见棋位越界或落子资格不明确"));
            }
            let (index, seat, angle) = match p.region.as_str() {
                "top" => (0, Some(1), 0),
                "right" => (1, Some(0), -90),
                "bottom" => (2, Some(3), 0),
                "left" => (3, Some(2), 90),
                "center" => (4, None, 0),
                _ => return Err(invalid("未知阵地")),
            };
            counts[index] += 1;
            if n.seat != seat || p.orientation != angle {
                return Err(invalid("阵地所属或显示方向错误"));
            }
            let kind = if seat.is_none() {
                "rail_junction"
            } else {
                match n.kind {
                    NodeKind::Station => "station",
                    NodeKind::Camp => "camp",
                    NodeKind::Headquarters => "headquarters",
                }
            };
            if p.kind != kind {
                return Err(invalid("棋位角色与源数据不符"));
            }
        }
        if counts != [30, 30, 30, 30, 9] || &ids != landing {
            return Err(invalid("四家阵地与中央九宫映射不完整"));
        }
        for (i, a) in self.positions.iter().enumerate() {
            for b in &self.positions[i + 1..] {
                let (aw, ah) = if a.orientation == 0 {
                    (48, 32)
                } else {
                    (32, 48)
                };
                let (bw, bh) = if b.orientation == 0 {
                    (48, 32)
                } else {
                    (32, 48)
                };
                if 2 * (a.x - b.x).abs() < aw + bw && 2 * (a.y - b.y).abs() < ah + bh {
                    return Err(invalid("棋子牌块显示区域重叠"));
                }
            }
        }
        Ok(())
    }
    pub fn validate_for_play(&self, board: &Board) -> Result<(), RuleError> {
        self.validate_inventory(board)?;
        if self.ruling_status != "approved_vplay_only"
            || self
                .internal_nodes
                .iter()
                .any(|n| n.allows_landing != Some(false))
        {
            return Err(RuleError::UnresolvedRule(
                "vplay_129_mapping_and_rail_policy",
            ));
        }
        Ok(())
    }
}
