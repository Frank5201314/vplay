//! Topology-independent rules and data validation.
pub const API_VERSION: u32 = 1;

mod battle;
mod board;
mod error;
pub mod event;
pub mod fast;
mod layout;
mod layout_random;
pub mod movegen;
mod piece;
mod rules;

pub use battle::{resolve_battle, BattleResult};
pub use board::{Board, BoardNode, NodeKind, RailEdge};
pub use error::RuleError;
pub use error::ValidationError;
pub use layout::{Layout, CAMP_INDICES, HEADQUARTERS_INDICES};
pub use layout_random::{random_layout, random_layout_with_rules, LayoutStyle};
pub use piece::{Piece, STANDARD_COUNTS};
pub use rules::{Assumption, SurrenderOutcome};
pub use rules::{
    RailBlockers, RevealScope, RulesConfig, SetupTimeoutAction, StepCounting, TeamVictory,
    TimeoutCounting, TurnDirection,
};
