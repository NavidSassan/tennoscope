//! Reference data fetched at runtime, cached on disk, and parsed into the plain types the logic
//! reads.
//!
//! - warframe-public-export-plus (MIT, calamity-inc), pinned to
//!   [`warframe_domain::PEPLUS_VERSION`] on `cdn.jsdelivr.net`: `ExportSyndicates.json` (rank
//!   ladders, daily-limit bins, offerings) and `ExportVendors.json` (the stock of Teshin,
//!   Arbitration Honors and Ergo Glast).
//! - The Warframe wiki (`wiki.warframe.com`, CC BY-NC-SA 3.0): the Circuit's two reward tables
//!   and Ergo Glast's reroll countdown. Fetched on the player's machine, cached, credited in the
//!   UI, and never committed or bundled.
//!
//! The cache lives in its own directory next to the planner's F3 file and can be deleted at any
//! time. A failed fetch falls back to the cache, so the planner keeps working offline.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::buy::{Currency, StockItem};
use crate::input::{HOLOKEYS, STEEL_ESSENCE, VITUS, item_key};
use crate::standing::{Favour, SyndicateMeta, Title};
use crate::time::{DAY, days_from_civil};
use crate::vendors::{CircuitTables, CycleTable, GlastTimer};

pub const WIKI_HOST: &str = "wiki.warframe.com";
pub const WIKI_CREDIT: &str = "Circuit rotations and Ergo Glast's reroll timer: Warframe Wiki \
    (wiki.warframe.com), CC BY-NC-SA 3.0, fetched on this machine.";
pub const PEPLUS_CREDIT: &str =
    "Syndicate offerings and vendor stock: warframe-public-export-plus (MIT, calamity-inc).";
const USER_AGENT: &str = concat!(
    "TennoScope/",
    env!("CARGO_PKG_VERSION"),
    " (planner; local cache)"
);
pub const TESHIN_SHOP: &str = "/Lotus/Types/Game/VendorManifests/Hubs/TeshinHardModeVendorManifest";
pub const ARBITRATION_SHOP: &str =
    "/Lotus/Types/Game/VendorManifests/Hubs/EliteAlertVendorManifest";
pub const GLAST_SHOP: &str =
    "/Lotus/Types/Game/VendorManifests/Hubs/PerrinSequenceWeaponVendorManifest";
/// Exports change only with the pin, so a week is plenty; the wiki tables change by hand.
pub const PEPLUS_MAX_AGE: Duration = Duration::from_secs(7 * 86_400);
pub const WIKI_MAX_AGE: Duration = Duration::from_secs(86_400);

#[derive(Debug, Error)]
pub enum SourceError {
    #[error("network: {0}")]
    Network(String),
    #[error("cache: {0}")]
    Io(#[from] io::Error),
    #[error("unexpected data: {0}")]
    Parse(String),
}

/// One cached document and when it was fetched (unix seconds).
#[derive(Clone, Debug)]
pub struct Cached {
    pub body: Vec<u8>,
    pub fetched_at: i64,
    /// The network failed and this is an older copy.
    pub offline: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct Freshness {
    pub fetched_at: Option<i64>,
    pub offline: bool,
}

pub struct SourceCache {
    dir: PathBuf,
}

impl SourceCache {
    /// `dir` is the planner's cache directory, such as `<app_data>/planner-cache`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The cached copy if it is younger than `max_age`, otherwise a fresh download; a failed
    /// download returns the stale copy marked offline. `fetch` is the network call, so tests
    /// can stand in for it. A download only replaces the cache once `valid` accepts it: a broken
    /// reply with HTTP 200 must not overwrite the last good copy.
    pub fn get(
        &self,
        name: &str,
        max_age: Duration,
        now: i64,
        fetch: impl FnOnce() -> Result<Vec<u8>, SourceError>,
        valid: impl Fn(&[u8]) -> Result<(), SourceError>,
    ) -> Result<Cached, SourceError> {
        let path = self.dir.join(name);
        let cached = fs::read(&path).ok().zip(modified(&path));
        if let Some((body, at)) = &cached
            && now - at < max_age.as_secs() as i64
        {
            return Ok(Cached {
                body: body.clone(),
                fetched_at: *at,
                offline: false,
            });
        }
        match fetch().and_then(|body| valid(&body).map(|()| body)) {
            Ok(body) => {
                fs::create_dir_all(&self.dir)?;
                let tmp = self.dir.join(format!("{name}.tmp"));
                fs::write(&tmp, &body)?;
                fs::rename(&tmp, &path)?;
                Ok(Cached {
                    body,
                    fetched_at: now,
                    offline: false,
                })
            }
            Err(e) => match cached {
                Some((body, at)) => {
                    log::warn!("{name}: {e}; using the cache from {at}");
                    Ok(Cached {
                        body,
                        fetched_at: at,
                        offline: true,
                    })
                }
                None => Err(e),
            },
        }
    }
}

fn modified(path: &Path) -> Option<i64> {
    let t = fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// A blocking GET with a short timeout. Runs on a worker thread, never the UI thread.
pub fn http_get(url: &str) -> Result<Vec<u8>, SourceError> {
    let client = reqwest::blocking::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| SourceError::Network(e.to_string()))?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| SourceError::Network(e.to_string()))?;
    if !resp.status().is_success() {
        return Err(SourceError::Network(format!(
            "{url}: HTTP {}",
            resp.status()
        )));
    }
    Ok(resp
        .bytes()
        .map_err(|e| SourceError::Network(e.to_string()))?
        .to_vec())
}

pub fn wiki_wikitext_url(page: &str) -> String {
    format!(
        "https://{WIKI_HOST}/api.php?action=parse&page={page}&prop=wikitext&format=json&formatversion=2"
    )
}

// ---------------------------------------------------------------------------------------------
// warframe-public-export-plus
// ---------------------------------------------------------------------------------------------

#[derive(Deserialize)]
struct RawSyndicate {
    #[serde(rename = "dailyLimitBin")]
    daily_limit_bin: Option<String>,
    #[serde(default)]
    titles: Vec<RawTitle>,
    #[serde(default)]
    favours: Vec<RawFavour>,
}

#[derive(Deserialize)]
struct RawTitle {
    level: i32,
    #[serde(rename = "minStanding")]
    min_standing: i64,
    #[serde(rename = "maxStanding")]
    max_standing: i64,
}

#[derive(Deserialize)]
struct RawFavour {
    #[serde(rename = "storeItem")]
    store_item: String,
    #[serde(rename = "standingCost", default)]
    standing_cost: i64,
    #[serde(rename = "creditsCost", default)]
    credits_cost: u64,
    #[serde(rename = "requiredLevel", default)]
    required_level: i32,
}

/// `STANDING_LIMIT_BIN_*` -> the inventory's `DailyAffiliation*` key (OpenWF 49bb777
/// `inventoryService.ts:1997-2015`). `NONE` is uncapped.
fn daily_key(bin: &str) -> Option<&'static str> {
    Some(match bin {
        "STANDING_LIMIT_BIN_NORMAL" => "DailyAffiliation",
        "STANDING_LIMIT_BIN_PVP" => "DailyAffiliationPvp",
        "STANDING_LIMIT_BIN_LIBRARY" => "DailyAffiliationLibrary",
        "STANDING_LIMIT_BIN_CETUS" => "DailyAffiliationCetus",
        "STANDING_LIMIT_BIN_QUILLS" => "DailyAffiliationQuills",
        "STANDING_LIMIT_BIN_SOLARIS" => "DailyAffiliationSolaris",
        "STANDING_LIMIT_BIN_VENTKIDS" => "DailyAffiliationVentkids",
        "STANDING_LIMIT_BIN_VOX" => "DailyAffiliationVox",
        "STANDING_LIMIT_BIN_ENTRATI" => "DailyAffiliationEntrati",
        "STANDING_LIMIT_BIN_NECRALOID" => "DailyAffiliationNecraloid",
        "STANDING_LIMIT_BIN_ZARIMAN" => "DailyAffiliationZariman",
        "STANDING_LIMIT_BIN_KAHL" => "DailyAffiliationKahl",
        "STANDING_LIMIT_BIN_CAVIA" => "DailyAffiliationCavia",
        "STANDING_LIMIT_BIN_HEX" => "DailyAffiliationHex",
        _ => return None,
    })
}

pub fn parse_syndicates(json: &[u8]) -> Result<BTreeMap<String, SyndicateMeta>, SourceError> {
    let raw: BTreeMap<String, RawSyndicate> = serde_json::from_slice(json)
        .map_err(|e| SourceError::Parse(format!("ExportSyndicates: {e}")))?;
    Ok(raw
        .into_iter()
        .map(|(tag, s)| {
            let bin = s.daily_limit_bin.unwrap_or_default();
            let meta = SyndicateMeta {
                tag: tag.clone(),
                daily_key: daily_key(&bin).map(str::to_owned),
                counts_missions: bin == "STANDING_LIMIT_BIN_KAHL",
                titles: s
                    .titles
                    .into_iter()
                    .map(|t| Title {
                        level: t.level,
                        min_standing: t.min_standing,
                        max_standing: t.max_standing,
                    })
                    .collect(),
                favours: s
                    .favours
                    .into_iter()
                    .map(|f| Favour {
                        path: f.store_item,
                        standing_cost: f.standing_cost,
                        credits_cost: f.credits_cost,
                        required_level: f.required_level,
                    })
                    .collect(),
            };
            (tag, meta)
        })
        .collect())
}

/// A vendor's stock from `ExportVendors`. Teshin's rotating weekly items are left out: the live
/// feed carries those. Each item keeps the first price in a currency we track.
pub fn parse_vendor(
    json: &[u8],
    manifest: &str,
    permanent_only: bool,
) -> Result<Vec<StockItem>, SourceError> {
    let all: Value = serde_json::from_slice(json)
        .map_err(|e| SourceError::Parse(format!("ExportVendors: {e}")))?;
    let Some(items) = all
        .get(manifest)
        .and_then(|m| m.get("items"))
        .and_then(Value::as_array)
    else {
        return Err(SourceError::Parse(format!(
            "ExportVendors has no {manifest}"
        )));
    };
    let mut out = Vec::new();
    for i in items {
        if permanent_only && i.get("alwaysOffered").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(path) = i.get("storeItem").and_then(Value::as_str) else {
            continue;
        };
        let price = i
            .get("itemPrices")
            .and_then(Value::as_array)
            .and_then(|ps| {
                ps.iter().find_map(|p| {
                    let currency = match p.get("ItemType")?.as_str()? {
                        STEEL_ESSENCE => Currency::SteelEssence,
                        HOLOKEYS => Currency::Holokeys,
                        VITUS => Currency::Vitus,
                        _ => return None,
                    };
                    Some((p.get("ItemCount")?.as_u64()?, currency))
                })
            });
        if let Some((cost, currency)) = price
            && !out.iter().any(|s: &StockItem| s.path == path)
        {
            out.push(StockItem {
                path: path.to_owned(),
                cost,
                currency,
            });
        }
    }
    Ok(out)
}

/// Internal paths of the stock, for name lookups.
pub fn stock_keys(stock: &[StockItem]) -> impl Iterator<Item = String> + '_ {
    stock.iter().map(|s| item_key(&s.path))
}

// ---------------------------------------------------------------------------------------------
// wiki
// ---------------------------------------------------------------------------------------------

/// The `wikitext` of an `action=parse&prop=wikitext&formatversion=2` reply.
pub fn wikitext(json: &[u8]) -> Result<String, SourceError> {
    let v: Value =
        serde_json::from_slice(json).map_err(|e| SourceError::Parse(format!("wiki: {e}")))?;
    v.pointer("/parse/wikitext")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| SourceError::Parse("wiki reply without parse.wikitext".into()))
}

/// The Circuit page's two rotating tables. Each table row is tagged with the index its
/// `{{#ifeq: {{#var:RotatingRewardsIndex…}} | N | …}}` marks active, where the page computes
/// `N = floor(((now - anchor) mod (604800 × rows)) / 604800)`. So row `N` is `weeks[N]` with the
/// page's anchor, exactly [`CycleTable`]'s rule.
pub fn parse_circuit(text: &str) -> Result<CircuitTables, SourceError> {
    let normal = parse_cycle(text, "RotatingRewardsIndexNormal", "{{WF|")?;
    let steel_path = parse_cycle(text, "RotatingRewardsIndexHard", "{{Resource|")?;
    Ok(CircuitTables { normal, steel_path })
}

fn parse_cycle(text: &str, var: &str, item: &str) -> Result<CycleTable, SourceError> {
    let def = format!("{{{{#vardefine:{var}|");
    let start = text
        .find(&def)
        .ok_or_else(|| SourceError::Parse(format!("no {var}")))?;
    let line = text[start..].lines().next().unwrap_or_default();
    let anchor = line
        .split("{{#time: U |")
        .nth(2)
        .and_then(|rest| rest.split("}}").next())
        .and_then(parse_ymd)
        .ok_or_else(|| SourceError::Parse(format!("{var}: no anchor date")))?;
    let rows_decl = line
        .split("604800 *")
        .nth(1)
        .and_then(|r| r.trim().split(')').next())
        .and_then(|n| n.trim().parse::<usize>().ok())
        .ok_or_else(|| SourceError::Parse(format!("{var}: no row count")))?;

    let marker = format!("{{{{#var:{var}}}}} |");
    let mut rows: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    let mut current: Option<usize> = None;
    for line in text[start + line.len()..].lines() {
        if line.starts_with("{{#vardefine:") {
            break;
        }
        if let Some(pos) = line.find(&marker) {
            let n = line[pos + marker.len()..]
                .split('|')
                .next()
                .and_then(|n| n.trim().parse().ok());
            if let Some(n) = n {
                if rows.contains_key(&n) && current != Some(n) {
                    break; // a second table using the same variable
                }
                current = Some(n);
                rows.entry(n).or_default();
            }
        }
        if let Some(n) = current {
            for chunk in line.split(item).skip(1) {
                let name = chunk.split(['}', '|']).next().unwrap_or_default().trim();
                let name = name.strip_suffix(" Incarnon Genesis").unwrap_or(name);
                if !name.is_empty() {
                    rows.entry(n).or_default().push(name.to_owned());
                }
            }
        }
        if line.trim_start().starts_with("|}") && !rows.is_empty() {
            break;
        }
    }
    let weeks: Vec<Vec<String>> = (0..rows_decl)
        .map(|n| rows.remove(&n).unwrap_or_default())
        .collect();
    if weeks.iter().any(Vec::is_empty) {
        return Err(SourceError::Parse(format!(
            "{var}: {} rows, some empty",
            weeks.len()
        )));
    }
    Ok(CycleTable { anchor, weeks })
}

/// `YYYY-M-D`, optionally followed by `00:00:00` (UTC midnight; the time part is always zero).
fn parse_ymd(s: &str) -> Option<i64> {
    let date = s.split_whitespace().next()?;
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    Some(days_from_civil(y, u32::try_from(m).ok()?, u32::try_from(d).ok()?) * DAY)
}

/// Ergo Glast's countdown on the Tenet Weapons page: `| date = <Month D, YYYY hh:mm:ss> UTC`
/// with `| looptime = 4D`.
pub fn parse_glast_timer(text: &str) -> Result<GlastTimer, SourceError> {
    let section = text
        .split("<section begin=\"glast_tenet_melee_timer\" />")
        .nth(1)
        .ok_or_else(|| SourceError::Parse("no glast_tenet_melee_timer section".into()))?;
    let field = |key: &str| {
        section.lines().find_map(|l| {
            let l = l.trim().strip_prefix('|')?.trim();
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_owned())
        })
    };
    let date = field("date").ok_or_else(|| SourceError::Parse("countdown without date".into()))?;
    let anchor =
        parse_long_date(&date).ok_or_else(|| SourceError::Parse(format!("date {date:?}")))?;
    let loop_time =
        field("looptime").ok_or_else(|| SourceError::Parse("countdown without looptime".into()))?;
    let days: i64 = loop_time
        .strip_suffix('D')
        .and_then(|d| d.trim().parse().ok())
        .ok_or_else(|| SourceError::Parse(format!("looptime {loop_time:?}")))?;
    Ok(GlastTimer {
        anchor,
        period: days * DAY,
    })
}

/// `Month D, YYYY hh:mm:ss UTC`
fn parse_long_date(s: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut it = s.split_whitespace();
    let name = it.next()?;
    let month = MONTHS.iter().position(|m| *m == name)? as u32 + 1;
    let day: u32 = it.next()?.trim_end_matches(',').parse().ok()?;
    let year: i64 = it.next()?.parse().ok()?;
    let mut hms = it
        .next()
        .unwrap_or("00:00:00")
        .split(':')
        .map(|p| p.parse::<i64>().ok());
    let (h, m, sec) = (hms.next()??, hms.next()??, hms.next()??);
    Some(days_from_civil(year, month, day) * DAY + h * 3600 + m * 60 + sec)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Invented page text in the wiki's syntax: the `#vardefine` formula, `#ifeq` row markers,
    /// `{{WF|..}}` and `{{Resource|.. Incarnon Genesis}}` items. No real rows, names or dates.
    const CIRCUIT: &str = r#"
{{#vardefine:RotatingRewardsIndexNormal|{{#expr: floor ((({{#time: U | now }} - {{#time: U | 2001-2-5 }}) mod (604800 * 2)) / 604800)}}}}
<table class="wikitable">
  <tr {{#ifeq: {{#var:RotatingRewardsIndexNormal}} | 1 | class="tableRow-active"}}>
    <td>{{WF|Alpha}}<br/>({{M|Alpha Mod}})</td>
    <td>{{WF|Bravo}}</td>
  </tr>
  <tr {{#ifeq: {{#var:RotatingRewardsIndexNormal}} | 0 | class="tableRow-active"}}>
    <td>{{WF|Charlie}}</td>
    <td>{{WF|Delta}}</td>
  </tr>
|}
{{#vardefine:RotatingRewardsIndexHard|{{#expr: floor ((({{#time: U | now }} - {{#time: U | 2002-3-4 00:00:00 }}) mod (604800 * 2)) / 604800)}}}}
{| class="wikitable"
! {{#ifeq: {{#var:RotatingRewardsIndexHard}} | 1 | class="tableRow-active"}} |Week 1
| {{#ifeq: {{#var:RotatingRewardsIndexHard}} | 1 | class="tableRow-active"}} |
*{{Resource|Echo Incarnon Genesis}} ({{Weapon|Echo}})
*{{Resource|Fox Trot Incarnon Genesis}}
|-
! {{#ifeq: {{#var:RotatingRewardsIndexHard}} | 0 | class="tableRow-active"}} |Week 2
| {{#ifeq: {{#var:RotatingRewardsIndexHard}} | 0 | class="tableRow-active"}} |
*{{Resource|Golf & Hotel Incarnon Genesis}}
|-
! Week 3+
|Repeats
|}
"#;

    #[test]
    fn circuit_tables_are_indexed_like_the_pages_formula() {
        let t = parse_circuit(CIRCUIT).unwrap();
        assert_eq!(t.normal.anchor, days_from_civil(2001, 2, 5) * DAY);
        assert_eq!(
            t.normal.weeks,
            vec![vec!["Charlie", "Delta"], vec!["Alpha", "Bravo"]]
        );
        assert_eq!(t.steel_path.anchor, days_from_civil(2002, 3, 4) * DAY);
        assert_eq!(
            t.steel_path.weeks,
            vec![vec!["Golf & Hotel"], vec!["Echo", "Fox Trot"]]
        );
    }

    #[test]
    fn a_page_without_the_tables_is_a_parse_error() {
        assert!(parse_circuit("no tables here").is_err());
    }

    #[test]
    fn glast_timer_reads_the_countdown() {
        let text = "<section begin=\"glast_tenet_melee_timer\" />\n{{Countdown\n| date            = March 7, 2003 06:30:00 UTC\n| looptime        = 3D\n}}";
        let anchor = days_from_civil(2003, 3, 7) * DAY + 6 * 3600 + 30 * 60;
        assert_eq!(
            parse_glast_timer(text).unwrap(),
            GlastTimer {
                anchor,
                period: 3 * DAY
            }
        );
        assert!(parse_glast_timer("{{Countdown}}").is_err());
    }

    #[test]
    fn syndicates_map_bins_to_inventory_keys() {
        let json = br#"{
          "SteelMeridianSyndicate": {"dailyLimitBin": "STANDING_LIMIT_BIN_NORMAL",
            "titles": [{"level": 1, "minStanding": 5000, "maxStanding": 27000}],
            "favours": [{"storeItem": "/Lotus/StoreItems/Types/BoosterPacks/RandomSyndicateProjectionPack",
                         "standingCost": 20000, "creditsCost": 0, "requiredLevel": 2}]},
          "KahlSyndicate": {"dailyLimitBin": "STANDING_LIMIT_BIN_KAHL", "titles": []},
          "LibrarySyndicate": {"dailyLimitBin": "STANDING_LIMIT_BIN_LIBRARY"},
          "EventSyndicate": {"dailyLimitBin": "STANDING_LIMIT_BIN_NONE"}
        }"#;
        let m = parse_syndicates(json).unwrap();
        assert_eq!(
            m["SteelMeridianSyndicate"].daily_key.as_deref(),
            Some("DailyAffiliation")
        );
        assert_eq!(m["SteelMeridianSyndicate"].favours[0].standing_cost, 20_000);
        assert!(m["KahlSyndicate"].counts_missions);
        assert_eq!(
            m["LibrarySyndicate"].daily_key.as_deref(),
            Some("DailyAffiliationLibrary")
        );
        assert_eq!(m["EventSyndicate"].daily_key, None);
    }

    #[test]
    fn vendor_stock_keeps_permanent_items_in_tracked_currencies() {
        let json = br#"{"/Shop": {"items": [
          {"storeItem": "/Lotus/StoreItems/A", "alwaysOffered": true,
           "itemPrices": [{"ItemCount": 10, "ItemType": "/Lotus/Types/Items/MiscItems/SteelEssence"}]},
          {"storeItem": "/Lotus/StoreItems/B", "rotatedWeekly": true,
           "itemPrices": [{"ItemCount": 75, "ItemType": "/Lotus/Types/Items/MiscItems/SteelEssence"}]},
          {"storeItem": "/Lotus/StoreItems/C", "alwaysOffered": true,
           "itemPrices": [{"ItemCount": 1, "ItemType": "/Lotus/Types/Items/MiscItems/Other"}]}
        ]}}"#;
        let s = parse_vendor(json, "/Shop", true).unwrap();
        assert_eq!(
            s,
            vec![StockItem {
                path: "/Lotus/StoreItems/A".into(),
                cost: 10,
                currency: Currency::SteelEssence
            }]
        );
        assert_eq!(parse_vendor(json, "/Shop", false).unwrap().len(), 2);
        assert!(parse_vendor(json, "/Missing", false).is_err());
    }

    #[test]
    fn the_cache_serves_fresh_copies_and_falls_back_offline() {
        let dir = tempfile::tempdir().unwrap();
        let cache = SourceCache::new(dir.path().join("c"));
        let ok = |_: &[u8]| Ok(());
        let json = |b: &[u8]| {
            serde_json::from_slice::<Value>(b)
                .map(|_| ())
                .map_err(|e| SourceError::Parse(e.to_string()))
        };
        let down = || Err(SourceError::Network("down".into()));
        let now = now_unix();
        let first = cache
            .get(
                "x.json",
                Duration::from_secs(60),
                now,
                || Ok(b"[1]".to_vec()),
                json,
            )
            .unwrap();
        assert_eq!((first.body.as_slice(), first.offline), (&b"[1]"[..], false));
        // Fresh: the network isn't asked.
        let again = cache
            .get(
                "x.json",
                Duration::from_secs(60),
                now,
                || panic!("fetched a fresh copy"),
                ok,
            )
            .unwrap();
        assert_eq!(again.body, b"[1]");
        // Stale and offline: the old copy, marked offline.
        let later = now + 120;
        let off = cache
            .get("x.json", Duration::from_secs(60), later, down, ok)
            .unwrap();
        assert_eq!((off.body.as_slice(), off.offline), (&b"[1]"[..], true));
        // A broken 200 reply is treated as offline and leaves the good copy in place.
        let bad = cache
            .get(
                "x.json",
                Duration::from_secs(60),
                later,
                || Ok(b"<html>".to_vec()),
                json,
            )
            .unwrap();
        assert_eq!((bad.body.as_slice(), bad.offline), (&b"[1]"[..], true));
        assert_eq!(fs::read(dir.path().join("c/x.json")).unwrap(), b"[1]");
        // Nothing cached and offline: an error.
        assert!(
            cache
                .get("y.json", Duration::from_secs(60), now, down, ok)
                .is_err()
        );
    }
}
