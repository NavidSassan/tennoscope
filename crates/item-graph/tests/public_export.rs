//! The Public Export cache: fetch on a hash change only, never replace a good copy with a bad
//! one, and report freshness in the app's health-row shape.

mod common;

use std::{cell::RefCell, collections::BTreeMap};

use item_graph::{ExportFetch, FetchError, PublicExportCache, RefreshError};

const INDEX: &str = "https://content.warframe.com/PublicExport/index_en.txt.lzma";
const MANIFEST: &str = "https://content.warframe.com/PublicExport/Manifest/";

struct Fake {
    files: BTreeMap<String, Vec<u8>>,
    calls: RefCell<Vec<String>>,
}

impl Fake {
    fn new(hash: &str, recipes: &[u8]) -> Self {
        // The real index lists every export, CRLF-separated, with its content hash.
        let index = format!(
            "ExportCustoms_en.json!00_aaa\r\nExportRecipes_en.json!{hash}\r\nExportManifest.json!00_bbb\r\n"
        );
        let mut compressed = Vec::new();
        lzma_rs::lzma_compress(&mut index.as_bytes(), &mut compressed).unwrap();
        let mut files = BTreeMap::new();
        files.insert(INDEX.to_owned(), compressed);
        files.insert(
            format!("{MANIFEST}ExportRecipes_en.json!{hash}"),
            recipes.to_vec(),
        );
        Self {
            files,
            calls: RefCell::new(Vec::new()),
        }
    }

    fn export_fetches(&self) -> usize {
        self.calls
            .borrow()
            .iter()
            .filter(|url| url.starts_with(MANIFEST))
            .count()
    }
}

impl ExportFetch for Fake {
    fn fetch(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.calls.borrow_mut().push(url.to_owned());
        self.files.get(url).cloned().ok_or(FetchError::Unavailable)
    }
}

struct Offline;

impl ExportFetch for Offline {
    fn fetch(&self, _: &str) -> Result<Vec<u8>, FetchError> {
        Err(FetchError::Unavailable)
    }
}

#[test]
fn fetches_the_export_once_per_hash() {
    let dir = tempfile::tempdir().unwrap();
    let cache = PublicExportCache::new(dir.path().join("public-export"));
    assert_eq!(cache.freshness(0).state, "idle");
    assert!(cache.is_stale(0));

    let recipes = common::fixture("fixture-recipes.json");
    let source = Fake::new("00_one", &recipes);
    cache.refresh(&source, 1_000).unwrap();
    assert_eq!(cache.recipes().as_deref(), Some(recipes.as_slice()));
    cache.refresh(&source, 2_000).unwrap();
    assert_eq!(source.export_fetches(), 1);

    let row = cache.freshness(2_000);
    assert_eq!(
        (row.source, row.state, row.last_success.as_deref()),
        ("public_export", "ready", Some("2000"))
    );
    assert!(cache.freshness(2_000 + 2 * 24 * 60 * 60).state == "degraded");

    let patched = Fake::new("00_two", &recipes);
    cache.refresh(&patched, 3_000).unwrap();
    assert_eq!(patched.export_fetches(), 1);
}

#[test]
fn a_bad_download_keeps_the_cached_copy() {
    let dir = tempfile::tempdir().unwrap();
    let cache = PublicExportCache::new(dir.path());
    let recipes = common::fixture("fixture-recipes.json");
    cache
        .refresh(&Fake::new("00_one", &recipes), 1_000)
        .unwrap();

    let broken = Fake::new("00_two", b"<html>maintenance</html>");
    assert_eq!(cache.refresh(&broken, 2_000), Err(RefreshError::Invalid));
    assert_eq!(cache.recipes().as_deref(), Some(recipes.as_slice()));
    let row = cache.freshness(2_000);
    assert_eq!(
        (row.state, row.last_success.as_deref()),
        ("degraded", Some("1000"))
    );

    assert_eq!(
        cache.refresh(&Offline, 3_000),
        Err(RefreshError::Unavailable)
    );
    assert_eq!(cache.recipes().as_deref(), Some(recipes.as_slice()));
}

#[test]
fn offline_with_no_cache_is_a_failure_row() {
    let dir = tempfile::tempdir().unwrap();
    let cache = PublicExportCache::new(dir.path());
    assert!(cache.refresh(&Offline, 1).is_err());
    let row = cache.freshness(1);
    assert_eq!((row.state, row.last_success), ("failed", None));
}

/// The real endpoint, for checking the index format has not changed.
#[test]
#[ignore = "talks to content.warframe.com"]
fn live_public_export_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let cache = PublicExportCache::new(dir.path());
    cache
        .refresh(&item_graph::HttpExportFetch::new().unwrap(), 1)
        .unwrap();
    assert!(cache.recipes().unwrap().len() > 100_000);
}
