use crate::{invalid, VplayBoard};
use junqi_core::{Board, Layout, RuleError, RulesConfig};
use junqi_sim::PlacedPiece;
use serde::{Deserialize, Serialize};

const FORMAT: &str = "junqi-vplay-opening";
const TEMPLATE_VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct OpeningTemplate {
    format: String,
    template_version: u32,
    board_version: u32,
    source_seat: u8,
    slots: Layout,
}

pub(crate) fn layout_from_pieces(
    board: &Board,
    seat: u8,
    pieces: &[PlacedPiece],
) -> Result<Layout, RuleError> {
    let mut layout = Layout { cells: [None; 30] };
    for piece in pieces.iter().filter(|piece| piece.seat == seat) {
        let node = board.node(piece.node).ok_or_else(|| invalid("未知节点"))?;
        if node.seat != Some(seat) {
            return Err(invalid("完整布阵要求各家棋子位于自己的布阵区"));
        }
        let slot = node.layout_slot.ok_or_else(|| invalid("缺少布阵槽位"))?;
        layout.cells[usize::from(slot)] = Some(piece.piece);
    }
    Ok(layout)
}

pub(crate) fn validate_layout(
    board_v3: Option<&VplayBoard>,
    rules: &RulesConfig,
    seat: u8,
    layout: &Layout,
) -> Result<(), RuleError> {
    let result = match board_v3 {
        Some(board) => layout.validate_with_deployment_slots(
            rules,
            &board.deployment.flag_slots,
            &board.deployment.mine_slots,
            &board.deployment.bomb_slots,
        ),
        None => layout.validate(),
    };
    result.map_err(|error| invalid(format!("座位{seat}：{error}")))
}

impl OpeningTemplate {
    pub(crate) fn export(
        board: &VplayBoard,
        rules: &RulesConfig,
        seat: u8,
        slots: Layout,
    ) -> Result<Self, RuleError> {
        validate_layout(Some(board), rules, seat, &slots)?;
        Ok(Self {
            format: FORMAT.into(),
            template_version: TEMPLATE_VERSION,
            board_version: board.board_version,
            source_seat: seat,
            slots,
        })
    }

    pub(crate) fn import(
        self,
        board: &VplayBoard,
        rules: &RulesConfig,
        seat: u8,
    ) -> Result<Vec<PlacedPiece>, RuleError> {
        if self.format != FORMAT || self.template_version != TEMPLATE_VERSION {
            return Err(invalid("不支持的布阵模板格式或版本"));
        }
        if self.board_version != board.board_version {
            return Err(invalid("布阵模板的棋盘版本与当前棋盘不匹配"));
        }
        if usize::from(self.source_seat) >= board.seats.len() {
            return Err(invalid("布阵模板中的来源座位无效"));
        }
        let mut layout = self.slots;
        validate_layout(Some(board), rules, self.source_seat, &layout)?;
        // East/North count physical slots in the opposite column order to West/South.
        if (self.source_seat < 2) != (seat < 2) {
            for row in layout.cells.as_chunks_mut::<5>().0 {
                row.reverse();
            }
        }
        validate_layout(Some(board), rules, seat, &layout)?;
        Ok(board
            .nodes
            .iter()
            .filter(|node| node.landing && node.seat == Some(seat))
            .filter_map(|node| {
                Some(PlacedPiece {
                    node: node.id,
                    seat,
                    piece: layout.cells[usize::from(node.layout_slot?)]?,
                })
            })
            .collect())
    }
}
