//! A local cache of DE's Public Export (`content.warframe.com/PublicExport`), for the one file
//! the graph reads from it: `ExportRecipes_en.json`.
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

use crate::raw::DeRecipesDoc;

pub const PUBLIC_EXPORT_HOST: &str = "content.warframe.com";
const INDEX_URL: &str = "https://content.warframe.com/PublicExport/index_en.txt.lzma";
const MANIFEST_URL: &str = "https://content.warframe.com/PublicExport/Manifest/";
const RECIPES: &str = "ExportRecipes_en.json";
/// DE changes the export with every patch, not more often; a day keeps a patch-day lag short
/// without refetching 1.3 MB at every start.
pub const PUBLIC_EXPORT_MAX_AGE_SECS: u64 = 24 * 60 * 60;
/// ExportRecipes is 1.3 MB today; this leaves room for growth and refuses anything absurd.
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
    /// The index entry the cached file was fetched under: `ExportRecipes_en.json!<hash>`.
    manifest_name: Option<String>,
    /// When the index last confirmed the cached file current.
    fetched_unix: Option<u64>,
    last_attempt_unix: Option<u64>,
    last_error: Option<String>,
}

#[derive(Debug, thiserror::Error, Eq, PartialEq)]
pub enum RefreshError {
    #[error("DE's Public Export could not be reached")]
    Unavailable,
    #[error("DE's Public Export index did not list the recipe export")]
    NotListed,
    #[error("DE's recipe export was not in the expected shape; the cached copy stays in use")]
    Invalid,
    #[error("the Public Export cache could not be written")]
    Storage,
}

pub struct PublicExportCache {
    dir: PathBuf,
}

impl PublicExportCache {
    /// A cache in `dir` (created on the first write), such as `<data dir>/public-export`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The cached `ExportRecipes_en.json`, whatever its age. None before the first fetch.
    pub fn recipes(&self) -> Option<Vec<u8>> {
        fs::read(self.dir.join(RECIPES)).ok()
    }

    /// Whether the cache is older than [`PUBLIC_EXPORT_MAX_AGE_SECS`] or missing.
    pub fn is_stale(&self, now_unix: u64) -> bool {
        self.recipes().is_none()
            || self
                .meta()
                .fetched_unix
                .is_none_or(|fetched| now_unix.saturating_sub(fetched) > PUBLIC_EXPORT_MAX_AGE_SECS)
    }

    /// Fetches the index and, when its hash changed, the export. Every outcome is recorded for
    /// [`Self::freshness`].
    pub fn refresh(&self, source: &dyn ExportFetch, now_unix: u64) -> Result<(), RefreshError> {
        let mut meta = self.meta();
        meta.last_attempt_unix = Some(now_unix);
        let outcome = self.fetch_current(source, &meta);
        match &outcome {
            Ok(manifest_name) => {
                meta.manifest_name = Some(manifest_name.clone());
                meta.fetched_unix = Some(now_unix);
                meta.last_error = None;
            }
            Err(error) => meta.last_error = Some(error.to_string()),
        }
        self.write(
            Path::new("meta.json"),
            &serde_json::to_vec(&meta).unwrap_or_default(),
        )?;
        outcome.map(|_| ())
    }

    fn fetch_current(&self, source: &dyn ExportFetch, meta: &Meta) -> Result<String, RefreshError> {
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
        if meta.manifest_name.as_deref() == Some(manifest_name.as_str()) && self.recipes().is_some()
        {
            return Ok(manifest_name);
        }
        let bytes = source
            .fetch(&format!("{MANIFEST_URL}{manifest_name}"))
            .map_err(|_| RefreshError::Unavailable)?;
        serde_json::from_slice::<DeRecipesDoc>(&bytes).map_err(|_| RefreshError::Invalid)?;
        self.write(Path::new(RECIPES), &bytes)?;
        Ok(manifest_name)
    }

    /// The `public_export` freshness row for the planner's data panel.
    pub fn freshness(&self, now_unix: u64) -> SourceHealth {
        let meta = self.meta();
        let cached = self.recipes().is_some();
        let last_success = meta.fetched_unix.map(|unix| unix.to_string());
        let (state, message) = match (cached, &meta.last_error) {
            (false, None) => (
                "idle",
                "DE's recipe export has not been fetched yet".to_owned(),
            ),
            (false, Some(error)) => ("failed", error.clone()),
            (true, Some(error)) => ("degraded", format!("{error}; using the cached copy")),
            (true, None) if self.is_stale(now_unix) => (
                "degraded",
                "DE's recipe export is more than a day old".to_owned(),
            ),
            (true, None) => ("ready", "DE's recipe export is current".to_owned()),
        };
        SourceHealth {
            source: "public_export",
            state,
            message,
            last_success,
        }
    }

    fn meta(&self) -> Meta {
        fs::read(self.dir.join("meta.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(&self, name: &Path, bytes: &[u8]) -> Result<(), RefreshError> {
        fs::create_dir_all(&self.dir).map_err(|_| RefreshError::Storage)?;
        AtomicFile::new(self.dir.join(name), OverwriteBehavior::AllowOverwrite)
            .write(|file| file.write_all(bytes))
            .map_err(|_| RefreshError::Storage)
    }
}
