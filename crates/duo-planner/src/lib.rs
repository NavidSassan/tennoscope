//! F16, the duo planner. Two players exchange the parts they need as a list of item paths, and
//! each ranks their own relics by both lists.
//!
//! Only paths cross between players: no names, account IDs, weights or timestamps, so the file
//! says what someone needs and nothing about who they are. Every path must be an item the
//! caller's catalog knows, which keeps a name written as a path out. An imported file is untrusted
//! input.

mod needs;
mod rank;

pub use needs::{
    FORMAT, MAX_IMPORT_BYTES, MAX_PARTS, MAX_PATH_BYTES, NeedList, NeedsError, VERSION,
};
pub use rank::{CardValue, DuoRelic, HeldRelic, Picks, propose_picks, rank, rank_held};
pub use relic_planner::RelicValue;
