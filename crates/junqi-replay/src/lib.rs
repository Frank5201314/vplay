//! Import of user-supplied offline replay files.
pub const API_VERSION: u32 = 1;

mod jgs;
mod jgs_replay;
pub use jgs::{load_jgs, parse_jgs, ImportedJgs, ImportedSeat, JgsError, RawSeatBlock, RawUnknown};
pub use jgs_replay::{decode_jgs_replay, JgsMove, JgsPlacement, JgsReplay, JgsSystemRecord};
