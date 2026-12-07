//! One report for the Resets page: everything F14 shows, built from the account, the
//! worldstate, the reference data and the manual ticks.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use serde_json::Value;
use warframe_domain::{PEPLUS_VERSION, peplus_url};

use crate::buy::{BuyNow, Currency, Stock, StockItem, buy_now};
use crate::checklist::{Task, checklist};
use crate::input::{
    Account, Archimedea, ArchimedeaKind, Challenge, CircuitChoices, Mission, Needs, Nightwave,
    Offer, SteelPath, Trader, TraderItem, Window, World, item_key,
};
use crate::sources::{
    ARBITRATION_SHOP, Freshness, GLAST_SHOP, PEPLUS_CREDIT, PEPLUS_MAX_AGE, SourceCache,
    SourceError, TESHIN_SHOP, WIKI_CREDIT, WIKI_MAX_AGE, http_get, parse_circuit,
    parse_glast_timer, parse_syndicates, parse_vendor, wiki_wikitext_url, wikitext,
};
use crate::standing::{SyndicateMeta, SyndicateReport, standing_report};
use crate::traces::{TraceStatus, trace_status};
use crate::vendors::{
    CircuitTables, GlastTimer, VendorForecast, VendorItem, circuit_forecast, circuit_matcher,
    glast_stock, teshin_forecast,
};

/// Reference data, each part loaded on its own so one failing source hides only its part.
#[derive(Clone, Debug, Default)]
pub struct RefData {
    pub syndicates: Option<BTreeMap<String, SyndicateMeta>>,
    pub teshin: Vec<StockItem>,
    pub glast: Vec<StockItem>,
    /// Arbitration Honors: permanent stock, though the export marks none of it `alwaysOffered`.
    pub arbitration: Vec<StockItem>,
    pub peplus: Freshness,
    pub circuit: Option<CircuitTables>,
    pub glast_timer: Option<GlastTimer>,
    pub wiki: Freshness,
}

impl RefData {
    /// Blocking: run it on a worker thread. Never fails; whatever can't be had is left empty.
    pub fn load(cache: &SourceCache, now: i64) -> Self {
        let mut out = Self::default();
        let mut peplus_at: Vec<(i64, bool)> = Vec::new();
        let get =
            |name: &str, url: String, max_age, valid: fn(&[u8]) -> Result<(), SourceError>| {
                cache
                    .get(name, max_age, now, || http_get(&url), valid)
                    .inspect_err(|e| log::warn!("planner source {name}: {e}"))
                    .ok()
            };
        let syn_name = format!("peplus-{PEPLUS_VERSION}-ExportSyndicates.json");
        if let Some(c) = get(
            &syn_name,
            peplus_url("ExportSyndicates.json"),
            PEPLUS_MAX_AGE,
            |b| parse_syndicates(b).map(|_| ()),
        ) {
            peplus_at.push((c.fetched_at, c.offline));
            out.syndicates = parse_syndicates(&c.body)
                .inspect_err(|e| log::warn!("{e}"))
                .ok();
        }
        let ven_name = format!("peplus-{PEPLUS_VERSION}-ExportVendors.json");
        if let Some(c) = get(
            &ven_name,
            peplus_url("ExportVendors.json"),
            PEPLUS_MAX_AGE,
            |b| parse_vendor(b, TESHIN_SHOP, true).map(|_| ()),
        ) {
            peplus_at.push((c.fetched_at, c.offline));
            out.teshin = parse_vendor(&c.body, TESHIN_SHOP, true).unwrap_or_default();
            out.glast = parse_vendor(&c.body, GLAST_SHOP, false).unwrap_or_default();
            out.arbitration = parse_vendor(&c.body, ARBITRATION_SHOP, false).unwrap_or_default();
        }
        out.peplus = oldest(&peplus_at);
        let mut wiki_at = Vec::new();
        if let Some(c) = get(
            "wiki-The_Circuit.json",
            wiki_wikitext_url("The_Circuit"),
            WIKI_MAX_AGE,
            |b| wikitext(b).and_then(|t| parse_circuit(&t)).map(|_| ()),
        ) {
            wiki_at.push((c.fetched_at, c.offline));
            out.circuit = wikitext(&c.body)
                .and_then(|t| parse_circuit(&t))
                .inspect_err(|e| log::warn!("{e}"))
                .ok();
        }
        if let Some(c) = get(
            "wiki-Tenet_Weapons.json",
            wiki_wikitext_url("Tenet_Weapons"),
            WIKI_MAX_AGE,
            |b| wikitext(b).and_then(|t| parse_glast_timer(&t)).map(|_| ()),
        ) {
            wiki_at.push((c.fetched_at, c.offline));
            out.glast_timer = wikitext(&c.body)
                .and_then(|t| parse_glast_timer(&t))
                .inspect_err(|e| log::warn!("{e}"))
                .ok();
        }
        out.wiki = oldest(&wiki_at);
        out
    }

    /// Internal paths the report may name, for a catalog lookup before building it.
    pub fn paths(&self) -> BTreeSet<String> {
        let favours = self
            .syndicates
            .iter()
            .flat_map(|m| m.values())
            .flat_map(|s| &s.favours)
            .map(|f| &f.path);
        favours
            .chain(
                self.teshin
                    .iter()
                    .chain(&self.glast)
                    .chain(&self.arbitration)
                    .map(|s| &s.path),
            )
            .map(|p| item_key(p))
            .collect()
    }
}

fn oldest(at: &[(i64, bool)]) -> Freshness {
    Freshness {
        fetched_at: at.iter().map(|a| a.0).min(),
        offline: at.iter().any(|a| a.1),
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SourceInfo {
    pub account_synced_at: Option<i64>,
    pub world: Freshness,
    pub peplus: Freshness,
    pub peplus_version: &'static str,
    pub wiki: Freshness,
}

#[derive(Clone, Debug, Serialize)]
pub struct ResetsReport {
    pub now: i64,
    pub traces: Option<TraceStatus>,
    pub standing: Vec<SyndicateReport>,
    pub checklist: Vec<Task>,
    pub vendors: VendorForecast,
    pub buy_now: Vec<BuyNow>,
    pub sources: SourceInfo,
    pub credits: Vec<&'static str>,
}

pub struct Inputs<'a> {
    /// `None` until the planner file holds a sync.
    pub account: Option<&'a Account>,
    pub account_synced_at: Option<i64>,
    pub world: Option<&'a World>,
    pub world_freshness: Freshness,
    pub needs: &'a Needs,
    pub refs: &'a RefData,
    /// Stored manual ticks as `(period_start, task id)`.
    pub ticks: &'a BTreeSet<(i64, String)>,
    pub now: i64,
}

/// `names` is the catalog's display names by internal path; missing names fall back to the path.
pub fn build_report(input: &Inputs<'_>, names: &BTreeMap<String, String>) -> ResetsReport {
    let empty_account = Account::default();
    let empty_world = World::default();
    let account = input.account.unwrap_or(&empty_account);
    let world = input.world.unwrap_or(&empty_world);
    let refs = input.refs;
    let standing = standing_report(
        account,
        refs.syndicates.as_ref().unwrap_or(&BTreeMap::new()),
        input.needs,
        names,
        input.now,
    );
    let wants_choice = circuit_matcher(input.needs, names);
    let glast_items = refs
        .glast
        .iter()
        .map(|s| VendorItem {
            path: item_key(&s.path),
            name: crate::display_name(names, &s.path),
            cost: s.cost,
            currency: currency_name(s.currency).to_owned(),
            wanted: input.needs.wants(&s.path),
        })
        .collect();
    let vendors = VendorForecast {
        teshin: teshin_forecast(world, input.now),
        circuit: circuit_forecast(world, refs.circuit.as_ref(), &wants_choice, input.now),
        glast: glast_stock(glast_items, refs.glast_timer.as_ref(), input.now),
    };
    let buy = match input.account {
        Some(a) => buy_now(
            a,
            world,
            &Stock {
                teshin: &refs.teshin,
                glast: &refs.glast,
                arbitration: &refs.arbitration,
            },
            input.needs,
            names,
            input.now,
        ),
        None => Vec::new(),
    };
    let mut credits = Vec::new();
    if refs.peplus.fetched_at.is_some() {
        credits.push(PEPLUS_CREDIT);
    }
    if refs.wiki.fetched_at.is_some() {
        credits.push(WIKI_CREDIT);
    }
    ResetsReport {
        now: input.now,
        traces: input.account.and_then(trace_status),
        standing,
        checklist: checklist(account, world, input.ticks, input.now),
        vendors,
        buy_now: buy,
        sources: SourceInfo {
            account_synced_at: input.account_synced_at,
            world: input.world_freshness,
            peplus: refs.peplus,
            peplus_version: PEPLUS_VERSION,
            wiki: refs.wiki,
        },
        credits,
    }
}

pub fn currency_name(c: Currency) -> &'static str {
    match c {
        Currency::Ducats => "Ducats",
        Currency::Aya => "Aya",
        Currency::RegalAya => "Regal Aya",
        Currency::SteelEssence => "Steel Essence",
        Currency::Holokeys => "Corrupted Holokeys",
        Currency::Vitus => "Vitus Essence",
    }
}

// ---------------------------------------------------------------------------------------------
// warframestat JSON -> World. A bridge until F8's typed `now-feed` worldstate reaches this
// branch; it reads the same api.warframestat.us shape F8 caches and never fetches it itself.
// ---------------------------------------------------------------------------------------------

fn ts(v: &Value) -> Option<i64> {
    let s = v.as_str()?;
    // "2026-12-06T23:59:59.000Z"
    let (date, rest) = s.split_once('T')?;
    let mut d = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let mut t = rest.trim_end_matches('Z').split(':');
    let h: i64 = t.next()?.parse().ok()?;
    let mi: i64 = t.next()?.parse().ok()?;
    let sec: f64 = t.next()?.parse().ok()?;
    let days = crate::time::days_from_civil(y, u32::try_from(m).ok()?, u32::try_from(day).ok()?);
    Some(days * crate::time::DAY + h * 3600 + mi * 60 + sec as i64)
}

fn window(v: &Value) -> Option<(i64, i64)> {
    Some((ts(&v["activation"])?, ts(&v["expiry"])?))
}

fn mission(v: &Value) -> Option<Mission> {
    let (activation, expiry) = window(v)?;
    Some(Mission {
        id: v["id"].as_str().map(str::to_owned),
        activation,
        expiry,
        boss: v["boss"].as_str().map(str::to_owned),
    })
}

fn offer(v: &Value) -> Option<Offer> {
    Some(Offer {
        name: v["name"].as_str()?.to_owned(),
        cost: v["cost"].as_u64()?,
    })
}

/// `varzia`: warframestat reuses Baro's fields for Varzia with other meanings. Her relics carry
/// `ducats: null, credits: <Aya>` and everything else `ducats: <Regal Aya>, credits: null`
/// (feed of 2026-12-06), so the price is whichever is set, and `buy` picks the currency by path.
fn trader(v: &Value, varzia: bool) -> Option<Trader> {
    let (activation, expiry) = window(v)?;
    let items = v["inventory"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| {
                    Some(TraderItem {
                        path: i["uniqueName"].as_str()?.to_owned(),
                        name: i["item"].as_str().unwrap_or_default().to_owned(),
                        price: if varzia {
                            i["ducats"].as_u64().or_else(|| i["credits"].as_u64())
                        } else {
                            i["ducats"].as_u64()
                        },
                        credits: if varzia { None } else { i["credits"].as_u64() },
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Trader {
        activation,
        expiry,
        location: v["location"].as_str().map(str::to_owned),
        items,
    })
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

pub fn world_from_warframestat(ws: &Value) -> World {
    let sp = &ws["steelPath"];
    let steel_path = window(sp).map(|(activation, expiry)| SteelPath {
        activation,
        expiry,
        current: offer(&sp["currentReward"]),
        rotation: sp["rotation"]
            .as_array()
            .map(|a| a.iter().filter_map(offer).collect())
            .unwrap_or_default(),
    });
    let mut circuit = CircuitChoices::default();
    for c in ws["duviriCycle"]["choices"]
        .as_array()
        .into_iter()
        .flatten()
    {
        match c["category"].as_str() {
            Some("normal") => circuit.normal = strings(&c["choices"]),
            Some("hard") => circuit.steel_path = strings(&c["choices"]),
            _ => {}
        }
    }
    let nw = &ws["nightwave"];
    let nightwave = ts(&nw["expiry"]).map(|expiry| Nightwave {
        expiry,
        challenges: nw["activeChallenges"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|c| {
                        Some(Challenge {
                            title: c["title"].as_str()?.to_owned(),
                            daily: c["isDaily"].as_bool().unwrap_or(false),
                            elite: c["isElite"].as_bool().unwrap_or(false),
                            standing: c["reputation"]
                                .as_u64()
                                .and_then(|r| u32::try_from(r).ok())
                                .unwrap_or(0),
                            activation: ts(&c["activation"]),
                            expiry: ts(&c["expiry"])?,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    });
    let archimedeas = ws["archimedeas"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    // warframestat spaces out `typeKey` ("C T_ L A B"); strip the spaces.
                    let key: String = x["typeKey"]
                        .as_str()?
                        .chars()
                        .filter(|c| !c.is_whitespace())
                        .collect();
                    let kind = match key.as_str() {
                        "CT_LAB" => ArchimedeaKind::Deep,
                        "CT_HEX" => ArchimedeaKind::Temporal,
                        _ => return None,
                    };
                    let (activation, expiry) = window(x)?;
                    Some(Archimedea {
                        kind,
                        activation,
                        expiry,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    World {
        observed_at: ts(&ws["timestamp"]),
        sortie: mission(&ws["sortie"]),
        archon_hunt: mission(&ws["archonHunt"]),
        steel_path,
        circuit: (!circuit.normal.is_empty() || !circuit.steel_path.is_empty()).then_some(circuit),
        nightwave,
        archimedeas,
        descendia: window(&ws["descendia"])
            .map(|(activation, expiry)| Window { activation, expiry }),
        baro: trader(&ws["voidTrader"], false),
        varzia: trader(&ws["vaultTrader"], true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Provenance;
    use crate::checklist::Status;
    use crate::input::VOID_TRACES;
    use crate::traces::TraceLevel;
    use crate::vendors::CycleTable;

    /// Cut from api.warframestat.us/pc at 2026-12-06T22:29:09Z: the sections F14 reads, trimmed
    /// to a few entries each.
    const WS: &str = r#"{
      "timestamp": "2026-12-06T22:29:09.000Z",
      "sortie": {"id": "6b15910ebac70c5cebd7dccf", "activation": "2026-12-06T17:00:00.000Z",
                 "expiry": "2026-12-07T17:00:00.000Z", "boss": "Raptor"},
      "archonHunt": {"id": "6b0cb8fe4dece2c53492ee67", "activation": "2026-11-30T00:00:00.000Z",
                     "expiry": "2026-12-07T00:00:00.000Z", "boss": "Archon Amar"},
      "steelPath": {"activation": "2026-11-30T00:00:00.000Z", "expiry": "2026-12-06T23:59:59.000Z",
                    "currentReward": {"name": "3x Forma", "cost": 75},
                    "rotation": [{"name": "Umbra Forma Blueprint", "cost": 150}, {"name": "50,000 Kuva", "cost": 55},
                                 {"name": "Kitgun Riven Mod", "cost": 75}, {"name": "3x Forma", "cost": 75},
                                 {"name": "Zaw Riven Mod", "cost": 75}]},
      "duviriCycle": {"choices": [{"category": "normal", "choices": ["Cid", "Dee"]},
                                  {"category": "hard", "choices": ["Gun", "DualHex"]}]},
      "nightwave": {"expiry": "2027-03-08T00:00:00.000Z", "activeChallenges": [
        {"title": "Reactor", "isDaily": true, "isElite": false, "reputation": 1000, "expiry": "2026-12-07T00:00:00.000Z"},
        {"title": "Jailer", "isDaily": false, "isElite": false, "reputation": 4500, "expiry": "2026-12-07T00:00:00.000Z"},
        {"title": "Antiquarian", "isDaily": false, "isElite": true, "reputation": 7000, "expiry": "2026-12-07T00:00:00.000Z"}]},
      "archimedeas": [{"typeKey": "C T_ L A B", "activation": "2026-11-30T00:00:00.000Z", "expiry": "2026-12-07T00:00:00.000Z"},
                      {"typeKey": "C T_ H E X", "activation": "2026-11-30T00:00:00.000Z", "expiry": "2026-12-07T00:00:00.000Z"}],
      "descendia": {"activation": "2026-11-30T00:00:00.000Z", "expiry": "2026-12-07T00:00:00.000Z"},
      "voidTrader": {"activation": "2026-12-11T14:00:00.000Z", "expiry": "2026-12-13T14:00:00.000Z",
                     "location": "Larunda Relay (Mercury)", "inventory": []},
      "vaultTrader": {"activation": "2026-11-25T14:00:00.000Z", "expiry": "2026-12-09T14:00:00.000Z",
                      "inventory": [{"uniqueName": "/Lotus/StoreItems/Types/StoreItems/Packages/MegaPrimeVault/MPVSevagothPrimeSinglePack",
                                     "item": "M P V Sevagoth Prime Single Pack", "ducats": 6, "credits": null},
                                    {"uniqueName": "/Lotus/StoreItems/Types/Game/Projections/T4VoidProjectionSevagothHydroidVaultBBronze",
                                     "item": "Axi relic", "ducats": null, "credits": 1}]}
    }"#;
    const NOW: i64 = 1_796_596_149;

    #[test]
    fn the_warframestat_shape_becomes_a_world() {
        let w = world_from_warframestat(&serde_json::from_str(WS).unwrap());
        assert_eq!(w.sortie.as_ref().unwrap().expiry, 1_796_662_800);
        assert_eq!(
            w.archon_hunt.as_ref().unwrap().id.as_deref(),
            Some("6b0cb8fe4dece2c53492ee67")
        );
        assert_eq!(w.steel_path.as_ref().unwrap().rotation.len(), 5);
        assert_eq!(w.circuit.as_ref().unwrap().steel_path[1], "DualHex");
        assert_eq!(w.nightwave.as_ref().unwrap().challenges.len(), 3);
        assert_eq!(
            w.archimedeas.iter().map(|a| a.kind).collect::<Vec<_>>(),
            [ArchimedeaKind::Deep, ArchimedeaKind::Temporal]
        );
        assert_eq!(
            w.descendia,
            Some(Window {
                activation: 1_795_996_800,
                expiry: 1_796_601_600
            })
        );
        assert_eq!(w.baro.as_ref().unwrap().activation, 1_796_997_600); // 2026-12-11 14:00 UTC
        assert_eq!(w.observed_at, Some(NOW));
        let varzia: Vec<_> = w
            .varzia
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|i| (i.price, i.credits))
            .collect();
        assert_eq!(
            varzia,
            [(Some(6), None), (Some(1), None)],
            "the pack in Regal Aya, the relic in Aya"
        );
        assert!(
            world_from_warframestat(&serde_json::json!({}))
                .sortie
                .is_none()
        );
    }

    #[test]
    fn a_report_with_no_account_shows_unknowns_and_the_live_world() {
        let world = world_from_warframestat(&serde_json::from_str(WS).unwrap());
        let refs = RefData::default();
        let input = Inputs {
            account: None,
            account_synced_at: None,
            world: Some(&world),
            world_freshness: Freshness {
                fetched_at: Some(NOW),
                offline: false,
            },
            needs: &Needs::default(),
            refs: &refs,
            ticks: &BTreeSet::new(),
            now: NOW,
        };
        let r = build_report(&input, &BTreeMap::new());
        assert!(r.traces.is_none() && r.standing.is_empty() && r.buy_now.is_empty());
        assert!(r.checklist.iter().all(|t| t.status == Status::Unknown));
        assert_eq!(r.vendors.teshin[0].provenance, Provenance::Live);
        assert_eq!(r.vendors.circuit[0].normal_provenance, Provenance::Live);
        assert_eq!(
            r.vendors.circuit[1].normal_provenance,
            Provenance::Unknown,
            "no wiki tables"
        );
        assert!(r.credits.is_empty(), "nothing fetched, nothing to credit");
        let nw = r
            .checklist
            .iter()
            .find(|t| t.id == "nightwave_weekly")
            .unwrap();
        assert_eq!(nw.detail.as_deref(), Some("2 challenges, 11500 standing"));
    }

    #[test]
    fn a_report_with_an_account_and_references() {
        let world = world_from_warframestat(&serde_json::from_str(WS).unwrap());
        let mut account = Account {
            mastery_rank: Some(13),
            ..Account::default()
        };
        account.items.insert(VOID_TRACES.into(), 700);
        let refs = RefData {
            circuit: Some(CircuitTables {
                normal: CycleTable {
                    anchor: 0,
                    weeks: vec![
                        vec!["Cid".into(), "Dee".into()],
                        vec!["Ana".into(), "Bo".into()],
                    ],
                },
                steel_path: CycleTable::default(),
            }),
            glast: vec![StockItem {
                path: "/Lotus/StoreItems/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash".into(),
                cost: 40,
                currency: Currency::Holokeys,
            }],
            glast_timer: Some(GlastTimer {
                anchor: 0,
                period: 3 * 86_400,
            }),
            wiki: Freshness {
                fetched_at: Some(NOW - 60),
                offline: false,
            },
            ..RefData::default()
        };
        let names = BTreeMap::from([(
            "/Lotus/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash".to_owned(),
            "Tenet Exec".to_owned(),
        )]);
        let input = Inputs {
            account: Some(&account),
            account_synced_at: Some(NOW - 600),
            world: Some(&world),
            world_freshness: Freshness::default(),
            needs: &Needs::default(),
            refs: &refs,
            ticks: &BTreeSet::new(),
            now: NOW,
        };
        let r = build_report(&input, &names);
        assert_eq!(r.traces.as_ref().map(|t| t.level), Some(TraceLevel::Near));
        let glast = r.vendors.glast.as_ref().unwrap();
        assert_eq!(
            (glast.items[0].name.as_str(), glast.provenance),
            ("Tenet Exec", Provenance::Derived)
        );
        assert_eq!(
            r.vendors.circuit[1].normal[0].name, "Ana",
            "pinned by the live week"
        );
        assert_eq!(r.credits, vec![WIKI_CREDIT]);
    }
}
