//! F9 overlay contexts: which game screen is open, read from EE.log as squad host and as client,
//! and the one overlay card that fits it.
//!
//! - [`eelog`]: the EE.log state machine (a port of Dominik's `eelog.py`). Pure: lines in, events
//!   and a privacy-safe [`eelog::State`] out.
//! - [`follower`]: tails the live EE.log file (bootstrap, rotation, partial lines).
//! - [`cards`]: the card for each context (a port of `wf-overlay.py`'s `Director`), plus the best
//!   reward card (O2) and the next relic after the reward screen (O3).
//! - [`feed`]: the versioned, read-only JSON file other overlays (the Python layer-shell overlay on
//!   Hyprland) draw from.
//!
//! Privacy: other players' names and account ids, and the player's own name, are discarded on
//! read. Nothing here keeps a raw log line. Pick detection (F15) is deliberately absent.
#![forbid(unsafe_code)]

pub mod adapt;
pub mod cards;
pub mod eelog;
pub mod feed;
pub mod follower;
