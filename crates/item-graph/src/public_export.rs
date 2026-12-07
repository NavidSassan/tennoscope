//! Local caches of the two files the graph fetches itself: DE's `ExportRecipes_en.json` from the
//! Public Export (`content.warframe.com/PublicExport`), and the official drop tables.
//!
//! DE publishes an LZMA-compressed index naming each export with a content hash
//! (`ExportRecipes_en.json!00_oac+LCAtIyqDxZF8Qe1ZZA`); the file itself is served under that
//! name from `/PublicExport/Manifest/`. A refresh fetches the index, and the export only when its
//! hash changed. A refresh never replaces a good cache with a bad file: a download that does not
//! parse as a recipe export is rejected and the old copy stays in use.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};

use crate::drop_tables::{self, DROP_TABLES_INFO_URL, DROP_TABLES_URL};
use crate::raw::DeRecipesDoc;

pub const PUBLIC_EXPORT_HOST: &str = "content.warframe.com";
const INDEX_URL: &str = "https://content.warframe.com/PublicExport/index_en.txt.lzma";
const MANIFEST_URL: &str = "https://content.warframe.com/PublicExport/Manifest/";
const RECIPES: &str = "ExportRecipes_en.json";
/// DE changes the export with every patch, not more often; a day keeps a patch-day lag short
/// without refetching 1.3 MB at every start.
pub const PUBLIC_EXPORT_MAX_AGE_SECS: u64 = 24 * 60 * 60;
/// ExportRecipes is 1.3 MB and the drop tables 6.7 MB today; this leaves room for growth and
/// refuses anything absurd.
const MAX_EXPORT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FetchError {
    Unavailable,
    TooLarge,
}

/// Where the export comes from: the network in the app, a fake in tests.
pub trait ExportFetch {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

pub struct HttpExportFetch {
    client: reqwest::blocking::Client,
}

impl HttpExportFetch {
    pub fn new() -> Result<Self, FetchError> {
        Ok(Self {
            client: reqwest::blocking::Client::builder()
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(30))
                .build()
                .map_err(|_| FetchError::Unavailable)?,
        })
    }
}

impl ExportFetch for HttpExportFetch {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let response = self
            .client
            .get(url)
            .send()
            .map_err(|_| FetchError::Unavailable)?;
        if !response.status().is_success() {
            return Err(FetchError::Unavailable);
        }
        let mut bytes = Vec::new();
        response
            .take(MAX_EXPORT_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| FetchError::Unavailable)?;
        if bytes.len() as u64 > MAX_EXPORT_BYTES {
            return Err(FetchError::TooLarge);
        }
        Ok(bytes)
    }
}

/// One freshness row, in the shape of the app's health rows.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SourceHealth {
    pub source: &'static str,
    /// "ready", "idle", "degraded" or "failed".
    pub state: &'static str,
    pub message: String,
    /// Unix seconds of the last successful fetch, as a string; None if there never was one.
    pub last_success: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct Meta {
    /// What the cached file was fetched as: the export's index entry
    /// (`ExportRecipes_en.json!<hash>`), or the drop tables' `info.json` hash.
    version: Option<String>,
    /// When the source last confirmed the cached file current.
    fetched_unix: Option<u64>,
    last_attempt_unix: Option<u64>,
    last_error: Option<String>,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum RefreshError {
    #[error("the data source could not be reached")]
    Unavailable,
    #[error("the data source's index did not list the file")]
    NotListed,
    #[error("the downloaded file was not in the expected shape; the cached copy stays in use")]
    Invalid,
    #[error("the local cache could not be written")]
    Storage,
}

/// One cached file with its fetch record (`<file>.meta.json` beside it).
struct Store {
    dir: PathBuf,
    file: &'static str,
    source: &'static str,
    label: &'static str,
}

impl Store {
    fn data(&self) -> Option<Vec<u8>> {
        fs::read(self.dir.join(self.file)).ok()
    }

    /// Whether a copy is cached, without reading it.
    fn cached(&self) -> bool {
        self.dir.join(self.file).is_file()
    }

    fn meta_name(&self) -> String {
        format!("{}.meta.json", self.file)
    }

    fn meta(&self) -> Meta {
        fs::read(self.dir.join(self.meta_name()))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn is_stale(&self, now_unix: u64) -> bool {
        !self.cached()
            || self
                .meta()
                .fetched_unix
                .is_none_or(|fetched| now_unix.saturating_sub(fetched) > PUBLIC_EXPORT_MAX_AGE_SECS)
    }

    /// Runs one fetch and records its outcome. `fetch` returns the version now current, having
    /// written the file itself when that version is not the cached one.
    fn refresh(
        &self,
        now_unix: u64,
        fetch: impl FnOnce(&Meta) -> Result<String, RefreshError>,
    ) -> Result<(), RefreshError> {
        let mut meta = self.meta();
        meta.last_attempt_unix = Some(now_unix);
        let outcome = fetch(&meta);
        match &outcome {
            Ok(version) => {
                meta.version = Some(version.clone());
                meta.fetched_unix = Some(now_unix);
                meta.last_error = None;
            }
            Err(error) => meta.last_error = Some(error.to_string()),
        }
        self.write(
            &self.meta_name(),
            &serde_json::to_vec(&meta).unwrap_or_default(),
        )?;
        outcome.map(|_| ())
    }

    fn current(&self, meta: &Meta, version: &str) -> bool {
        meta.version.as_deref() == Some(version) && self.cached()
    }

    fn freshness(&self, now_unix: u64) -> SourceHealth {
        let meta = self.meta();
        let cached = self.cached();
        let label = self.label;
        let (state, message) = match (cached, &meta.last_error) {
            (false, None) => ("idle", format!("{label} has not been fetched yet")),
            (false, Some(error)) => ("failed", format!("{label}: {error}")),
            (true, Some(error)) => (
                "degraded",
                format!("{label}: {error}; using the cached copy"),
            ),
            (true, None) if self.is_stale(now_unix) => {
                ("degraded", format!("{label} is more than a day old"))
            }
            (true, None) => ("ready", format!("{label} is current")),
        };
        SourceHealth {
            source: self.source,
            state,
            message,
            last_success: meta.fetched_unix.map(|unix| unix.to_string()),
        }
    }

    fn write(&self, name: &str, bytes: &[u8]) -> Result<(), RefreshError> {
        fs::create_dir_all(&self.dir).map_err(|_| RefreshError::Storage)?;
        AtomicFile::new(
            self.dir.join(Path::new(name)),
            OverwriteBehavior::AllowOverwrite,
        )
        .write(|file| file.write_all(bytes))
        .map_err(|_| RefreshError::Storage)
    }
}

/// DE's `ExportRecipes_en.json`.
pub struct PublicExportCache {
    store: Store,
}

impl PublicExportCache {
    /// A cache in `dir` (created on the first write), such as `<data dir>/item-graph`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            store: Store {
                dir: dir.into(),
                file: RECIPES,
                source: "public_export",
                label: "DE's recipe export",
            },
        }
    }

    /// The cached `ExportRecipes_en.json`, whatever its age. None before the first fetch.
    pub fn recipes(&self) -> Option<Vec<u8>> {
        self.store.data()
    }

    /// Whether the cache is older than [`PUBLIC_EXPORT_MAX_AGE_SECS`] or missing.
    pub fn is_stale(&self, now_unix: u64) -> bool {
        self.store.is_stale(now_unix)
    }

    /// Fetches the index and, when its hash changed, the export. Every outcome is recorded for
    /// [`Self::freshness`].
    pub fn refresh(&self, source: &dyn ExportFetch, now_unix: u64) -> Result<(), RefreshError> {
        self.store.refresh(now_unix, |meta| {
            let compressed = source
                .fetch(INDEX_URL)
                .map_err(|_| RefreshError::Unavailable)?;
            let mut index = Vec::new();
            lzma_rs::lzma_decompress(&mut compressed.as_slice(), &mut index)
                .map_err(|_| RefreshError::Unavailable)?;
            let index = String::from_utf8_lossy(&index);
            let manifest_name = index
                .lines()
                .map(str::trim)
                .find(|line| line.split('!').next() == Some(RECIPES))
                .ok_or(RefreshError::NotListed)?
                .to_owned();
            if self.store.current(meta, &manifest_name) {
                return Ok(manifest_name);
            }
            let bytes = source
                .fetch(&format!("{MANIFEST_URL}{manifest_name}"))
                .map_err(|_| RefreshError::Unavailable)?;
            serde_json::from_slice::<DeRecipesDoc>(&bytes).map_err(|_| RefreshError::Invalid)?;
            self.store.write(RECIPES, &bytes)?;
            Ok(manifest_name)
        })
    }

    /// The `public_export` freshness row.
    pub fn freshness(&self, now_unix: u64) -> SourceHealth {
        self.store.freshness(now_unix)
    }
}

/// The official drop tables, `drops.warframestat.us/data/all.json`.
pub struct DropTablesCache {
    store: Store,
}

impl DropTablesCache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            store: Store {
                dir: dir.into(),
                file: "drop-tables.json",
                source: "drop_tables",
                label: "The official drop tables",
            },
        }
    }

    pub fn tables(&self) -> Option<Vec<u8>> {
        self.store.data()
    }

    pub fn is_stale(&self, now_unix: u64) -> bool {
        self.store.is_stale(now_unix)
    }

    /// Fetches `info.json` and, when its hash changed, the tables. A download that does not
    /// parse is rejected and the cached copy stays.
    pub fn refresh(&self, source: &dyn ExportFetch, now_unix: u64) -> Result<(), RefreshError> {
        self.store.refresh(now_unix, |meta| {
            let info = source
                .fetch(DROP_TABLES_INFO_URL)
                .map_err(|_| RefreshError::Unavailable)?;
            let info: serde_json::Value =
                serde_json::from_slice(&info).map_err(|_| RefreshError::Invalid)?;
            let hash = info
                .get("hash")
                .and_then(serde_json::Value::as_str)
                .ok_or(RefreshError::NotListed)?
                .to_owned();
            if self.store.current(meta, &hash) {
                return Ok(hash);
            }
            let bytes = source
                .fetch(DROP_TABLES_URL)
                .map_err(|_| RefreshError::Unavailable)?;
            let tables = drop_tables::parse(&bytes).map_err(|_| RefreshError::Invalid)?;
            if tables.bounties.is_empty() || tables.offers.is_empty() {
                return Err(RefreshError::Invalid);
            }
            self.store.write(self.store.file, &bytes)?;
            Ok(hash)
        })
    }

    /// The `drop_tables` freshness row.
    pub fn freshness(&self, now_unix: u64) -> SourceHealth {
        self.store.freshness(now_unix)
    }
}
