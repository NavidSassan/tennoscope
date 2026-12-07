//! Matching the worldstate against what the goal needs.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::cache::{Freshness, FreshnessState};
use crate::time::{next_weekly_reset, time_left};
use crate::worldstate::{Fissure, WorldState, catalog_path, relic_base_path};

/// A path the goal needs: a missing part (any of the paths it can be held as) or a whole item
/// that has no parts (a Prisma weapon, a mod).
///
/// The caller decides what is needed; the feed never second-guesses it. In particular an item
/// whose parts are all held only needs the Foundry and must not be listed (F5's `Wants` already
/// leaves it out).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Need {
    pub path: String,
    /// Display name, for the feed's text only.
    pub name: String,
    /// The item this part completes; `None` when the need is the item itself.
    pub item: Option<ItemRef>,
    /// How much the goal wants it, comparable within one call (F5's `Wants::weight`).
    pub weight: f64,
    /// A build resource the goal is short of, not a part or an item. Some invasion pays one
    /// almost every day, so an offer of nothing else is listed after every other offer.
    pub resource: bool,
    /// Rotating activities whose reward pool holds it, with the chance where known (F1 sources).
    pub activities: Vec<ActivityDrop>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ItemRef {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Sortie,
    ArchonHunt,
    Arbitration,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityDrop {
    pub activity: Activity,
    /// Percent, where the drop tables give one.
    pub chance: Option<f64>,
}

/// The goal's needs, keyed by catalog path, case-insensitively: worldstate paths and catalog
/// paths disagree on case for a handful of items.
#[derive(Clone, Debug, Default)]
pub struct Needs {
    by_path: HashMap<String, Need>,
}

impl Needs {
    /// A path listed twice keeps its higher weight.
    pub fn new(needs: impl IntoIterator<Item = Need>) -> Self {
        let mut by_path: HashMap<String, Need> = HashMap::new();
        for need in needs {
            let key = key(&need.path);
            match by_path.get(&key) {
                Some(held) if held.weight >= need.weight => {}
                _ => {
                    by_path.insert(key, need);
                }
            }
        }
        Self { by_path }
    }

    pub fn is_empty(&self) -> bool {
        self.by_path.is_empty()
    }

    /// The need behind a worldstate or catalog path, store prefix and case ignored.
    pub fn get(&self, path: &str) -> Option<&Need> {
        self.by_path.get(&key(path))
    }

    /// Needs that are the item at `item_path` or one of its parts.
    fn serving_item(&self, item_path: &str) -> Vec<&Need> {
        let wanted = key(item_path);
        let mut out: Vec<&Need> = self
            .by_path
            .iter()
            .filter(|(path, need)| {
                **path == wanted || need.item.as_ref().is_some_and(|it| key(&it.path) == wanted)
            })
            .map(|(_, need)| need)
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    fn iter(&self) -> impl Iterator<Item = &Need> {
        self.by_path.values()
    }
}

fn key(path: &str) -> String {
    let path = path.split('#').next().unwrap_or(path);
    catalog_path(path).to_lowercase()
}

/// The best value of one owned relic for the goal (F5's `RankedRelic` at its `use_refinement`).
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RelicValue {
    /// `Axi C5`: the era is the first word.
    pub name: String,
    pub refinement: String,
    /// 0–1: the summed chance of a needed part per crack.
    pub chance: f64,
    /// The goal's value per crack, comparable within one call (F5's `score`).
    pub value: f64,
    /// The needed paths it can drop.
    pub parts: Vec<String>,
}

impl RelicValue {
    fn era(&self) -> &str {
        self.name.split_whitespace().next().unwrap_or("")
    }
}

/// What the player holds that a vendor entry quotes. `None` is unknown, never zero.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Holdings {
    pub aya: Option<u64>,
    pub regal_aya: Option<u64>,
    pub ducats: Option<u64>,
    /// Copies held per relic, every refinement summed, keyed by the relic path without its
    /// refinement suffix.
    pub relics: HashMap<String, u32>,
}

/// Name and path lookups the feed needs from the item graph (F1).
pub trait Catalog {
    /// Every catalog path with this display name. Bounties, the Circuit and Teshin give names
    /// only; this is the one place a name becomes a path, and only a name with exactly one path
    /// is used.
    fn paths_named(&self, name: &str) -> Vec<String>;
    /// A relic by its Intact path (refinement suffix `Bronze`).
    fn relic(&self, intact_path: &str) -> Option<RelicInfo>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelicInfo {
    /// `Lith S20`.
    pub name: String,
    pub rewards: Vec<RelicDrop>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RelicDrop {
    pub path: String,
    /// Percent at Intact.
    pub chance: f64,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Baro,
    Invasion,
    Fissure,
    VarziaRelics,
    Circuit,
    Darvo,
    VarziaItems,
    Bounty,
    Sortie,
    ArchonHunt,
    Arbitration,
    Teshin,
    Nightwave,
}

impl Kind {
    /// Order across kinds: the rarest windows and the ones that run out first lead. Within a
    /// kind, entries are ranked by [`Entry::score`]. An offer of nothing but build resources
    /// comes after all others, whatever its kind.
    const fn priority(self) -> u8 {
        match self {
            Self::Baro => 95,
            Self::Invasion => 90,
            Self::Fissure => 80,
            Self::VarziaRelics => 70,
            Self::Circuit => 60,
            Self::Darvo => 55,
            Self::VarziaItems => 45,
            Self::Bounty => 40,
            Self::Sortie => 36,
            Self::ArchonHunt => 35,
            Self::Arbitration => 31,
            Self::Teshin => 30,
            Self::Nightwave => 25,
        }
    }
}

/// One thing to do now.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: Kind,
    /// About 40 characters for an overlay line, without the time left.
    pub short: String,
    /// The full sentence, without the time left: views append a countdown from `expires_at`.
    pub text: String,
    /// Unix seconds. `None` when the feed gives no end (invasions).
    pub expires_at: Option<i64>,
    /// Rank within the kind; only comparable within one feed.
    pub score: f64,
    /// The needed paths this entry serves.
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    /// Best first, every entry serving the goal.
    pub entries: Vec<Entry>,
    pub freshness: Freshness,
    pub state: FreshnessState,
}

impl Feed {
    /// The Orbiter line: the first `max` entries with a short form still running at `now`, each
    /// with its time left. Entries without a short form (platinum purchases) are never pushed.
    pub fn orbiter_line(&self, now: i64, max: usize) -> String {
        self.entries
            .iter()
            .filter(|entry| !entry.short.is_empty() && entry.expires_at.is_none_or(|at| at > now))
            .take(max)
            .map(|entry| match entry.expires_at {
                Some(at) => format!("{} ({})", entry.short, time_left(at, now)),
                None => entry.short.clone(),
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// Rough minutes for one run of a fissure mission: shorter cracks more relics per hour.
/// Unknown types count as 6, slower than every listed normal mission. A Void Storm cracks one
/// relic per Railjack mission, so it is never faster than the matching ground mission.
pub fn mission_minutes(mission_type: &str, storm: bool) -> f64 {
    if storm {
        return match mission_type {
            "Skirmish" | "Extermination" => 4.0,
            "Spy" => 5.0,
            "Survival" | "Volatile" | "Orphix" => 6.0,
            _ => 7.0,
        };
    }
    match mission_type {
        "Capture" => 1.0,
        "Extermination" => 1.5,
        "Rescue" | "Sabotage" => 2.0,
        "Hijack" | "Spy" | "Void Flood" => 3.0,
        "Mobile Defense" | "Disruption" | "Void Cascade" | "Excavation" => 4.0,
        "Survival" | "Defense" | "Interception" | "Alchemy" | "Void Armageddon" => 5.0,
        _ => 6.0,
    }
}

/// Fissures shown at most: the rest are worse ways to crack the same relics.
pub const FISSURE_ENTRIES: usize = 3;
/// Nora's permanent Nightwave offerings ("Recovered Artifacts (Always Available)") with their
/// Cred cost: the only Nightwave stock the feed can prove, since the worldstate lists the
/// season's challenges and not its rotating offerings. Paths checked against the WFCD catalog;
/// listing from https://wiki.warframe.com/w/Nightwave/Offerings (2026-12-06).
pub const NIGHTWAVE_EVERGREENS: [(&str, &str, u32); 7] = [
    (
        "/Lotus/Types/Items/MiscItems/Alertium",
        "5 Nitain Extract",
        15,
    ),
    ("/Lotus/Types/Items/MiscItems/Kuva", "10,000 Kuva", 50),
    (
        "/Lotus/Types/Items/MiscItems/OrokinCatalyst",
        "Orokin Catalyst",
        75,
    ),
    (
        "/Lotus/Types/Items/MiscItems/OrokinReactor",
        "Orokin Reactor",
        75,
    ),
    (
        "/Lotus/Types/Recipes/WarframeRecipes/TrapperChassisComponent",
        "Vauban Chassis Blueprint",
        25,
    ),
    (
        "/Lotus/Types/Recipes/WarframeRecipes/TrapperHelmetComponent",
        "Vauban Neuroptics Blueprint",
        25,
    ),
    (
        "/Lotus/Types/Recipes/WarframeRecipes/TrapperSystemsComponent",
        "Vauban Systems Blueprint",
        25,
    ),
];
/// The eras an Omnia fissure accepts.
const OMNIA_ERAS: [&str; 4] = ["Lith", "Meso", "Neo", "Axi"];
/// A fissure closing sooner than this cannot be finished.
const FISSURE_MIN_LEFT_SECS: i64 = 240;
const SHORT_MAX_CHARS: usize = 48;

/// The feed for `world` as of `now`.
pub fn build_feed(
    world: &WorldState,
    freshness: &Freshness,
    needs: &Needs,
    relics: &[RelicValue],
    holdings: &Holdings,
    catalog: &dyn Catalog,
    now: i64,
) -> Feed {
    let state = freshness.state(now);
    let mut entries = Vec::new();
    if state != FreshnessState::Unavailable && !needs.is_empty() {
        // Invasions carry no end time, so old data may show one that has finished. Everything
        // else has an expiry and is checked against the local clock.
        if state == FreshnessState::Live {
            invasions(world, needs, &mut entries);
        }
        baro(world, needs, holdings, now, &mut entries);
        varzia(world, needs, holdings, catalog, now, &mut entries);
        darvo(world, needs, now, &mut entries);
        circuit(world, needs, catalog, now, &mut entries);
        fissures(world, relics, now, &mut entries);
        bounties(world, needs, catalog, now, &mut entries);
        weekly(world, needs, catalog, now, &mut entries);
    }
    // Stable: ties keep the order each section produced, which carries its own tie-breaks.
    let only_resources = |entry: &Entry| {
        !entry.paths.is_empty()
            && entry
                .paths
                .iter()
                .all(|path| needs.get(path).is_some_and(|need| need.resource))
    };
    entries.sort_by(|a, b| {
        only_resources(a)
            .cmp(&only_resources(b))
            .then(b.kind.priority().cmp(&a.kind.priority()))
            .then(b.score.total_cmp(&a.score))
    });
    for entry in &mut entries {
        entry.short = clip(&entry.short);
    }
    Feed {
        entries,
        freshness: freshness.clone(),
        state,
    }
}

fn entry(
    kind: Kind,
    short: String,
    text: String,
    expires_at: Option<i64>,
    score: f64,
    paths: Vec<String>,
) -> Entry {
    Entry {
        kind,
        short,
        text,
        expires_at,
        score,
        paths,
    }
}

fn clip(short: &str) -> String {
    if short.chars().count() <= SHORT_MAX_CHARS {
        return short.to_owned();
    }
    let mut out: String = short.chars().take(SHORT_MAX_CHARS - 1).collect();
    out.push('…');
    out
}

/// `Tamu (Kuva Fortress)` → `Tamu`.
fn short_node(node: &str) -> &str {
    node.split(" (").next().unwrap_or(node)
}

/// A percentage to at most two decimals, without trailing zeros: `30.56`, `4`.
fn pct(value: f64) -> String {
    format!("{}", (value * 100.0).round() / 100.0)
}

fn thousands(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// `DualToxocyst` → `Dual Toxocyst`: the Circuit's Steel Path choices come unspaced.
/// The one catalog path a display name from a name-only feed (bounties, the Circuit, Teshin)
/// stands for, or `None`. A name with several paths (Intensify and its Beginner and Expert
/// variants, Grimoire) is ambiguous: guessing would recommend the wrong item, so it is left out.
pub(crate) fn unique_path(catalog: &dyn Catalog, name: &str) -> Option<String> {
    let mut paths = catalog.paths_named(name);
    paths.sort();
    paths.dedup();
    if paths.len() == 1 && !paths[0].is_empty() {
        paths.pop()
    } else {
        None
    }
}

pub(crate) fn spaced(name: &str) -> String {
    let mut out = String::new();
    let mut previous_lower = false;
    for c in name.chars() {
        if c.is_uppercase() && previous_lower {
            out.push(' ');
        }
        previous_lower = c.is_lowercase();
        out.push(c);
    }
    out
}

fn running(activation: Option<i64>, expiry: Option<i64>, now: i64) -> bool {
    activation.is_none_or(|at| at <= now) && expiry.is_some_and(|until| now < until)
}

/// The item's display name when the needs are its parts, else the need's own name.
fn item_name(serving: &[&Need], item_path: &str) -> String {
    let wanted = key(item_path);
    serving
        .iter()
        .find_map(|need| {
            need.item
                .as_ref()
                .filter(|item| key(&item.path) == wanted)
                .map(|item| item.name.clone())
        })
        .unwrap_or_else(|| serving[0].name.clone())
}

fn paths_of(serving: &[&Need]) -> Vec<String> {
    serving.iter().map(|need| need.path.clone()).collect()
}

fn weight_of(serving: &[&Need]) -> f64 {
    serving.iter().map(|need| need.weight).sum()
}

fn invasions(world: &WorldState, needs: &Needs, out: &mut Vec<Entry>) {
    for invasion in &world.invasions {
        if invasion.completed || invasion.completion.unwrap_or(0.0) >= 100.0 {
            continue;
        }
        for (side_name, side) in [
            ("attacker", &invasion.attacker),
            ("defender", &invasion.defender),
        ] {
            let Some(side) = side else { continue };
            let Some(reward) = &side.reward else { continue };
            for item in &reward.counted_items {
                let Some(need) = item.unique_name.as_deref().and_then(|path| needs.get(path))
                else {
                    continue;
                };
                let completes = need
                    .item
                    .as_ref()
                    .map(|item| format!(" (completes {})", item.name))
                    .unwrap_or_default();
                // The worldstate gives progress, not an end time, so the text never guesses one.
                let done = match invasion.completion {
                    Some(done) => format!(" {done:.0}% done, end unknown."),
                    None => " End unknown.".to_owned(),
                };
                let count = match item.count {
                    Some(count) if count > 1 => format!("{count} "),
                    _ => String::new(),
                };
                let faction = side.faction.as_deref().unwrap_or(side_name);
                out.push(entry(
                    Kind::Invasion,
                    format!("Invasion {}: {}", short_node(&invasion.node), need.name),
                    format!(
                        "Invasion at {} gives {count}{}{completes}; side with the {faction}, 3 runs.{done}",
                        invasion.node, need.name
                    ),
                    None,
                    need.weight,
                    vec![need.path.clone()],
                ));
            }
        }
    }
}

fn baro(world: &WorldState, needs: &Needs, holdings: &Holdings, now: i64, out: &mut Vec<Entry>) {
    let Some(trader) = world.void_trader.as_ref().filter(|t| t.present(now)) else {
        return;
    };
    let mut names: Vec<String> = Vec::new();
    let mut offers = Vec::new();
    let mut paths = Vec::new();
    let mut score = 0.0;
    for offer in &trader.inventory {
        let Some(raw) = offer.unique_name.as_deref() else {
            continue;
        };
        let path = catalog_path(raw);
        let serving = needs.serving_item(&path);
        if serving.is_empty() {
            continue;
        }
        let name = item_name(&serving, &path);
        if names.contains(&name) {
            continue;
        }
        let price = match (offer.ducats, offer.credits) {
            (Some(ducats), Some(credits)) => {
                format!(" ({ducats} ducats + {} cr)", thousands(credits))
            }
            (Some(ducats), None) => format!(" ({ducats} ducats)"),
            _ => String::new(),
        };
        offers.push(format!("{name}{price}"));
        names.push(name);
        paths.extend(paths_of(&serving));
        score += weight_of(&serving);
    }
    if names.is_empty() {
        return;
    }
    let held = holdings
        .ducats
        .map(|ducats| format!(" You have {ducats} ducats."))
        .unwrap_or_default();
    out.push(entry(
        Kind::Baro,
        format!("Baro: {}", names.join(", ")),
        format!(
            "{} at {} has {}.{held}",
            trader.character.as_deref().unwrap_or("Baro Ki'Teer"),
            trader.location.as_deref().unwrap_or("a relay"),
            offers.join(", ")
        ),
        trader.expiry,
        score,
        paths,
    ));
}

struct VarziaRelic {
    name: String,
    value: f64,
    price: Option<u64>,
    held: u32,
    /// (display name, Intact chance in percent, path)
    parts: Vec<(String, f64, String)>,
}

fn varzia(
    world: &WorldState,
    needs: &Needs,
    holdings: &Holdings,
    catalog: &dyn Catalog,
    now: i64,
    out: &mut Vec<Entry>,
) {
    let Some(trader) = world.vault_trader.as_ref().filter(|t| t.present(now)) else {
        return;
    };
    let place = format!(
        "{} or Relic Segment > Visit Varzia",
        trader
            .location
            .as_deref()
            .unwrap_or("Maroo's Bazaar (Mars)")
    );
    let mut relics: Vec<VarziaRelic> = Vec::new();
    let mut items: Vec<String> = Vec::new();
    let mut item_paths = Vec::new();
    let mut item_score = 0.0;
    for offer in &trader.inventory {
        let Some(raw) = offer.unique_name.as_deref() else {
            continue;
        };
        // Regal Aya bundles: platinum, and not catalog items.
        if raw.contains("/Packages/") {
            continue;
        }
        if let Some(base) = relic_base_path(raw) {
            let Some(info) = catalog.relic(&format!("{base}Bronze")) else {
                continue;
            };
            let mut relic = VarziaRelic {
                name: info.name,
                value: 0.0,
                price: offer.credits,
                held: holdings.relics.get(&base).copied().unwrap_or(0),
                parts: Vec::new(),
            };
            for reward in &info.rewards {
                let Some(need) = needs.get(&reward.path) else {
                    continue;
                };
                if relic.parts.iter().any(|(_, _, path)| *path == need.path) {
                    continue;
                }
                relic.value += need.weight * reward.chance / 100.0;
                relic
                    .parts
                    .push((need.name.clone(), reward.chance, need.path.clone()));
            }
            if !relic.parts.is_empty() {
                relics.push(relic);
            }
            continue;
        }
        let path = catalog_path(raw);
        let serving = needs.serving_item(&path);
        if serving.is_empty() {
            continue;
        }
        let name = item_name(&serving, &path);
        items.push(match offer.ducats {
            Some(price) => format!("{name} ({price} Regal Aya)"),
            None => name,
        });
        item_paths.extend(paths_of(&serving));
        item_score += weight_of(&serving);
    }

    if !relics.is_empty() {
        // Value for the goal, not the number of needed parts: one rare part the goal wants
        // badly beats two it barely cares about.
        relics.sort_by(|a, b| b.value.total_cmp(&a.value).then(a.name.cmp(&b.name)));
        let mut prices: Vec<u64> = relics.iter().filter_map(|r| r.price).collect();
        prices.dedup();
        let mut cost = match prices.as_slice() {
            [price] if relics.iter().all(|r| r.price.is_some()) => format!("{price} Aya each"),
            _ => "Aya".to_owned(),
        };
        if let Some(aya) = holdings.aya {
            cost.push_str(&format!("; you have {aya} Aya"));
        }
        let described: Vec<String> = relics
            .iter_mut()
            .map(|relic| {
                relic
                    .parts
                    .sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
                let held = if relic.held > 0 {
                    format!("you hold {}; ", relic.held)
                } else {
                    String::new()
                };
                let parts: Vec<String> = relic
                    .parts
                    .iter()
                    .map(|(name, chance, _)| format!("{name} {}%", pct(*chance)))
                    .collect();
                format!("{} ({held}{})", relic.name, parts.join(", "))
            })
            .collect();
        let names: Vec<&str> = relics.iter().map(|r| r.name.as_str()).collect();
        let more = if names.len() > 2 {
            format!(" +{}", names.len() - 2)
        } else {
            String::new()
        };
        let mut paths: Vec<String> = Vec::new();
        for relic in &relics {
            for (_, _, path) in &relic.parts {
                if !paths.contains(path) {
                    paths.push(path.clone());
                }
            }
        }
        out.push(entry(
            Kind::VarziaRelics,
            format!(
                "Varzia relics: {}{more}",
                names[..names.len().min(2)].join(", ")
            ),
            format!(
                "Varzia ({place}) sells relics with parts you need, {cost}: {}.",
                described.join("; ")
            ),
            trader.expiry,
            relics[0].value,
            paths,
        ));
    }
    if !items.is_empty() {
        let held = holdings
            .regal_aya
            .map(|regal| format!("; you have {regal} Regal Aya"))
            .unwrap_or_default();
        // No short form: a platinum purchase is never pushed to the overlay.
        out.push(entry(
            Kind::VarziaItems,
            String::new(),
            format!(
                "Varzia ({place}) also sells {} outright for Regal Aya{held}.",
                items.join(", ")
            ),
            trader.expiry,
            item_score,
            item_paths,
        ));
    }
}

fn darvo(world: &WorldState, needs: &Needs, now: i64, out: &mut Vec<Entry>) {
    for deal in &world.daily_deals {
        if !deal.expiry.is_some_and(|until| now < until) {
            continue;
        }
        if let Some(total) = deal.total
            && deal.sold.unwrap_or(0) >= total
        {
            continue;
        }
        let Some(raw) = deal.unique_name.as_deref() else {
            continue;
        };
        let path = catalog_path(raw);
        let serving = needs.serving_item(&path);
        if serving.is_empty() {
            continue;
        }
        let name = item_name(&serving, &path);
        let discount = deal.discount.unwrap_or(0);
        out.push(entry(
            Kind::Darvo,
            format!("Darvo: {name} -{discount}%"),
            match deal.sale_price {
                Some(price) => {
                    format!("Darvo's deal is {name} for {price} platinum ({discount}% off).")
                }
                None => format!("Darvo's deal is {name} ({discount}% off)."),
            },
            deal.expiry,
            weight_of(&serving),
            paths_of(&serving),
        ));
    }
}

fn circuit(
    world: &WorldState,
    needs: &Needs,
    catalog: &dyn Catalog,
    now: i64,
    out: &mut Vec<Entry>,
) {
    let Some(cycle) = &world.duviri_cycle else {
        return;
    };
    // The Circuit's choices hold until the weekly reset after the data was read, not until the
    // Duviri mood cycle's expiry the section carries.
    let until = next_weekly_reset(world.timestamp.unwrap_or(now));
    if until <= now {
        return;
    }
    for choices in &cycle.choices {
        let hard = match choices.category.as_str() {
            "normal" => false,
            "hard" => true,
            _ => continue,
        };
        let mut names = Vec::new();
        let mut paths: Vec<String> = Vec::new();
        let mut score = 0.0;
        for choice in &choices.choices {
            let display = spaced(choice);
            let lookup = if hard {
                format!("{display} Incarnon Genesis")
            } else {
                display.clone()
            };
            let mut found = false;
            if let Some(path) = unique_path(catalog, &lookup) {
                for need in needs.serving_item(&path) {
                    if !paths.contains(&need.path) {
                        paths.push(need.path.clone());
                        score += need.weight;
                        found = true;
                    }
                }
            }
            if found {
                names.push(display);
            }
        }
        if names.is_empty() {
            continue;
        }
        let list = names.join(", ");
        let (short, text) = if hard {
            (
                format!("Circuit SP: {list}"),
                format!(
                    "The Steel Path Circuit offers the Incarnon Genesis for {list} this week, which you lack."
                ),
            )
        } else {
            (
                format!("Circuit: {list}"),
                format!("The Duviri Circuit offers {list} parts this week, which you still need."),
            )
        };
        out.push(entry(Kind::Circuit, short, text, Some(until), score, paths));
    }
}

fn fissures(world: &WorldState, relics: &[RelicValue], now: i64, out: &mut Vec<Entry>) {
    let mut ranked: Vec<(f64, &Fissure, &RelicValue)> = Vec::new();
    for fissure in &world.fissures {
        let Some(expiry) = fissure.expiry else {
            continue;
        };
        if expiry < now + FISSURE_MIN_LEFT_SECS || fissure.activation.is_some_and(|at| at > now) {
            continue;
        }
        // Omnia takes the four regular eras and not Requiem (DE, Dante Unbound dev workshop);
        // every other tier takes only its own.
        let best = relics
            .iter()
            .filter(|relic| {
                relic.era() == fissure.tier
                    || (fissure.tier == "Omnia" && OMNIA_ERAS.contains(&relic.era()))
            })
            .max_by(|a, b| a.value.total_cmp(&b.value));
        let Some(best) = best.filter(|relic| relic.value > 0.0) else {
            continue;
        };
        let score = best.value / mission_minutes(&fissure.mission_type, fissure.is_storm);
        ranked.push((score, fissure, best));
    }
    // Value × speed first; on a tie Omnia (every regular era in one place), then the normal star chart
    // over the Steel Path, then ground over a Void Storm.
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then((b.1.tier == "Omnia").cmp(&(a.1.tier == "Omnia")))
            .then(a.1.is_hard.cmp(&b.1.is_hard))
            .then(a.1.is_storm.cmp(&b.1.is_storm))
            .then(a.1.node.cmp(&b.1.node))
    });
    for (score, fissure, relic) in ranked.into_iter().take(FISSURE_ENTRIES) {
        let desc = format!(
            "{} ({}, {}% for a part you need)",
            relic.name,
            relic.refinement,
            (relic.chance * 100.0).round()
        );
        let what = if fissure.tier == "Omnia" {
            format!("any Lith to Axi relic (Omnia takes Lith to Axi, not Requiem), best {desc},")
        } else {
            desc
        };
        let mode = format!(
            "{}{}{}",
            fissure.tier,
            if fissure.is_hard { " Steel Path" } else { "" },
            if fissure.is_storm {
                " Void Storm (Railjack, one relic per mission)"
            } else {
                ""
            }
        );
        out.push(entry(
            Kind::Fissure,
            format!(
                "{}{}{} {} · {}",
                fissure.tier,
                if fissure.is_hard { " SP" } else { "" },
                if fissure.is_storm { " Storm" } else { "" },
                fissure.mission_type,
                short_node(&fissure.node)
            ),
            format!(
                "Crack {what} at {}: {mode} {}.",
                fissure.node, fissure.mission_type
            ),
            fissure.expiry,
            score,
            relic.parts.clone(),
        ));
    }
}

/// A bounty's score, the job, and each needed drop with its best chance.
type BestJob<'a> = (f64, &'a crate::worldstate::Bounty, Vec<(&'a Need, f64)>);

fn bounties(
    world: &WorldState,
    needs: &Needs,
    catalog: &dyn Catalog,
    now: i64,
    out: &mut Vec<Entry>,
) {
    for mission in &world.syndicate_missions {
        let mut best: Option<BestJob<'_>> = None;
        for job in &mission.jobs {
            if !job.expiry.is_some_and(|until| now < until) {
                continue;
            }
            // The pool lists an item once per stage; keep its best chance.
            let mut hits: Vec<(&Need, f64)> = Vec::new();
            for drop in &job.reward_pool_drops {
                let chance = drop.chance.unwrap_or(0.0);
                if let Some(path) = unique_path(catalog, &drop.item) {
                    let Some(need) = needs.get(&path) else {
                        continue;
                    };
                    match hits.iter_mut().find(|(held, _)| held.path == need.path) {
                        Some(hit) => hit.1 = hit.1.max(chance),
                        None => hits.push((need, chance)),
                    }
                }
            }
            if hits.is_empty() {
                continue;
            }
            let score: f64 = hits
                .iter()
                .map(|(need, chance)| need.weight * chance / 100.0)
                .sum();
            if best.as_ref().is_none_or(|(held, _, _)| score > *held) {
                best = Some((score, job, hits));
            }
        }
        let Some((score, job, mut hits)) = best else {
            continue;
        };
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.name.cmp(&b.0.name)));
        let list: Vec<String> = hits
            .iter()
            .map(|(need, chance)| format!("{} ({}%)", need.name, pct(*chance)))
            .collect();
        let levels = match job.enemy_levels.as_slice() {
            [low, high] => format!(" (level {low}–{high})"),
            _ => String::new(),
        };
        out.push(entry(
            Kind::Bounty,
            format!("{} bounty: {}", mission.syndicate, hits[0].0.name),
            format!(
                "{} bounty \"{}\"{levels} can give {}.",
                mission.syndicate,
                job.title.as_deref().unwrap_or("?"),
                list.join(", ")
            ),
            job.expiry,
            score,
            hits.iter().map(|(need, _)| need.path.clone()).collect(),
        ));
    }
}

/// Needs whose reward pool includes `activity` (F1's non-drop sources), by name.
fn activity_needs(needs: &Needs, activity: Activity) -> Vec<(&Need, Option<f64>)> {
    let mut out: Vec<(&Need, Option<f64>)> = needs
        .iter()
        .filter_map(|need| {
            need.activities
                .iter()
                .find(|drop| drop.activity == activity)
                .map(|drop| (need, drop.chance))
        })
        .collect();
    out.sort_by(|a, b| a.0.name.cmp(&b.0.name).then(a.0.path.cmp(&b.0.path)));
    out
}

fn weekly_entry(
    needs: &Needs,
    activity: Activity,
    kind: Kind,
    label: &str,
    lead: String,
    expires_at: Option<i64>,
    out: &mut Vec<Entry>,
) {
    let hits = activity_needs(needs, activity);
    if hits.is_empty() {
        return;
    }
    let list: Vec<String> = hits
        .iter()
        .map(|(need, chance)| match chance {
            Some(chance) => format!("{} ({}%)", need.name, pct(*chance)),
            None => need.name.clone(),
        })
        .collect();
    out.push(entry(
        kind,
        format!("{label}: {}", hits[0].0.name),
        format!("{lead} can give {}.", list.join(", ")),
        expires_at,
        hits.iter().map(|(need, _)| need.weight).sum(),
        hits.iter().map(|(need, _)| need.path.clone()).collect(),
    ));
}

fn weekly(
    world: &WorldState,
    needs: &Needs,
    catalog: &dyn Catalog,
    now: i64,
    out: &mut Vec<Entry>,
) {
    if let Some(sortie) = world
        .sortie
        .as_ref()
        .filter(|s| running(s.activation, s.expiry, now))
    {
        let boss = sortie
            .boss
            .as_deref()
            .map(|b| format!(" ({b})"))
            .unwrap_or_default();
        weekly_entry(
            needs,
            Activity::Sortie,
            Kind::Sortie,
            "Sortie",
            format!("Today's sortie{boss}"),
            sortie.expiry,
            out,
        );
    }
    if let Some(hunt) = world
        .archon_hunt
        .as_ref()
        .filter(|h| running(h.activation, h.expiry, now))
    {
        let missions: Vec<&str> = hunt
            .missions
            .iter()
            .filter_map(|m| m.mission_type.as_deref())
            .collect();
        let lead = format!(
            "Archon Hunt this week: {} ({})",
            hunt.boss.as_deref().unwrap_or("an Archon"),
            missions.join(" → ")
        );
        weekly_entry(
            needs,
            Activity::ArchonHunt,
            Kind::ArchonHunt,
            "Archon Hunt",
            lead,
            hunt.expiry,
            out,
        );
    }
    if let Some(arbitration) = world.arbitration.as_ref().filter(|a| a.running(now)) {
        let lead = format!(
            "Arbitration at {} ({}{})",
            arbitration.node.as_deref().unwrap_or("?"),
            arbitration.mission_type.as_deref().unwrap_or("?"),
            arbitration
                .enemy
                .as_deref()
                .map(|e| format!(", {e}"))
                .unwrap_or_default()
        );
        weekly_entry(
            needs,
            Activity::Arbitration,
            Kind::Arbitration,
            "Arbitration",
            lead,
            arbitration.expiry,
            out,
        );
    }
    if let Some(steel) = world
        .steel_path
        .as_ref()
        .filter(|s| running(s.activation, s.expiry, now))
        && let Some(reward) = &steel.current_reward
    {
        let mut serving: Vec<&Need> = Vec::new();
        let mut item = None;
        if let Some(path) = unique_path(catalog, &reward.name) {
            let found = needs.serving_item(&path);
            if !found.is_empty() && item.is_none() {
                item = Some(item_name(&found, &path));
            }
            for need in found {
                if !serving.iter().any(|held| held.path == need.path) {
                    serving.push(need);
                }
            }
        }
        if let Some(name) = item {
            let cost = reward
                .cost
                .map(|c| format!(" for {c} Steel Essence"))
                .unwrap_or_default();
            out.push(entry(
                Kind::Teshin,
                format!("Teshin: {name}"),
                format!("Teshin's Steel Path offer this week: {name}{cost}."),
                steel.expiry,
                weight_of(&serving),
                paths_of(&serving),
            ));
        }
    }
    if let Some(nightwave) = world
        .nightwave
        .as_ref()
        .filter(|n| running(n.activation, n.expiry, now))
    {
        // Nora's label names what she sells (a quantity, a blueprint), not the need it serves.
        let hits: Vec<(&Need, &str, u32)> = NIGHTWAVE_EVERGREENS
            .iter()
            .filter_map(|(path, label, cred)| needs.get(path).map(|need| (need, *label, *cred)))
            .collect();
        if let Some((_, first, _)) = hits.first() {
            let season = nightwave
                .season
                .map(|s| format!(" season {s}"))
                .unwrap_or_default();
            let list: Vec<String> = hits
                .iter()
                .map(|(_, label, cred)| format!("{label} ({cred} Cred)"))
                .collect();
            out.push(entry(
                Kind::Nightwave,
                format!("Nightwave: {first}"),
                format!(
                    "Nightwave{season}: Nora's permanent offerings include {}.",
                    list.join(", ")
                ),
                nightwave.expiry,
                hits.iter().map(|(need, _, _)| need.weight).sum(),
                hits.iter().map(|(need, _, _)| need.path.clone()).collect(),
            ));
        }
    }
}
