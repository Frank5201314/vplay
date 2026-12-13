use crate::{parse_jgs, JgsError};
use junqi_core::{
    movegen::{MoveGenerator, MoverClass, Occupancy, Occupant},
    resolve_battle, BattleResult, Board, Piece, RulesConfig,
};
use std::collections::{BTreeMap, BTreeSet};

const RECORD_START: usize = 0x19c;
const RECORD_SIZE: usize = 10;
const TRAILER_SIZE: usize = 8;
const MOVE_TAG: u8 = 0x5f;
const SYSTEM_TAG: u8 = 0xf5;
// Observed file seat to runtime board seat, from the captured board and move
// continuity. The mapping is its own inverse.
const BOARD_SEAT: [u8; 4] = [0, 3, 2, 1];
const REVERSED_COLUMNS: [bool; 4] = [true, true, false, false];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JgsPlacement {
    pub node: u16,
    pub seat: u8,
    pub piece: Piece,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JgsMove {
    pub seat: u8,
    pub from: u16,
    pub to: u16,
    pub battle: Option<BattleResult>,
    /// The observed path is reachable by an engineer only, given this occupancy.
    pub engineer_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JgsSystemRecord {
    /// Number of validated moves preceding this record.
    pub after_move: usize,
    /// Zero-based index in the JGS record area, including system records.
    pub record_index: usize,
    pub code: u8,
    pub payload: [u8; 8],
    pub removed_seat: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct JgsReplay {
    pub initial: Vec<JgsPlacement>,
    pub moves: Vec<JgsMove>,
    pub system_records: Vec<JgsSystemRecord>,
    pub total_moves: usize,
    pub total_records: usize,
    /// When present, only the preceding, verified records are available.
    pub stop_reason: Option<String>,
}

struct ReplayPosition(BTreeMap<u16, JgsPlacement>);

impl Occupancy for ReplayPosition {
    fn at(&self, node: u16) -> Option<Occupant> {
        self.0.get(&node).map(|placed| Occupant {
            seat: placed.seat,
            class: match placed.piece {
                Piece::Flag | Piece::Mine => MoverClass::Immobile,
                Piece::Engineer => MoverClass::Engineer,
                _ => MoverClass::Ordinary,
            },
            defeated: false,
        })
    }
}

struct OrdinarySource<'a> {
    position: &'a ReplayPosition,
    source: u16,
}

impl Occupancy for OrdinarySource<'_> {
    fn at(&self, node: u16) -> Option<Occupant> {
        self.position.at(node).map(|mut occupant| {
            if node == self.source {
                occupant.class = MoverClass::Ordinary;
            }
            occupant
        })
    }
}

impl ReplayPosition {
    fn apply_move(
        &mut self,
        generator: &MoveGenerator<'_>,
        rules: &RulesConfig,
        from: u16,
        to: u16,
        battle: Option<BattleResult>,
    ) -> Result<JgsMove, String> {
        let attacker = self.0.get(&from).copied().ok_or("起点没有棋子")?;
        let expected = self
            .0
            .get(&to)
            .map(|defender| resolve_battle(attacker.piece, defender.piece, rules));
        if expected != battle {
            return Err("战果与棋盘上的棋子不一致".to_owned());
        }
        let legal = generator
            .generate_moves(rules, self, attacker.seat)
            .map_err(|error| error.to_string())?;
        if !legal
            .iter()
            .any(|action| (action.from, action.to) == (from, to))
        {
            return Err("走法与棋盘线路或占位不一致".to_owned());
        }
        let engineer_only = attacker.piece == Piece::Engineer
            && !generator
                .generate_moves(
                    rules,
                    &OrdinarySource {
                        position: self,
                        source: from,
                    },
                    attacker.seat,
                )
                .map_err(|error| error.to_string())?
                .iter()
                .any(|action| (action.from, action.to) == (from, to));

        self.0.remove(&from);
        match battle {
            None | Some(BattleResult::AttackerWins) => {
                self.0.insert(
                    to,
                    JgsPlacement {
                        node: to,
                        ..attacker
                    },
                );
            }
            Some(BattleResult::DefenderWins) => {}
            Some(BattleResult::BothDie) => {
                self.0.remove(&to);
            }
        }
        Ok(JgsMove {
            seat: attacker.seat,
            from,
            to,
            battle,
            engineer_only,
        })
    }
}

fn decode_system_record(
    record: &[u8; RECORD_SIZE],
    record_index: usize,
    after_move: usize,
    is_last: bool,
    defeated: &mut [bool; 4],
) -> Result<JgsSystemRecord, String> {
    let code = record[1];
    let mut removed_seat = None;
    match code {
        // These records contain participation/status metadata. Preserve the
        // payload and use only occupancy transitions verified by replay.
        0x02..=0x04 => {
            let seat = *BOARD_SEAT
                .get(usize::from(record[2]))
                .ok_or("系统记录引用了无效座位")?;
            match code {
                0x02 => {}
                0x03 if !defeated[usize::from(seat)] => {
                    defeated[usize::from(seat)] = true;
                    removed_seat = Some(seat);
                }
                0x04 if defeated[usize::from(seat)] => {}
                _ => return Err("系统记录的座位状态前后不一致".to_owned()),
            }
        }
        0x05 if is_last => {}
        0x05 => return Err("终局记录后还有其他棋步或系统记录".to_owned()),
        _ => return Err(format!("未识别的系统记录 0xf5{code:02x}")),
    }
    Ok(JgsSystemRecord {
        after_move,
        record_index,
        code,
        payload: record[2..].try_into().expect("framed system record"),
        removed_seat,
    })
}

/// Decode the supported offline JGS replay profile from a user's saved file.
/// Every move must agree with the imported occupancy, core move generation,
/// and the recorded battle result. Other metadata stays opaque.
pub fn decode_jgs_replay(
    bytes: &[u8],
    board: &Board,
    landing: &BTreeSet<u16>,
    rules: &RulesConfig,
) -> Result<JgsReplay, JgsError> {
    const MINIMUM_REPLAY: usize = RECORD_START + TRAILER_SIZE + RECORD_SIZE;
    if bytes.len() < MINIMUM_REPLAY {
        return Err(JgsError::TooShort {
            actual: bytes.len(),
            minimum: MINIMUM_REPLAY,
        });
    }
    let size = u16::from_le_bytes([bytes[0x12], bytes[0x13]]);
    if usize::from(size) != bytes.len() - 24 {
        return Err(JgsError::UnsupportedReplay(
            "声明长度与实际文件长度不符".to_owned(),
        ));
    }
    let (records, remainder) =
        bytes[RECORD_START..bytes.len() - TRAILER_SIZE].as_chunks::<RECORD_SIZE>();
    if !remainder.is_empty() {
        return Err(JgsError::UnsupportedReplay("走子记录尾部不完整".to_owned()));
    }
    let imported = parse_jgs(bytes)?;
    let mut initial = Vec::with_capacity(100);
    let mut coordinates = BTreeMap::new();
    for node in board.nodes.iter().filter(|node| landing.contains(&node.id)) {
        if coordinates.insert((node.x, node.y), node.id).is_some() {
            return Err(JgsError::UnsupportedReplay("棋盘含有重复的坐标".to_owned()));
        }
        let Some((seat, slot)) = node.seat.zip(node.layout_slot) else {
            continue;
        };
        let seat_index = usize::from(seat);
        let slot = usize::from(slot);
        if seat_index >= BOARD_SEAT.len() || slot >= 30 {
            return Err(JgsError::UnsupportedReplay(
                "棋盘座位或布阵格超出范围".to_owned(),
            ));
        }
        let col = slot % 5;
        let jgs_slot = if REVERSED_COLUMNS[seat_index] {
            slot - col + (4 - col)
        } else {
            slot
        };
        if let Some(piece) = imported.seats[usize::from(BOARD_SEAT[seat_index])]
            .layout
            .cells[jgs_slot]
        {
            initial.push(JgsPlacement {
                node: node.id,
                seat,
                piece,
            });
        }
    }
    if initial.len() != 100 {
        return Err(JgsError::UnsupportedReplay(
            "当前棋盘无法映射全部四方布阵".to_owned(),
        ));
    }
    initial.sort_unstable_by_key(|piece| piece.node);
    let total_moves = records
        .iter()
        .filter(|record| record[0] == MOVE_TAG)
        .count();
    let total_records = records.len();
    let mut position = ReplayPosition(initial.iter().map(|piece| (piece.node, *piece)).collect());
    let mut replay = JgsReplay {
        initial,
        moves: Vec::with_capacity(total_moves),
        system_records: Vec::new(),
        total_moves,
        total_records,
        stop_reason: None,
    };
    let generator = MoveGenerator::new(board);
    let mut defeated = [false; 4];
    for (index, record) in records.iter().enumerate() {
        let result = match record[0] {
            MOVE_TAG => {
                let source = coordinates.get(&(i32::from(record[2]), i32::from(record[3])));
                let target = coordinates.get(&(i32::from(record[4]), i32::from(record[5])));
                match source.zip(target) {
                    Some((&from, &to)) => {
                        let battle = match record[1] & 3 {
                            0 => None,
                            1 => Some(BattleResult::AttackerWins),
                            2 => Some(BattleResult::DefenderWins),
                            _ => Some(BattleResult::BothDie),
                        };
                        position
                            .apply_move(&generator, rules, from, to, battle)
                            .map(|played| replay.moves.push(played))
                    }
                    None => Err("走法坐标超出可落子点".to_owned()),
                }
            }
            SYSTEM_TAG => decode_system_record(
                record,
                index,
                replay.moves.len(),
                index + 1 == total_records,
                &mut defeated,
            )
            .map(|system| {
                if let Some(seat) = system.removed_seat {
                    position.0.retain(|_, piece| piece.seat != seat);
                }
                replay.system_records.push(system);
            }),
            unknown => Err(format!("未识别的记录 0x{unknown:02x}")),
        };
        if let Err(error) = result {
            replay.stop_reason = Some(format!("第 {} 条记录：{error}", index + 1));
            break;
        }
    }
    Ok(replay)
}
