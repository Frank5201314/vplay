//! Omniscient simulation only. Information/search crates must never depend on this crate.

mod manual;
mod open_analysis;
mod play_session;
mod simulation;
mod state;
pub use manual::{ManualEffect, ManualPosition, PlacedPiece};
pub use open_analysis::{OpenActionPreviews, OpenContact, OpenDomain, OpenMobility};
pub use play_session::{PlayAction, PlaySession, PracticeStatus};
pub use simulation::{run_simulation, run_simulation_with_workers, SimulationSummary};
pub use state::{GameResult, GameState, SimToken};
