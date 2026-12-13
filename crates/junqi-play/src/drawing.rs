//! Project source edge chains into visible geometry; never creates traversable edges.
use crate::VisualLayout;
use junqi_core::{Board, RuleError};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
#[derive(Debug, Clone, Serialize)]
pub struct DrawingEdge {
    pub from: u16,
    pub to: u16,
    pub source_edges: Vec<[u16; 2]>,
    pub arc: bool,
    pub control_point: Option<[i32; 2]>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Drawing {
    pub roads: Vec<DrawingEdge>,
    pub rails: Vec<DrawingEdge>,
}
fn invalid(s: &str) -> RuleError {
    RuleError::Invalid(s.into())
}
fn pair(a: u16, b: u16) -> (u16, u16) {
    (a.min(b), a.max(b))
}
impl Drawing {
    pub fn build(source: &Board, layout: &VisualLayout) -> Result<Self, RuleError> {
        let board = layout.runtime_board(source)?;
        Self::from_runtime(&board, layout, &layout.landing_nodes())
    }

    pub(crate) fn from_runtime(
        board: &Board,
        layout: &VisualLayout,
        landing: &BTreeSet<u16>,
    ) -> Result<Self, RuleError> {
        let positions: BTreeMap<_, _> = layout.positions.iter().map(|p| (p.node_id, p)).collect();
        let mut roads = Vec::new();
        let mut rails = Vec::new();
        let mut seen = BTreeSet::new();
        for n in &board.nodes {
            for &to in &n.roads {
                if n.id < to {
                    roads.push(DrawingEdge {
                        from: n.id,
                        to,
                        source_edges: vec![[n.id, to]],
                        arc: false,
                        control_point: None,
                    });
                }
            }
        }
        for &from in landing {
            let n = board.node(from).ok_or_else(|| invalid("缺少显示端点"))?;
            for first in &n.rails {
                if seen.contains(&pair(from, first.to)) {
                    continue;
                }
                let mut chain = vec![[from, first.to]];
                let mut prev = from;
                let mut current = first.to;
                let mut arc = first.arc;
                seen.insert(pair(prev, current));
                while !landing.contains(&current) {
                    let node = board.node(current).ok_or_else(|| invalid("路径点缺失"))?;
                    if node.rails.len() != 2 {
                        return Err(invalid("不可落子的铁路点不是二度路径点"));
                    }
                    let next = node
                        .rails
                        .iter()
                        .find(|e| e.to != prev)
                        .ok_or_else(|| invalid("铁路路径中断"))?;
                    if !seen.insert(pair(current, next.to)) {
                        return Err(invalid("铁路细分路径重复或成环"));
                    }
                    arc |= next.arc;
                    chain.push([current, next.to]);
                    prev = current;
                    current = next.to;
                }
                let control = if arc {
                    if chain.len() != 1 {
                        return Err(invalid("弧线链存在未解释的中间点"));
                    }
                    let outer = n
                        .rail_through
                        .iter()
                        .find_map(|[a, b]| {
                            if *a == current {
                                Some(*b)
                            } else if *b == current {
                                Some(*a)
                            } else {
                                None
                            }
                        })
                        .ok_or_else(|| invalid("弧线缺少已给定续行依据"))?;
                    let a = positions[&from];
                    let b = positions[&current];
                    let o = positions
                        .get(&outer)
                        .ok_or_else(|| invalid("弧线外侧端口没有显示映射"))?;
                    Some(if o.x == a.x { [a.x, b.y] } else { [b.x, a.y] })
                } else {
                    None
                };
                rails.push(DrawingEdge {
                    from,
                    to: current,
                    source_edges: chain,
                    arc,
                    control_point: control,
                });
            }
        }
        let expected: BTreeSet<_> = board
            .nodes
            .iter()
            .flat_map(|n| n.rails.iter().map(|e| pair(n.id, e.to)))
            .collect();
        if seen != expected {
            return Err(invalid("部分运行铁路未映射，拒绝丢失或隐藏连接"));
        }
        Ok(Self { roads, rails })
    }
}
