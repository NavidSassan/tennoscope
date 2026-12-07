//! The "Now" feed (F8): what the live worldstate offers right now that serves the planner's goal.
//!
//! Three layers, each usable on its own:
//!
//! - [`WorldState`]: a typed, lenient parse of `api.warframestat.us/pc`. Every section is
//!   optional, and a section or list element of the wrong shape is dropped rather than failing
//!   the parse, because warframestat changes shape without notice (its `arbitration` is a
//!   placeholder with a year-275760 expiry most of the time).
//! - [`WorldStateCache`]: one fetch at most every [`REFRESH_SECS`], kept in `worldstate.json`,
//!   served from that file when offline, with a [`Freshness`] that says how old the data is.
//! - [`build_feed`]: matches the worldstate against the goal's needs and returns ranked
//!   [`Entry`]s with absolute expiry times, so a view counts time down locally between fetches.
//!
//! Everything is matched by internal path. Display names from the worldstate are resolved to
//! paths through a [`Catalog`] at the boundary, for the feeds that carry names only (bounties,
//! the Circuit, Teshin), and never compared against need names.
#![forbid(unsafe_code)]

mod cache;
mod feed;
mod sources;
mod time;
mod worldstate;

pub use cache::{
    FetchError, Freshness, FreshnessState, HttpWorldState, REFRESH_SECS, STALE_AFTER_SECS,
    Snapshot, WORLDSTATE_HOST, WORLDSTATE_URL, WorldStateCache, WorldStateSource,
};
pub use feed::{
    Activity, ActivityDrop, Catalog, Entry, Feed, Holdings, ItemRef, Kind, NIGHTWAVE_EVERGREENS,
    Need, Needs, RelicDrop, RelicInfo, RelicValue, build_feed, mission_minutes,
};
pub use sources::{LiveSource, live_sources, nightwave_source};
pub use time::{next_weekly_reset, parse_timestamp, time_left};
pub use worldstate::*;
