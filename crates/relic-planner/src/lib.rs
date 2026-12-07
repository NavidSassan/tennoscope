//! F5: which relic to run, and at which refinement.
//!
//! Pure functions over the relic table (F1), the parts the goal still needs (F4), the relics you
//! hold and your Void Traces. No I/O. Every match is by internal path, never by display name.
//!
//! - [`Wants`] turns a goal into a weight per needed part path.
//! - [`plan`] ranks the relics you hold, lists unvaulted relics to farm and plans Void Trace
//!   refinement.
//! - [`squad`] shows what squadmates' relics drop for you. It never changes the ranking
//!   (review note 3).
#![forbid(unsafe_code)]

pub mod adapt;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// A refinement step must gain more than float noise in summed chances (25.33 + 11 + 2 ...).
const EPS: f64 = 1e-12;

/// A relic's refinement. Order matters: each step up costs more Void Traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Refinement {
    Intact,
    Exceptional,
    Flawless,
    Radiant,
}

impl Refinement {
    pub const ALL: [Refinement; 4] = [
        Refinement::Intact,
        Refinement::Exceptional,
        Refinement::Flawless,
        Refinement::Radiant,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// Void Traces to refine an Intact relic to this refinement. Refining an already refined
    /// relic costs the difference.
    pub fn traces_from_intact(self) -> u32 {
        match self {
            Refinement::Intact => 0,
            Refinement::Exceptional => 25,
            Refinement::Flawless => 50,
            Refinement::Radiant => 100,
        }
    }
}

/// One relic with its rewards at every refinement.
#[derive(Debug, Clone, PartialEq)]
pub struct Relic {
    /// The Intact projection path, such as `/Lotus/Types/Game/Projections/T4VoidProjectionInarosPrimeBBronze`.
    pub path: String,
    /// Display name without the refinement, such as `Axi C5`.
    pub name: String,
    pub vaulted: bool,
    pub rewards: Vec<Reward>,
    /// Drop locations, best chance first.
    pub locations: Vec<Location>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reward {
    /// The part's own path. `None` when the catalog couldn't resolve it; such a reward never
    /// matches a need.
    pub path: Option<String>,
    pub name: String,
    /// Chance in percent (as WFCD and DE publish it) at Intact, Exceptional, Flawless, Radiant.
    pub chances: [f64; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Location {
    pub chance: f64,
    pub location: String,
}

/// An item the player neither owns nor mastered, with the parts still missing. Mirrors F4's
/// `SetProgress` for the states NotStarted, SomeParts and AllParts.
#[derive(Debug, Clone, PartialEq)]
pub struct NeededItem {
    pub path: String,
    /// F4's gear type (Warframe, Primary, ...), used by [`Goal::NextOfType`].
    pub kind: String,
    /// At least one part is held, an ingredient weapon or an expanded sub-part included
    /// (plan.py's `have_n > 0`). Only the weighted ×1.5 reads it.
    pub started: bool,
    /// F4's `missing_parts`: an expanded masterable part is replaced by its missing sub-parts.
    pub missing: Vec<NeededPart>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NeededPart {
    /// The component path (F4's group uid).
    pub path: String,
    /// Every path that counts as holding this part (F1 `part_ids`): built component, then
    /// blueprint. A relic reward matches the part when its path is one of these.
    pub held_as: Vec<String>,
    /// Copies still missing (F4's needed − held), at least 1. Only G3's run estimate reads it;
    /// "last part" counts missing kinds, not copies.
    pub copies: u32,
}

/// What the plan works towards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// G1: every item you neither own nor mastered.
    Completion,
    /// G2: one item, by path.
    Target(String),
    /// G3: the next new item of a kind: the one with the fewest [`expected_runs`]. Items with a
    /// part no unvaulted relic drops have no estimate and rank last. Ties go by F4's order.
    NextOfType(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scoring {
    /// A relic's value is the summed chance of the parts you need.
    #[default]
    Chance,
    /// Dominik's optional weighting: each needed part is worth its plat price (10 when unknown,
    /// at least 5), ×1.5 when its item is started and ×2 when it is the item's last missing part.
    Weighted,
}

/// How far one goal's weights sit above the next goal's in [`Wants::in_priority`].
///
/// It must exceed the largest score a later goal can give a relic divided by the smallest an
/// earlier goal can. By chance that is 1.0 (every reward needed) over 0.02 (one rare at Intact).
/// Weighted, a part is worth at most a few thousand (its plat price, ×1.5 started, ×2 last) and
/// at least 5, so about 3,000 over 0.1. A million clears both, and three goals deep the top
/// weights are still exact in an f64.
const PRIORITY_STEP: f64 = 1_000_000.0;

/// The weight of every needed part path, for one goal and scoring.
#[derive(Debug, Clone, Default)]
pub struct Wants {
    weight: HashMap<String, f64>,
    /// Paths that are the last missing part of some item.
    last: HashSet<String>,
    /// Needed paths whose part no unvaulted relic drops under any of its paths: (V) parts.
    vaulted_only: HashSet<String>,
    /// Every needed part as the paths it is held as (one logical part per entry).
    groups: Vec<Vec<String>>,
    /// The items the goal selected, parts missing or not.
    items: Vec<String>,
}

/// Relics held, by Intact relic path: copies at Intact, Exceptional, Flawless, Radiant.
pub type Held = HashMap<String, [u32; 4]>;

/// Plat prices by part path. Only [`Scoring::Weighted`] and the expected plat read them.
pub type Prices = HashMap<String, f64>;

#[derive(Debug, Clone, PartialEq)]
pub struct RelicPlan {
    /// Held relics that drop a needed part, best first.
    pub ranked: Vec<RankedRelic>,
    /// Unvaulted relics that drop a needed part, best Intact value first.
    pub farm: Vec<FarmRelic>,
    pub refining: TracePlan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RankedRelic {
    pub path: String,
    pub name: String,
    pub vaulted: bool,
    pub held: [u32; 4],
    /// The held refinement with the best score: the one to run without refining.
    pub use_refinement: Refinement,
    /// The refinement it is run at after the trace plan: the best-scoring refinement among the
    /// copies held once the planned refinements are done. `ranked` is sorted by the score here.
    pub run_refinement: Refinement,
    /// Summed chance (0–1) of a needed part at each refinement.
    pub chance: [f64; 4],
    /// Value at each refinement under the chosen scoring. Equals `chance` for [`Scoring::Chance`].
    pub score: [f64; 4],
    /// Expected plat per run at each refinement, over every reward with a known price.
    pub expected_plat: [f64; 4],
    /// Chance (0–1) that at least one of four Radiant copies in a radshare drops a needed part.
    pub radshare: f64,
    /// It drops the last missing part of some item.
    pub last_part: bool,
    pub rewards: Vec<RewardView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RewardView {
    pub path: Option<String>,
    pub name: String,
    pub rarity: Rarity,
    /// Chance (0–1) at each refinement.
    pub chances: [f64; 4],
    pub needed: bool,
    /// It is the last missing part of some item the goal needs.
    pub last_part: bool,
    /// A needed part that only vaulted relics drop: (V).
    pub vaulted_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FarmRelic {
    pub path: String,
    pub name: String,
    /// Summed chance (0–1) of a needed part at Intact.
    pub chance: f64,
    pub score: f64,
    /// Copies held, all refinements.
    pub held: u32,
    /// The best drop location.
    pub location: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TracePlan {
    /// `None` when the inventory doesn't say; nothing is refined then.
    pub traces_held: Option<u32>,
    pub traces_planned: u32,
    /// One row per held stack (relic and refinement) of a relic that drops a needed part:
    /// refine first (in greedy order), then later, then no.
    pub advice: Vec<RefineAdvice>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RefineAdvice {
    pub path: String,
    pub name: String,
    pub verdict: Verdict,
    pub from: Refinement,
    /// `None` when refining gains nothing.
    pub to: Option<Refinement>,
    /// Copies refined now (0 for later and no).
    pub copies: u32,
    /// Traces for the copies refined now; for later, the cost of one copy.
    pub traces: u32,
    /// Chance (0–1) of a needed part per run before and after: what the traces buy.
    pub chance_before: f64,
    pub chance_after: f64,
    /// Value per run before and after, under the chosen scoring.
    pub score_before: f64,
    pub score_after: f64,
    /// It drops a needed part that only vaulted relics drop.
    pub vaulted_part: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Refine now, within the traces you hold.
    Refine,
    /// Worth refining, but the traces you hold go to better relics first.
    Later,
    /// Refining doesn't raise its value.
    No,
}

/// A relic a squadmate equipped: what it drops for you. Shown, never ranked.
#[derive(Debug, Clone, PartialEq)]
pub struct SquadRelic {
    pub path: String,
    pub name: String,
    pub refinement: Refinement,
    /// Needed rewards, highest weight first.
    pub needed: Vec<RewardView>,
    /// Summed chance (0–1) of a needed part at that refinement.
    pub chance: f64,
}

impl Wants {
    /// Weights for `goal` over `needs`, which must be in F4's order (for [`Goal::NextOfType`]).
    /// `relics` decides which needed parts only vaulted relics drop.
    pub fn new(
        needs: &[NeededItem],
        goal: &Goal,
        scoring: Scoring,
        prices: &Prices,
        relics: &[Relic],
    ) -> Wants {
        let selected: Vec<&NeededItem> = match goal {
            Goal::Completion => needs.iter().collect(),
            Goal::Target(path) => needs.iter().filter(|i| &i.path == path).collect(),
            Goal::NextOfType(kind) => next_of_type(needs, kind, relics).into_iter().collect(),
        };
        let mut wants = Wants::default();
        for item in selected {
            wants.items.push(item.path.clone());
            let last = item.missing.len() == 1;
            for part in &item.missing {
                wants.groups.push(part.held_as.clone());
                let w = match scoring {
                    Scoring::Chance => 1.0,
                    Scoring::Weighted => {
                        // plan.py: `max(price or 10, 5)`; a 0p price counts as unknown.
                        let price = part
                            .held_as
                            .iter()
                            .filter_map(|p| prices.get(p).copied())
                            .find(|p| *p > 0.0);
                        let mut w = price_weight(price);
                        if item.started {
                            w *= 1.5;
                        }
                        if last {
                            w *= 2.0;
                        }
                        w
                    }
                };
                // A relic reward matches a part when its path is any path the part is held as.
                for path in &part.held_as {
                    let cur = wants.weight.entry(path.clone()).or_insert(w);
                    *cur = cur.max(w);
                    if last {
                        wants.last.insert(path.clone());
                    }
                }
            }
        }
        wants.mark_vaulted_only(relics);
        wants
    }

    /// One weighting for a goal list in priority order (F17), for the consumers that take a
    /// single [`Wants`]: the overlay and the now feed.
    ///
    /// A part belongs to the first goal that names it, as in `wishlist::rank`, and each goal's
    /// weights are scaled above every later goal's by [`PRIORITY_STEP`], so a relic's score orders
    /// by the first goal, then the next. A relic's `chance` is unaffected: it stays the chance of
    /// any part on the list. A list of one goal is that goal's weighting unchanged.
    pub fn in_priority(list: Vec<Wants>) -> Wants {
        let goals = list.len();
        let mut out = Wants::default();
        let mut items = HashSet::new();
        let mut groups = HashSet::new();
        for (index, wants) in list.into_iter().enumerate() {
            // `goals - 1 - index` is small (a list is a handful of goals), far inside i32.
            let scale = PRIORITY_STEP.powi((goals - 1 - index) as i32);
            for (path, weight) in wants.weight {
                out.weight.entry(path).or_insert(weight * scale);
            }
            out.last.extend(wants.last);
            out.vaulted_only.extend(wants.vaulted_only);
            for group in wants.groups {
                if groups.insert(group.clone()) {
                    out.groups.push(group);
                }
            }
            for item in wants.items {
                if items.insert(item.clone()) {
                    out.items.push(item);
                }
            }
        }
        out
    }

    /// Weights for bare part paths, such as a duo partner's export (F16), which carries no
    /// started or last-part flags. Chance: 1.0 each. Weighted: the price rule without ×1.5/×2.
    pub fn from_paths(
        paths: impl IntoIterator<Item = String>,
        scoring: Scoring,
        prices: &Prices,
        relics: &[Relic],
    ) -> Wants {
        let mut wants = Wants::default();
        for path in paths {
            let w = match scoring {
                Scoring::Chance => 1.0,
                Scoring::Weighted => price_weight(prices.get(&path).copied()),
            };
            wants.groups.push(vec![path.clone()]);
            wants.weight.insert(path, w);
        }
        wants.mark_vaulted_only(relics);
        wants
    }

    fn mark_vaulted_only(&mut self, relics: &[Relic]) {
        let mut in_open = HashSet::new();
        let mut in_vaulted = HashSet::new();
        for relic in relics {
            for path in relic.rewards.iter().filter_map(|r| r.path.as_deref()) {
                if relic.vaulted {
                    in_vaulted.insert(path);
                } else {
                    in_open.insert(path);
                }
            }
        }
        // Per logical part: a relic may drop the blueprint while another drops the built
        // component, and either makes the part farmable.
        for group in &self.groups {
            let dropped = group.iter().any(|p| in_vaulted.contains(p.as_str()));
            let farmable = group.iter().any(|p| in_open.contains(p.as_str()));
            if dropped && !farmable {
                self.vaulted_only.extend(group.iter().cloned());
            }
        }
    }

    /// The path is a needed part that only vaulted relics drop: a (V) part.
    pub fn is_vaulted_only(&self, path: &str) -> bool {
        self.vaulted_only.contains(path)
    }

    /// The unfinished items the goal covers, in F4's order: also those with every part held,
    /// which want no part and still have a build to pay for.
    pub fn items(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(String::as_str)
    }

    /// The weight of a reward path, `None` when the goal doesn't need it.
    pub fn weight(&self, path: &str) -> Option<f64> {
        self.weight.get(path).copied()
    }

    /// Every needed part path with its weight, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, f64)> {
        self.weight.iter().map(|(p, w)| (p.as_str(), *w))
    }

    /// The path is the last missing part of some item the goal needs.
    pub fn is_last(&self, path: &str) -> bool {
        self.last.contains(path)
    }

    fn reward_weight(&self, reward: &Reward) -> Option<f64> {
        reward.path.as_deref().and_then(|p| self.weight(p))
    }

    fn needs_any(&self, relic: &Relic) -> bool {
        relic
            .rewards
            .iter()
            .any(|r| self.reward_weight(r).is_some())
    }

    fn drops_last_part(&self, relic: &Relic) -> bool {
        relic
            .rewards
            .iter()
            .filter_map(|r| r.path.as_deref())
            .any(|p| self.last.contains(p))
    }

    fn drops_vaulted_part(&self, relic: &Relic) -> bool {
        relic
            .rewards
            .iter()
            .filter_map(|r| r.path.as_deref())
            .any(|p| self.vaulted_only.contains(p))
    }
}

/// plan.py's part weight before the started and last-part factors: `max(price or 10, 5)`, so a
/// 0p price counts as unknown.
fn price_weight(price: Option<f64>) -> f64 {
    price.filter(|p| *p > 0.0).unwrap_or(10.0).max(5.0)
}

/// G3's pick: the item of `kind` with the fewest expected runs (see [`Goal::NextOfType`]).
fn next_of_type<'a>(
    needs: &'a [NeededItem],
    kind: &str,
    relics: &[Relic],
) -> Option<&'a NeededItem> {
    let best = best_open_chance(relics);
    let of_kind = || needs.iter().filter(|i| i.kind == kind);
    of_kind()
        .filter_map(|i| runs_with(&best, i).map(|r| (r, i)))
        // min_by keeps the first of equal elements: F4's order on ties. The runs are compared on
        // the order key's grid, so summing the same parts in another order is still a tie.
        .min_by(|a, b| order_key(a.0).cmp(&order_key(b.0)))
        .map(|(_, i)| i)
        // No item of the kind has an estimate: they all rank last, in F4's order.
        .or_else(|| of_kind().next())
}

/// Best Intact chance (0–1) per reward path among unvaulted relics.
fn best_open_chance(relics: &[Relic]) -> HashMap<&str, f64> {
    let mut best: HashMap<&str, f64> = HashMap::new();
    for relic in relics.iter().filter(|r| !r.vaulted) {
        for reward in &relic.rewards {
            if let Some(path) = reward.path.as_deref() {
                let c = best.entry(path).or_insert(0.0);
                *c = c.max(reward.chances[0] / 100.0);
            }
        }
    }
    best
}

fn runs_with(best: &HashMap<&str, f64>, item: &NeededItem) -> Option<f64> {
    item.missing.iter().try_fold(0.0, |sum, part| {
        let chance = part
            .held_as
            .iter()
            .filter_map(|p| best.get(p.as_str()).copied())
            .fold(0.0, f64::max);
        (chance > 0.0).then(|| sum + f64::from(part.copies) / chance)
    })
}

/// G3's estimate: expected relic runs to finish `item`, summing missing copies ÷ the best Intact
/// chance of an unvaulted relic per part. `None` (unknown, never 0) when a part has no such
/// relic.
pub fn expected_runs(item: &NeededItem, relics: &[Relic]) -> Option<f64> {
    runs_with(&best_open_chance(relics), item)
}

/// What one relic is worth to a goal at each refinement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RelicValue {
    /// Summed chance (0–1) of a needed part.
    pub chance: [f64; 4],
    /// Under [`Scoring::Chance`] exactly `chance`; under [`Scoring::Weighted`] the summed
    /// chance × weight, unbounded.
    pub score: [f64; 4],
}

/// Expected plat per run at each refinement, over every reward with a known price (plan.py's
/// `ev`).
pub fn expected_plat(relic: &Relic, prices: &Prices) -> [f64; 4] {
    let mut ev = [0.0; 4];
    for (i, slot) in ev.iter_mut().enumerate() {
        for reward in &relic.rewards {
            if let Some(p) = reward.path.as_deref().and_then(|p| prices.get(p)) {
                *slot += reward.chances[i] / 100.0 * p;
            }
        }
    }
    ev
}

/// The value [`plan`] ranks by, for one relic and goal.
pub fn relic_value(relic: &Relic, wants: &Wants) -> RelicValue {
    let mut v = RelicValue {
        chance: [0.0; 4],
        score: [0.0; 4],
    };
    let mut weighted = false;
    for i in 0..4 {
        // Summed in percent, then divided, as plan.py does, so rounded percentages agree.
        let mut pct = 0.0;
        for reward in &relic.rewards {
            let c = reward.chances[i];
            if let Some(w) = wants.reward_weight(reward) {
                pct += c;
                v.score[i] += c / 100.0 * w;
                weighted |= w != 1.0;
            }
        }
        v.chance[i] = pct / 100.0;
    }
    if !weighted {
        // Chance scoring: the score is exactly the chance.
        v.score = v.chance;
    }
    v
}

/// The sort key for a score, chance or gain: the value on a fixed 1e-9 grid. Summation noise
/// (~1e-15) lands in one bucket, and equal buckets are an equivalence relation, so sorts stay a
/// total order. An "|a − b| < ε means equal" rule is not transitive. duo-planner (F16) uses the
/// same key, so its empty-partner ranking equals this one.
pub fn order_key(x: f64) -> i64 {
    (x * 1e9).round() as i64
}

/// Descending order on [`order_key`].
fn desc(a: f64, b: f64) -> Ordering {
    order_key(b).cmp(&order_key(a))
}

fn rarity(intact_pct: f64) -> Rarity {
    // From the Intact chance, as plan.py: WFCD's own labels are unreliable.
    if intact_pct >= 20.0 {
        Rarity::Common
    } else if intact_pct >= 10.0 {
        Rarity::Uncommon
    } else {
        Rarity::Rare
    }
}

/// A relic's drops, most common first, including drops outside the current goal.
pub fn reward_views(relic: &Relic, wants: &Wants) -> Vec<RewardView> {
    let mut views: Vec<RewardView> = relic
        .rewards
        .iter()
        .map(|r| RewardView {
            path: r.path.clone(),
            name: r.name.clone(),
            rarity: rarity(r.chances[0]),
            chances: r.chances.map(|c| c / 100.0),
            needed: wants.reward_weight(r).is_some(),
            last_part: r.path.as_deref().is_some_and(|p| wants.is_last(p)),
            vaulted_only: r.path.as_deref().is_some_and(|p| wants.is_vaulted_only(p)),
        })
        .collect();
    views.sort_by(|a, b| desc(a.chances[0], b.chances[0]));
    views
}

/// Rank held relics, list relics to farm and plan refinement.
pub fn plan(
    relics: &[Relic],
    wants: &Wants,
    held: &Held,
    void_traces: Option<u32>,
    prices: &Prices,
) -> RelicPlan {
    let mut ranked = Vec::new();
    let mut vaulted_part = Vec::new();
    let mut farm = Vec::new();
    for relic in relics.iter().filter(|r| wants.needs_any(r)) {
        let counts = held.get(&relic.path).copied().unwrap_or_default();
        let v = relic_value(relic, wants);
        if !relic.vaulted {
            farm.push(FarmRelic {
                path: relic.path.clone(),
                name: relic.name.clone(),
                chance: v.chance[0],
                score: v.score[0],
                held: counts.iter().sum(),
                location: relic.locations.first().map(|l| l.location.clone()),
            });
        }
        if counts.iter().all(|c| *c == 0) {
            continue;
        }
        // Deviation from plan.py (which runs Radiant whenever one is held): run the held
        // refinement that scores best; on a tie, the cheaper one.
        let use_refinement = best_held(&v.score, &counts);
        vaulted_part.push(wants.drops_vaulted_part(relic));
        ranked.push(RankedRelic {
            path: relic.path.clone(),
            name: relic.name.clone(),
            vaulted: relic.vaulted,
            held: counts,
            use_refinement,
            run_refinement: use_refinement,
            chance: v.chance,
            score: v.score,
            expected_plat: expected_plat(relic, prices),
            radshare: 1.0 - (1.0 - v.chance[3]).powi(4),
            last_part: wants.drops_last_part(relic),
            rewards: reward_views(relic, wants),
        });
    }
    let (refining, after) = trace_plan(&ranked, &vaulted_part, void_traces);
    for (r, counts) in ranked.iter_mut().zip(after) {
        r.run_refinement = best_held(&r.score, &counts);
    }
    // By the value at the refinement it is run at, refined relics after refining (relics.py).
    ranked.sort_by(|a, b| {
        let (i, j) = (a.run_refinement.index(), b.run_refinement.index());
        desc(a.score[i], b.score[j])
            .then(desc(a.chance[i], b.chance[j]))
            .then(a.name.cmp(&b.name))
    });
    farm.sort_by(|a, b| {
        desc(a.score, b.score)
            .then(desc(a.chance, b.chance))
            .then(a.name.cmp(&b.name))
    });
    RelicPlan {
        ranked,
        farm,
        refining,
    }
}

/// The held refinement with the best score; on a tie, the cheaper one.
fn best_held(score: &[f64; 4], counts: &[u32; 4]) -> Refinement {
    Refinement::ALL
        .into_iter()
        .filter(|r| counts[r.index()] > 0)
        .reduce(|best, r| {
            if desc(score[r.index()], score[best.index()]) == Ordering::Less {
                r
            } else {
                best
            }
        })
        .unwrap_or(Refinement::Intact)
}

/// One refinement step for one copy.
struct Step {
    to: Refinement,
    cost: u32,
    gain: f64,
}

impl Step {
    fn per_trace(&self) -> f64 {
        self.gain / f64::from(self.cost)
    }
}

/// The step up from `from` with the best chance gained per trace (the spec's rule, in both
/// scoring modes); on a tie, the higher target (the bigger gain). `None` when no step raises the
/// chance of a needed part.
fn best_step(chance: &[f64; 4], from: Refinement) -> Option<Step> {
    Refinement::ALL
        .into_iter()
        .filter(|to| *to > from)
        .map(|to| Step {
            to,
            cost: to.traces_from_intact() - from.traces_from_intact(),
            gain: chance[to.index()] - chance[from.index()],
        })
        .filter(|s| s.gain > EPS)
        .min_by(|a, b| desc(a.per_trace(), b.per_trace()).then(desc(a.gain, b.gain)))
}

/// Greedy Void Trace plan, as relics.py: every held stack (relic and refinement) gets its best
/// step. Copies of relics that drop a (V) part go first (they are the only source left), then the
/// best gain per trace, then by name. Each copy is refined once, in that order, while its step
/// fits the traces left. Returns the plan and, per ranked relic, the copies held after it.
fn trace_plan(
    ranked: &[RankedRelic],
    vaulted_part: &[bool],
    void_traces: Option<u32>,
) -> (TracePlan, Vec<[u32; 4]>) {
    struct Candidate<'a> {
        relic: usize,
        from: Refinement,
        step: Step,
        copies: u32,
        name: &'a str,
    }
    let mut candidates: Vec<Candidate> = Vec::new();
    for (i, r) in ranked.iter().enumerate() {
        for from in Refinement::ALL {
            let copies = r.held[from.index()];
            if copies == 0 {
                continue;
            }
            if let Some(step) = best_step(&r.chance, from) {
                candidates.push(Candidate {
                    relic: i,
                    from,
                    step,
                    copies,
                    name: &r.name,
                });
            }
        }
    }
    candidates.sort_by(|a, b| {
        vaulted_part[b.relic]
            .cmp(&vaulted_part[a.relic])
            .then(desc(a.step.per_trace(), b.step.per_trace()))
            .then(a.name.cmp(b.name))
            .then(a.from.cmp(&b.from))
    });

    let mut left = void_traces.unwrap_or(0);
    let mut after: Vec<[u32; 4]> = ranked.iter().map(|r| r.held).collect();
    // Refined stacks: (greedy position, relic, from, to, copies).
    let mut refined = Vec::new();
    for (pos, c) in candidates.iter().enumerate() {
        let n = c.copies.min(left / c.step.cost);
        if n == 0 {
            continue;
        }
        left -= n * c.step.cost;
        after[c.relic][c.from.index()] -= n;
        after[c.relic][c.step.to.index()] += n;
        refined.push((pos, c.relic, c.from, c.step.to, n));
    }

    let row = |i: usize, verdict, from: Refinement, to: Option<Refinement>, copies, traces| {
        let r = &ranked[i];
        let end = to.unwrap_or(from).index();
        RefineAdvice {
            path: r.path.clone(),
            name: r.name.clone(),
            verdict,
            from,
            to,
            copies,
            traces,
            chance_before: r.chance[from.index()],
            chance_after: r.chance[end],
            score_before: r.score[from.index()],
            score_after: r.score[end],
            vaulted_part: vaulted_part[i],
        }
    };
    let mut advice: Vec<RefineAdvice> = refined
        .iter()
        .map(|&(_, i, from, to, n)| {
            let cost = to.traces_from_intact() - from.traces_from_intact();
            row(i, Verdict::Refine, from, Some(to), n, n * cost)
        })
        .collect();
    // Stacks with nothing refined: later ((V) first, best gain per trace), then no; by name.
    let mut rest: Vec<(u8, bool, f64, RefineAdvice)> = Vec::new();
    for (i, r) in ranked.iter().enumerate() {
        for from in Refinement::ALL {
            if r.held[from.index()] == 0 || refined.iter().any(|&(_, j, f, ..)| j == i && f == from)
            {
                continue;
            }
            match best_step(&r.chance, from) {
                Some(step) => rest.push((
                    1,
                    !vaulted_part[i],
                    step.per_trace(),
                    row(i, Verdict::Later, from, Some(step.to), 0, step.cost),
                )),
                None => rest.push((2, false, 0.0, row(i, Verdict::No, from, None, 0, 0))),
            }
        }
    }
    rest.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.cmp(&b.1))
            .then(desc(a.2, b.2))
            .then(a.3.name.cmp(&b.3.name))
            .then(a.3.from.cmp(&b.3.from))
    });
    advice.extend(rest.into_iter().map(|(.., a)| a));
    let plan = TracePlan {
        traces_held: void_traces,
        traces_planned: void_traces.unwrap_or(0) - left,
        advice,
    };
    (plan, after)
}

/// What squadmates' relics drop for you. `equipped` is (Intact relic path, refinement).
/// Shown on the picker card only; [`plan`] never sees them (review note 3).
pub fn squad(
    relics: &[Relic],
    wants: &Wants,
    equipped: &[(String, Refinement)],
) -> Vec<SquadRelic> {
    let by_path: HashMap<&str, &Relic> = relics.iter().map(|r| (r.path.as_str(), r)).collect();
    equipped
        .iter()
        .filter_map(|(path, refinement)| {
            let relic = by_path.get(path.as_str())?;
            let i = refinement.index();
            let weight = |v: &RewardView| v.path.as_deref().and_then(|p| wants.weight(p));
            let mut needed: Vec<RewardView> = reward_views(relic, wants)
                .into_iter()
                .filter(|v| v.needed)
                .collect();
            // Highest weight first; the stable sort keeps the Intact-chance order on ties.
            needed.sort_by(|a, b| desc(weight(a).unwrap_or(0.0), weight(b).unwrap_or(0.0)));
            let chance = relic
                .rewards
                .iter()
                .filter(|r| wants.reward_weight(r).is_some())
                .map(|r| r.chances[i])
                .sum::<f64>()
                / 100.0;
            Some(SquadRelic {
                path: relic.path.clone(),
                name: relic.name.clone(),
                refinement: *refinement,
                needed,
                chance,
            })
        })
        .collect()
}
