use crate::{BattleResult, Layout, Piece, RuleError};
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u8 = 1;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reveal {
    pub seat: u8,
    pub node: u16,
    pub piece: Piece,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenReveal {
    pub token_id: u16,
    pub piece: Piece,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefeatReason {
    FlagCaptured,
    NoLegalMove,
    Timeout,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameOverReason {
    OpponentsDefeated,
    NoCapture,
    Surrender,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Setup {
        protocol_version: u8,
        seat: u8,
        layout: Layout,
    },
    Move {
        protocol_version: u8,
        seat: u8,
        from: u16,
        to: u16,
    },
    Battle {
        protocol_version: u8,
        attacker_seat: u8,
        from: u16,
        to: u16,
        attacker: Option<Piece>,
        defender: Option<Piece>,
        result: BattleResult,
        revealed: Vec<Reveal>,
    },
    FlagCaptured {
        protocol_version: u8,
        seat: u8,
    },
    CommanderDied {
        protocol_version: u8,
        seat: u8,
    },
    FlagRevealed {
        protocol_version: u8,
        seat: u8,
        node: u16,
    },
    Defeated {
        protocol_version: u8,
        seat: u8,
        reason: DefeatReason,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        revealed: Vec<TokenReveal>,
    },
    Timeout {
        protocol_version: u8,
        seat: u8,
    },
    Surrender {
        protocol_version: u8,
        seat: u8,
    },
    GameOver {
        protocol_version: u8,
        winner_team: Option<u8>,
        reason: GameOverReason,
    },
}
impl Event {
    pub fn validate(&self) -> Result<(), RuleError> {
        let (version, seat) = match self {
            Self::Setup {
                protocol_version,
                seat,
                ..
            }
            | Self::Move {
                protocol_version,
                seat,
                ..
            }
            | Self::FlagCaptured {
                protocol_version,
                seat,
            }
            | Self::CommanderDied {
                protocol_version,
                seat,
            }
            | Self::FlagRevealed {
                protocol_version,
                seat,
                ..
            }
            | Self::Defeated {
                protocol_version,
                seat,
                ..
            }
            | Self::Timeout {
                protocol_version,
                seat,
            }
            | Self::Surrender {
                protocol_version,
                seat,
            } => (*protocol_version, Some(*seat)),
            Self::Battle {
                protocol_version,
                attacker_seat,
                ..
            } => (*protocol_version, Some(*attacker_seat)),
            Self::GameOver {
                protocol_version,
                winner_team,
                ..
            } => {
                if winner_team.is_some_and(|t| t > 1) {
                    return Err(RuleError::Invalid("invalid winner_team".into()));
                }
                (*protocol_version, None)
            }
        };
        if version != 1 || seat.is_some_and(|s| s >= 4) {
            return Err(RuleError::Invalid("invalid protocol version/seat".into()));
        }
        if let Self::Battle { revealed, .. } = self {
            if revealed.iter().any(|r| r.seat >= 4) {
                return Err(RuleError::Invalid("invalid reveal seat".into()));
            }
        }
        Ok(())
    }
}
pub fn to_json_lines(events: &[Event]) -> Result<String, RuleError> {
    let mut out = String::new();
    for event in events {
        event.validate()?;
        out.push_str(&serde_json::to_string(event).map_err(|e| RuleError::Invalid(e.to_string()))?);
        out.push('\n');
    }
    Ok(out)
}
pub fn from_json_lines(text: &str) -> Result<Vec<Event>, RuleError> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| {
            let event: Event = serde_json::from_str(line)
                .map_err(|e| RuleError::Invalid(format!("event line {}: {e}", i + 1)))?;
            event.validate()?;
            Ok(event)
        })
        .collect()
}
