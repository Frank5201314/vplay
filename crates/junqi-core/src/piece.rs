use serde::{Deserialize, Serialize};

/// RULES.md §1, ordered identically to `STANDARD_COUNTS` and the battle table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Piece {
    #[serde(rename = "军旗")]
    Flag,
    #[serde(rename = "地雷")]
    Mine,
    #[serde(rename = "炸弹")]
    Bomb,
    #[serde(rename = "司令")]
    Commander,
    #[serde(rename = "军长")]
    General,
    #[serde(rename = "师长")]
    Division,
    #[serde(rename = "旅长")]
    Brigade,
    #[serde(rename = "团长")]
    Regiment,
    #[serde(rename = "营长")]
    Battalion,
    #[serde(rename = "连长")]
    Company,
    #[serde(rename = "排长")]
    Platoon,
    #[serde(rename = "工兵")]
    Engineer,
}

pub const STANDARD_COUNTS: [u8; 12] = [1, 3, 2, 1, 1, 2, 2, 2, 2, 3, 3, 3];

impl Piece {
    pub const ALL: [Self; 12] = [
        Self::Flag,
        Self::Mine,
        Self::Bomb,
        Self::Commander,
        Self::General,
        Self::Division,
        Self::Brigade,
        Self::Regiment,
        Self::Battalion,
        Self::Company,
        Self::Platoon,
        Self::Engineer,
    ];

    pub fn standard_count(self) -> u8 {
        STANDARD_COUNTS[self as usize]
    }

    pub(crate) fn rank(self) -> u8 {
        // Special pieces are handled before comparing ranks.
        match self {
            Self::Commander => 9,
            Self::General => 8,
            Self::Division => 7,
            Self::Brigade => 6,
            Self::Regiment => 5,
            Self::Battalion => 4,
            Self::Company => 3,
            Self::Platoon => 2,
            Self::Engineer => 1,
            _ => 0,
        }
    }
}
