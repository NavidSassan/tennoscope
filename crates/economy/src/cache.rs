//! The economy view's market answers on disk, so a start with no network still shows the last
//! ones, each with its age.
//!
//! A JSON file next to the collection-price cache, not the planner's F3 file: resetting the
//! planner must not throw away data-source caches (F3's rule, as for F8's `worldstate.json`).
//! Only what the parse structs kept is written (lot prices and sizes, riven buyouts and rolls),
//! so nothing about another player can reach the file.

use std::{collections::BTreeMap, fs, io::Write, path::PathBuf};

use atomicwrites::{AtomicFile, OverwriteBehavior};
use serde::{Deserialize, Serialize};

use crate::{LotOffer, OrderBookDepth, RivenAuction, RivenCatalog};

pub const QUOTE_CACHE_FILE: &str = "economy-quotes.json";

/// How old a market answer may be before the view asks again. Older answers are still shown,
/// marked with their age, when asking is not possible.
pub const MARKET_QUOTE_MAX_AGE_SECS: u64 = 60 * 60;

/// Bump when what a stored entry means changes; a file from another schema is ignored whole.
const SCHEMA: u32 = 1;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
struct Dated<T> {
    fetched_unix: u64,
    value: T,
}

/// How old one cached answer is.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct CacheAge {
    pub fetched_unix: u64,
    pub age_secs: u64,
    /// Older than [`MARKET_QUOTE_MAX_AGE_SECS`]: show it, but say so, and refresh when online.
    pub stale: bool,
}

impl CacheAge {
    fn at(fetched_unix: u64, now_unix: u64) -> Self {
        let age_secs = now_unix.saturating_sub(fetched_unix);
        Self {
            fetched_unix,
            age_secs,
            stale: age_secs > MARKET_QUOTE_MAX_AGE_SECS,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct MarketQuoteCache {
    schema: u32,
    /// Live sell lots by catalog path.
    #[serde(default)]
    offers: BTreeMap<String, Dated<Vec<LotOffer>>>,
    #[serde(default)]
    books: BTreeMap<String, Dated<OrderBookDepth>>,
    /// Direct-sale riven auctions by warframe.market weapon slug.
    #[serde(default)]
    auctions: BTreeMap<String, Dated<Vec<RivenAuction>>>,
    #[serde(default)]
    riven_catalog: Option<Dated<RivenCatalog>>,
}

impl MarketQuoteCache {
    /// The stored cache, or an empty one when the file is missing, unreadable or from another
    /// schema. A lost cache costs requests; a misread one costs wrong prices.
    pub fn load(directory: &std::path::Path) -> Self {
        fs::read(directory.join(QUOTE_CACHE_FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|cache| cache.schema == SCHEMA)
            .unwrap_or_default()
    }

    pub fn store(&self, directory: &std::path::Path) -> std::io::Result<()> {
        fs::create_dir_all(directory)?;
        let mut stored = self.clone();
        stored.schema = SCHEMA;
        let bytes = serde_json::to_vec(&stored).map_err(std::io::Error::other)?;
        let path: PathBuf = directory.join(QUOTE_CACHE_FILE);
        AtomicFile::new(path, OverwriteBehavior::AllowOverwrite)
            .write(|file| file.write_all(&bytes).and_then(|_| file.sync_all()))
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    pub fn insert_offers(&mut self, path: &str, offers: Vec<LotOffer>, now_unix: u64) {
        self.offers.insert(
            path.to_owned(),
            Dated {
                fetched_unix: now_unix,
                value: offers,
            },
        );
    }

    pub fn offers(&self, path: &str, now_unix: u64) -> Option<(&[LotOffer], CacheAge)> {
        let entry = self.offers.get(path)?;
        Some((&entry.value, CacheAge::at(entry.fetched_unix, now_unix)))
    }

    /// The sell lots young enough to call live, by path. An item asked about and found with no
    /// seller is left out: it has no live price.
    pub fn fresh_offers(&self, now_unix: u64) -> BTreeMap<String, Vec<LotOffer>> {
        self.offers
            .iter()
            .filter(|(_, entry)| {
                !entry.value.is_empty() && !CacheAge::at(entry.fetched_unix, now_unix).stale
            })
            .map(|(path, entry)| (path.clone(), entry.value.clone()))
            .collect()
    }

    /// The paths a refresh should ask about: those never asked, and those past their age.
    pub fn needs_refresh<'a>(&self, paths: &'a [String], now_unix: u64) -> Vec<&'a String> {
        paths
            .iter()
            .filter(|path| self.offers(path, now_unix).is_none_or(|(_, age)| age.stale))
            .collect()
    }

    pub fn insert_order_book(&mut self, path: &str, depth: OrderBookDepth, now: u64) {
        self.books.insert(
            path.to_owned(),
            Dated {
                fetched_unix: now,
                value: depth,
            },
        );
    }

    pub fn order_book(&self, path: &str, now: u64) -> Option<(OrderBookDepth, CacheAge)> {
        let entry = self.books.get(path)?;
        Some((entry.value, CacheAge::at(entry.fetched_unix, now)))
    }

    pub fn insert_auctions(&mut self, weapon_slug: &str, auctions: Vec<RivenAuction>, now: u64) {
        self.auctions.insert(
            weapon_slug.to_owned(),
            Dated {
                fetched_unix: now,
                value: auctions,
            },
        );
    }

    pub fn auctions(
        &self,
        weapon_slug: &str,
        now_unix: u64,
    ) -> Option<(&[RivenAuction], CacheAge)> {
        let entry = self.auctions.get(weapon_slug)?;
        Some((&entry.value, CacheAge::at(entry.fetched_unix, now_unix)))
    }

    pub fn set_riven_catalog(&mut self, catalog: RivenCatalog, now_unix: u64) {
        self.riven_catalog = Some(Dated {
            fetched_unix: now_unix,
            value: catalog,
        });
    }

    pub fn riven_catalog(&self, now_unix: u64) -> Option<(&RivenCatalog, CacheAge)> {
        let entry = self.riven_catalog.as_ref()?;
        Some((&entry.value, CacheAge::at(entry.fetched_unix, now_unix)))
    }

    /// The oldest answer the view is showing, for the freshness line. `None` when empty.
    pub fn oldest(&self, now_unix: u64) -> Option<CacheAge> {
        self.offers
            .values()
            .map(|entry| entry.fetched_unix)
            .chain(self.books.values().map(|entry| entry.fetched_unix))
            .chain(self.auctions.values().map(|entry| entry.fetched_unix))
            .chain(self.riven_catalog.iter().map(|entry| entry.fetched_unix))
            .min()
            .map(|fetched| CacheAge::at(fetched, now_unix))
    }
}
