//! One fetch every few minutes at most, kept on disk, served from disk offline.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};

use crate::worldstate::WorldState;

pub const WORLDSTATE_HOST: &str = "api.warframestat.us";
/// warframestat's parse of DE's live feed. DE's own `content.warframe.com/dynamic/worldState.php`
/// is the raw form; warframestat adds names, nodes and rewards the raw form only has as keys.
pub const WORLDSTATE_URL: &str = "https://api.warframestat.us/pc/?language=en";
/// No fetch sooner than this after the last good one.
pub const REFRESH_SECS: i64 = 300;
/// Data older than this is not presented as live, and the feeds that change without an expiry
/// (invasions) are hidden.
pub const STALE_AFTER_SECS: i64 = 3_600;
const FILE_NAME: &str = "worldstate.json";
/// The live response is about 180 KiB; anything near this is not a worldstate.
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;
/// Bumped when the envelope or [`WorldState`] changes; a file with another version is ignored
/// and refetched. 2: the parsed model instead of the raw body.
const SCHEMA: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchError {
    Unavailable,
}

pub trait WorldStateSource {
    fn fetch(&self) -> Result<Vec<u8>, FetchError>;
}

pub struct HttpWorldState {
    client: reqwest::blocking::Client,
}

impl HttpWorldState {
    pub fn new(user_agent: &str) -> Result<Self, FetchError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent(user_agent)
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| FetchError::Unavailable)?;
        Ok(Self { client })
    }
}

impl WorldStateSource for HttpWorldState {
    fn fetch(&self) -> Result<Vec<u8>, FetchError> {
        let response = self
            .client
            .get(WORLDSTATE_URL)
            .send()
            .map_err(|_| FetchError::Unavailable)?;
        if !response.status().is_success() {
            return Err(FetchError::Unavailable);
        }
        let mut body = Vec::new();
        response
            .take(MAX_BODY_BYTES + 1)
            .read_to_end(&mut body)
            .map_err(|_| FetchError::Unavailable)?;
        if body.len() as u64 > MAX_BODY_BYTES {
            return Err(FetchError::Unavailable);
        }
        Ok(body)
    }
}

/// How current the feed's data is.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Freshness {
    /// When we last fetched a good worldstate (unix s).
    pub fetched_at: Option<i64>,
    /// The worldstate's own timestamp: when warframestat last read DE's feed.
    pub data_at: Option<i64>,
    /// The last fetch attempt failed; the data is whatever the cache held.
    pub offline: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FreshnessState {
    /// Data under [`STALE_AFTER_SECS`] old.
    Live,
    /// Fetched fine, but warframestat itself has not updated for over an hour.
    Lagging,
    /// The network failed and the cache is over an hour old.
    Offline,
    /// No worldstate at all: never fetched and no cache.
    Unavailable,
}

impl Freshness {
    pub fn state(&self, now: i64) -> FreshnessState {
        let Some(data_at) = self.data_at else {
            return FreshnessState::Unavailable;
        };
        if now - data_at <= STALE_AFTER_SECS {
            FreshnessState::Live
        } else if self.offline {
            FreshnessState::Offline
        } else {
            FreshnessState::Lagging
        }
    }

    /// Over [`STALE_AFTER_SECS`] old, or none.
    pub fn stale(&self, now: i64) -> bool {
        self.state(now) != FreshnessState::Live
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub world: Arc<WorldState>,
    pub freshness: Freshness,
}

/// What reaches disk: the typed model only, never the HTTP body. warframestat's response holds
/// sections this crate does not read, some with player names (`darkSectors.deployerName`), and
/// any field may gain one; serialising [`WorldState`] is an allowlist by construction.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Envelope {
    schema: u32,
    fetched_at: i64,
    world: WorldState,
}

pub struct WorldStateCache {
    path: PathBuf,
    world: Arc<WorldState>,
    freshness: Freshness,
}

impl WorldStateCache {
    /// The cache in `dir`, holding whatever a previous run stored there. A missing, unreadable
    /// or foreign file is no cache, never an error: the next fetch replaces it.
    pub fn open(dir: &Path) -> Self {
        let path = dir.join(FILE_NAME);
        let mut cache = Self {
            path,
            world: Arc::new(WorldState::default()),
            freshness: Freshness::default(),
        };
        if let Ok(bytes) = fs::read(&cache.path)
            && let Ok(envelope) = serde_json::from_slice::<Envelope>(&bytes)
            && envelope.schema == SCHEMA
            && envelope.world.timestamp.is_some()
        {
            let world = envelope.world;
            cache.freshness = Freshness {
                fetched_at: Some(envelope.fetched_at),
                data_at: world.timestamp,
                offline: false,
            };
            cache.world = Arc::new(world);
        }
        cache
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            world: Arc::clone(&self.world),
            freshness: self.freshness.clone(),
        }
    }

    /// Fetches unless a good fetch is under [`REFRESH_SECS`] old. A failed fetch or a response
    /// that is not a worldstate keeps the cache and marks the snapshot offline.
    pub fn refresh(&mut self, source: &dyn WorldStateSource, now: i64) -> Snapshot {
        if let Some(fetched_at) = self.freshness.fetched_at
            && (0..REFRESH_SECS).contains(&(now - fetched_at))
        {
            return self.snapshot();
        }
        let fetched = source
            .fetch()
            .ok()
            .and_then(|body| WorldState::parse(&body).ok());
        match fetched {
            Some(world) => {
                if let Err(error) = self.store(&world, now) {
                    log::warn!("worldstate cache not written: {error}");
                }
                self.freshness = Freshness {
                    fetched_at: Some(now),
                    data_at: world.timestamp,
                    offline: false,
                };
                self.world = Arc::new(world);
            }
            None => self.freshness.offline = true,
        }
        self.snapshot()
    }

    fn store(&self, world: &WorldState, now: i64) -> std::io::Result<()> {
        let envelope = Envelope {
            schema: SCHEMA,
            fetched_at: now,
            world: world.clone(),
        };
        let bytes = serde_json::to_vec(&envelope).map_err(std::io::Error::other)?;
        AtomicFile::new(&self.path, OverwriteBehavior::AllowOverwrite)
            .write(|file| file.write_all(&bytes))
            .map_err(std::io::Error::other)
    }
}
