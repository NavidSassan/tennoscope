//! The read-only overlay feed: one small, versioned JSON file, rewritten atomically when it
//! changes, for overlays that draw outside TennoScope (Dominik's GTK layer-shell overlay on
//! Hyprland, where a Tauri window can't draw over a fullscreen game; review-notes amendment 6).
//!
//! It holds the screen context, anonymous squad facts and the one card to draw, as plain text and
//! as Pango markup. Never a name, an id or a log line. Readers must check `version` and ignore a
//! file whose `written_at` is old (TennoScope stopped).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::cards::{Card, CardKind, Surface};
use crate::eelog::{Context, Era, Location, State};

/// Bump on any change a reader must know about. Adding a field is not one.
pub const FEED_VERSION: u32 = 1;
pub const FEED_FILE: &str = "overlay-feed.json";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Feed {
    pub version: u32,
    /// Unix seconds.
    pub written_at: f64,
    pub context: Context,
    pub location: Location,
    pub squad: Squad,
    pub mission: Option<MissionFacts>,
    pub card: Option<FeedCard>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Squad {
    pub count: u32,
    /// true: host or solo; false: client; null: unknown.
    pub is_host: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissionFacts {
    pub node: Option<String>,
    pub mission_type: Option<String>,
    pub fissure_era: Option<Era>,
    pub started: bool,
    pub rounds: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FeedCard {
    pub surface: Surface,
    pub kind: CardKind,
    pub title: String,
    pub rows: Vec<FeedRow>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FeedRow {
    pub label: String,
    pub text: String,
    pub markup: String,
}

impl Feed {
    pub fn new(st: &State, card: Option<&Card>, written_at: f64) -> Self {
        Self {
            version: FEED_VERSION,
            written_at,
            context: st.context(),
            location: st.location,
            squad: Squad {
                count: st.squad_count,
                is_host: st.is_host,
            },
            mission: st
                .mission
                .as_ref()
                .filter(|m| !m.ended)
                .map(|m| MissionFacts {
                    node: m.node.clone(),
                    mission_type: m.mission_type.clone(),
                    fissure_era: m.tier,
                    started: m.started,
                    rounds: m.rounds,
                }),
            card: card.map(|c| FeedCard {
                surface: c.surface,
                kind: c.kind,
                title: c.title.clone(),
                rows: c
                    .rows
                    .iter()
                    .map(|r| FeedRow {
                        label: r.label.clone(),
                        text: r.text(),
                        markup: r.markup(),
                    })
                    .collect(),
            }),
        }
    }

    /// Whether `other` shows the same thing (ignores `written_at`).
    pub fn same_content(&self, other: &Self) -> bool {
        Self {
            written_at: 0.0,
            ..self.clone()
        } == Self {
            written_at: 0.0,
            ..other.clone()
        }
    }
}

/// Writes the feed atomically, only when its content changed or `heartbeat` seconds passed (so a
/// reader can tell a live TennoScope from a stopped one).
pub struct FeedWriter {
    path: PathBuf,
    last: Option<Feed>,
    heartbeat: f64,
    /// The file is known to be gone (no I/O to clear it again).
    cleared: bool,
}

impl FeedWriter {
    pub fn new(path: impl Into<PathBuf>, heartbeat: f64) -> Self {
        Self {
            path: path.into(),
            last: None,
            heartbeat,
            cleared: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns whether it wrote.
    pub fn write(&mut self, feed: Feed) -> std::io::Result<bool> {
        if let Some(last) = &self.last
            && last.same_content(&feed)
            && feed.written_at - last.written_at < self.heartbeat
        {
            return Ok(false);
        }
        write_atomic(&self.path, &serde_json::to_vec_pretty(&feed)?)?;
        self.last = Some(feed);
        self.cleared = false;
        Ok(true)
    }

    /// Nothing is live (no game, no log, or a state still rebuilding): remove the file, so no
    /// reader draws stale content. The first call also removes one an earlier run left.
    pub fn clear(&mut self) -> std::io::Result<()> {
        self.last = None;
        if self.cleared {
            return Ok(());
        }
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => {
                self.cleared = true;
                Ok(())
            }
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
    }
    fs::rename(&tmp, path)
}
