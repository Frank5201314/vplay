use crate::{Piece, RulesConfig, ValidationError, STANDARD_COUNTS};
use serde::{Deserialize, Serialize};

pub const CAMP_INDICES: [usize; 5] = [6, 8, 12, 16, 18];
pub const HEADQUARTERS_INDICES: [usize; 2] = [26, 28];

/// Local seat coordinates: idx = row*5+col; row 5 is the last row.
/// No mapping to physical board node IDs or mirrored columns is assumed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Layout {
    pub cells: [Option<Piece>; 30],
}

impl Layout {
    pub fn validate(&self) -> Result<(), ValidationError> {
        self.validate_with_rules(&RulesConfig::default())
    }

    pub fn validate_with_rules(&self, rules: &RulesConfig) -> Result<(), ValidationError> {
        self.validate_deployment(
            rules,
            |idx| HEADQUARTERS_INDICES.contains(&idx),
            |idx| idx / 5 >= 4,
            |idx| idx / 5 != 0,
        )
    }

    pub fn validate_with_deployment_slots(
        &self,
        rules: &RulesConfig,
        flag_slots: &[u8],
        mine_slots: &[u8],
        bomb_slots: &[u8],
    ) -> Result<(), ValidationError> {
        self.validate_deployment(
            rules,
            |idx| flag_slots.contains(&(idx as u8)),
            |idx| mine_slots.contains(&(idx as u8)),
            |idx| bomb_slots.contains(&(idx as u8)),
        )
    }

    fn validate_deployment(
        &self,
        rules: &RulesConfig,
        flag_allowed: impl Fn(usize) -> bool,
        mine_allowed: impl Fn(usize) -> bool,
        bomb_allowed: impl Fn(usize) -> bool,
    ) -> Result<(), ValidationError> {
        rules.validate()?;
        let mut counts = [0_u8; 12];
        for (idx, cell) in self.cells.iter().enumerate() {
            if rules.layout_camps_must_be_empty && CAMP_INDICES.contains(&idx) && cell.is_some() {
                return Err(ValidationError(format!("camp at idx {idx} must be empty")));
            }
            if let Some(piece) = cell {
                if !rules.layout_headquarters_allow_other_pieces
                    && HEADQUARTERS_INDICES.contains(&idx)
                    && *piece != Piece::Flag
                {
                    return Err(ValidationError(format!(
                        "headquarters idx {idx}: non-flag piece disallowed by configuration"
                    )));
                }
                let message = match piece {
                    Piece::Flag if !flag_allowed(idx) => Some("flag not allowed in this slot"),
                    Piece::Mine if !mine_allowed(idx) => Some("mine not allowed in this slot"),
                    Piece::Bomb if !bomb_allowed(idx) => Some("bomb not allowed in this slot"),
                    _ => None,
                };
                if let Some(message) = message {
                    return Err(ValidationError(format!("idx {idx}: {message}")));
                }
                counts[*piece as usize] += 1;
            }
        }
        for piece in Piece::ALL {
            let index = piece as usize;
            if counts[index] != STANDARD_COUNTS[index] {
                return Err(ValidationError(format!(
                    "{piece:?} count: expected {}, got {}",
                    STANDARD_COUNTS[index], counts[index]
                )));
            }
        }
        Ok(())
    }
}
