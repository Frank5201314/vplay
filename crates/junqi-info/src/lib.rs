//! Reserved for information-state work in a later round.
pub const API_VERSION: u32 = 1;

pub mod belief;
pub mod open;
mod state;
pub use state::{InfoState, KnownToken, OppToken};
