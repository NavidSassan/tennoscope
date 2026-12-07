//! F17: wishlist mode (G5) and max value per run (G4).
//!
//! The goal list is F3's prioritised list. G1–G3 are one-entry lists; the wishlist is the same
//! list with more entries, walked in order, with G1 (game completion) as the fallback once the
//! list runs dry. G4 is the `MaxValue` goal: a relic is worth the plat, ducats or both it pays per
//! run, in the currency F3's economy setting (shared with F13's sell list) selects.
//!
//! Apart from [`sync_goals`], which prunes F3's planner file, the crate is pure: callers hand it the relic table, held copies, one set of part weights per
//! goal (F5's `Wants`), prices and ducat values, all keyed by item path.
#![forbid(unsafe_code)]

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::Serialize;

// ---- Goals and settings: F3's planner state ------------------------------------------------------

/// The stored goal list and the economy setting, as F3 keeps them. `Economy` is the setting F13's
/// sell list reads too, so G4 and the sell list always agree on the currency.
pub use planner_state::{
    Economy, GearType, Goal, GoalEntry, GoalId, PlannerError, PlannerState, Scoring,
};

// ---- Engines: F4 (completion), F5 (relic-planner), F13 (economy) ------------------------------

/// F4's per-item state: a target is finished once it is `Built` or `Mastered`.
pub use completion::State as ItemState;
/// plan.py's rule of thumb (plan.py:1303), shared with F13's sell list: at 10 ducats per plat or
/// more, Baro beats the market.
pub use economy::DUCATS_PER_PLAT;
/// F5's relic table, held copies (keyed by Intact relic path) and plat per part path.
pub use relic_planner::{Held, NeededItem, Prices, Refinement, Relic, Reward};
/// Ducats per part path.
pub type Ducats = HashMap<String, u32>;

// ---- G5: the goal list ---------------------------------------------------------------------------

/// The goal list as the planner walks it.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// The goals still open, in priority order, ending in `Completion`.
    pub goals: Vec<Goal>,
    /// Targets that are built or mastered, which [`sync_goals`] removes from the stored list.
    pub finished: Vec<GoalId>,
    /// Whether `Completion` was added because the stored list lacks it.
    pub fallback: bool,
}

/// Walks the stored list: drops finished targets and puts G1 last, as the fallback.
///
/// G1 always moves to the end, even when the stored list has it first. F3's default list is
/// `[Completion]` and new goals are appended after it, so a G1 left in place would claim every
/// missing part before any pinned goal could. A target counts as finished once it is built or
/// mastered; one still in the Foundry stays, so the list never forgets an item whose build could
/// yet be cancelled. A target the account model does not know (`None`) stays too: dropping it
/// would lose the player's entry on a stale catalog.
pub fn resolve(list: &[GoalEntry], state: impl Fn(&str) -> Option<ItemState>) -> Resolved {
    let mut goals = Vec::with_capacity(list.len() + 1);
    let mut finished = Vec::new();
    for entry in list {
        if let Goal::Target { item } = &entry.goal
            && matches!(
                state(item.as_str()),
                Some(ItemState::Built | ItemState::Mastered)
            )
        {
            finished.push(entry.id);
            continue;
        }
        if entry.goal != Goal::Completion {
            goals.push(entry.goal.clone());
        }
    }
    let fallback = !list.iter().any(|e| e.goal == Goal::Completion);
    goals.push(Goal::Completion);
    Resolved {
        goals,
        finished,
        fallback,
    }
}

/// Resolves the stored list and removes its finished targets from the planner file, so a
/// finished target leaves the list for good (F17: "a finished target leaves the list").
///
/// F3 refuses to remove the last goal. When a finished target is the only one left, G1 is added
/// first, which is what [`resolve`] already plans for, so the stored list and the plan agree.
pub fn sync_goals(
    state: &mut PlannerState,
    item_state: impl Fn(&str) -> Option<ItemState>,
) -> Result<Resolved, PlannerError> {
    let resolved = resolve(&state.goals()?, item_state);
    for id in &resolved.finished {
        match state.remove_goal(*id) {
            Ok(_) => {}
            Err(PlannerError::LastGoal) => {
                state.add_goal(Goal::Completion)?;
                state.remove_goal(*id)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(resolved)
}

// ---- G4 and the wishlist ranking ---------------------------------------------------------------

/// What one goal values.
#[derive(Clone, Debug, PartialEq)]
pub enum Want {
    /// Part weights by path, from F5's `Wants::iter()` for that goal.
    Parts(HashMap<String, f64>),
    /// G4: the value per run.
    Value,
}

/// The string F5 matches `NeededItem::kind` against for G3. Whoever builds `NeededItem`s must
/// set `kind` with this, so a stored `NextOfType` goal finds its items.
pub fn gear_kind(gear: GearType) -> &'static str {
    // F3's own spelling (its wire and stored form), written out because F3 keeps `as_str` private.
    match gear {
        GearType::Warframe => "warframe",
        GearType::Primary => "primary",
        GearType::Secondary => "secondary",
        GearType::Melee => "melee",
        GearType::Archgun => "archgun",
        GearType::Archmelee => "archmelee",
        GearType::Archwing => "archwing",
        GearType::Pet => "pet",
        GearType::Sentinel => "sentinel",
        GearType::Misc => "misc",
    }
}

/// One [`Want`] per resolved goal, in the same order, so a [`WishRelic`]'s `scores[i]` and
/// `serves` index `goals`. Part goals take F5's weights for that goal under the scoring setting,
/// which keeps plat-weighted scoring an option within each goal (review-notes).
pub fn wants(
    goals: &[Goal],
    needs: &[NeededItem],
    scoring: Scoring,
    prices: &Prices,
    relics: &[Relic],
) -> Vec<Want> {
    let scoring = match scoring {
        Scoring::Chance => relic_planner::Scoring::Chance,
        Scoring::Weighted => relic_planner::Scoring::Weighted,
    };
    goals
        .iter()
        .map(|goal| {
            let goal = match goal {
                Goal::MaxValue => return Want::Value,
                Goal::Completion => relic_planner::Goal::Completion,
                Goal::Target { item } => relic_planner::Goal::Target(item.as_str().to_owned()),
                Goal::NextOfType { gear } => {
                    relic_planner::Goal::NextOfType(gear_kind(*gear).to_owned())
                }
            };
            let weights = relic_planner::Wants::new(needs, &goal, scoring, prices, relics);
            Want::Parts(weights.iter().map(|(p, w)| (p.to_owned(), w)).collect())
        })
        .collect()
}

/// The price tables G4 reads.
#[derive(Clone, Copy, Debug)]
pub struct Values<'a> {
    pub prices: &'a Prices,
    pub ducats: &'a Ducats,
    pub economy: Economy,
}

/// Expected plat, ducats and value per run, at each refinement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunValue {
    pub plat: [f64; 4],
    pub ducats: [f64; 4],
    /// Plat-equivalent under the economy setting; ducats in `Ducats` mode.
    pub value: [f64; 4],
}

/// One reward's worth under the economy setting. Unknown prices and ducats count as 0, as
/// plan.py's `price.get(nm) or 0` does.
pub fn reward_value(path: &str, values: &Values<'_>) -> f64 {
    let plat = values.prices.get(path).copied().unwrap_or(0.0);
    let ducats = f64::from(values.ducats.get(path).copied().unwrap_or(0));
    match values.economy {
        Economy::Platinum => plat,
        Economy::Ducats => ducats,
        // F13's verdict: at DUCATS_PER_PLAT or more the part goes to Baro, so it is worth its
        // ducats there; otherwise its market price.
        Economy::Both => plat.max(ducats / DUCATS_PER_PLAT),
    }
}

/// Expected plat, ducats and value of one run of a relic (plan.py:720's `ev`, extended to ducats).
pub fn run_value(relic: &Relic, values: &Values<'_>) -> RunValue {
    let mut out = RunValue::default();
    for reward in &relic.rewards {
        let Some(path) = &reward.path else { continue };
        let plat = values.prices.get(path).copied().unwrap_or(0.0);
        let ducats = f64::from(values.ducats.get(path).copied().unwrap_or(0));
        let worth = reward_value(path, values);
        for (i, chance) in reward.chances.iter().enumerate() {
            let p = chance / 100.0;
            out.plat[i] += p * plat;
            out.ducats[i] += p * ducats;
            out.value[i] += p * worth;
        }
    }
    out
}

/// A held relic ranked for the whole goal list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WishRelic {
    pub path: String,
    pub name: String,
    pub vaulted: bool,
    pub held: [u32; 4],
    /// The held refinement that serves the list best.
    #[serde(rename = "use", serialize_with = "refinement_wire")]
    pub use_refinement: Refinement,
    /// Index into the resolved goals of the first goal this relic advances.
    pub serves: usize,
    /// Per goal, at `use`.
    pub scores: Vec<f64>,
    pub plat: [f64; 4],
    pub ducats: [f64; 4],
    pub value: [f64; 4],
}

/// Ranks held relics for the goal list: by the first goal's score, ties broken by the next goal
/// and so on. Relics that advance no goal are left out.
///
/// A part wanted by several goals counts only for the highest one, so a relic is never ranked
/// up twice for one drop. The same holds for G4: a part an earlier goal keeps is not sold, so it
/// adds no value per run.
pub fn rank(relics: &[Relic], held: &Held, wants: &[Want], values: &Values<'_>) -> Vec<WishRelic> {
    // The goal that claims each part path: the first one listing it.
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (goal, want) in wants.iter().enumerate() {
        if let Want::Parts(weights) = want {
            for path in weights.keys() {
                owner.entry(path.as_str()).or_insert(goal);
            }
        }
    }

    let scores = |relic: &Relic, refinement: Refinement| -> Vec<f64> {
        let i = refinement.index();
        let mut out = vec![0.0; wants.len()];
        for reward in &relic.rewards {
            let Some(path) = reward.path.as_deref() else {
                continue;
            };
            let p = reward.chances[i] / 100.0;
            let claimed = owner.get(path).copied();
            for (goal, want) in wants.iter().enumerate() {
                let worth = match want {
                    Want::Parts(weights) if claimed == Some(goal) => weights[path],
                    Want::Parts(_) => continue,
                    Want::Value if claimed.is_some_and(|c| c < goal) => continue,
                    Want::Value => reward_value(path, values),
                };
                out[goal] += p * worth;
            }
        }
        out
    };

    let mut ranked: Vec<WishRelic> = relics
        .iter()
        .filter_map(|relic| {
            let counts = held.get(&relic.path).copied()?;
            // The best held refinement. On a tie `max_by` keeps the last candidate, and the
            // walk runs Radiant down to Intact, so the copy that cost fewer traces wins.
            let (use_refinement, best) = Refinement::ALL
                .into_iter()
                .rev()
                .filter(|r| counts[r.index()] > 0)
                .map(|r| (r, scores(relic, r)))
                .max_by(|a, b| lex(&a.1, &b.1))?;
            let serves = best.iter().position(|s| *s > 0.0)?;
            let run = run_value(relic, values);
            Some(WishRelic {
                path: relic.path.clone(),
                name: relic.name.clone(),
                vaulted: relic.vaulted,
                held: counts,
                use_refinement,
                serves,
                scores: best,
                plat: run.plat,
                ducats: run.ducats,
                value: run.value,
            })
        })
        .collect();
    ranked.sort_by(|a, b| lex(&b.scores, &a.scores).then_with(|| a.name.cmp(&b.name)));
    ranked
}

/// Compares score vectors goal by goal, the first goal deciding.
///
/// Scores are compared as integers at [`SCORE_STEP`]: the same drops summed in another order
/// differ in the last bits (0.43340000000000006 against 0.4334), and comparing the raw floats
/// would let that noise outrank a real difference on the next goal. Rounding each score to a key
/// keeps the order transitive, which an epsilon comparison would not.
fn lex(a: &[f64], b: &[f64]) -> Ordering {
    a.iter()
        .zip(b)
        .map(|(x, y)| key(*x).cmp(&key(*y)))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// The comparison step for scores. Drop chances come in hundredths of a percent (1e-4 as a
/// probability) and weights are at least 1, so any real difference is far coarser than this.
const SCORE_STEP: f64 = 1e-7;

fn key(score: f64) -> i64 {
    // `as` saturates, and scores are finite sums of finite products.
    (score / SCORE_STEP).round() as i64
}

/// F7's wire name for a refinement; F5's `Refinement` carries no serde of its own.
fn refinement_wire<S: serde::Serializer>(
    refinement: &Refinement,
    out: S,
) -> Result<S::Ok, S::Error> {
    out.serialize_str(match refinement {
        Refinement::Intact => "intact",
        Refinement::Exceptional => "exceptional",
        Refinement::Flawless => "flawless",
        Refinement::Radiant => "radiant",
    })
}

// ---- The Planner tab's wishlist section --------------------------------------------------------

/// What the plan reads, all keyed by item path. The app builds these once per view (F7's
/// `AppCore::plan_inputs`), so the wishlist and F5's single-goal ranking see the same data.
#[derive(Clone, Copy, Debug)]
pub struct PlanData<'a> {
    /// F4's missing items, in F4's order.
    pub needs: &'a [NeededItem],
    pub relics: &'a [Relic],
    pub held: &'a Held,
    pub prices: &'a Prices,
    pub ducats: &'a Ducats,
}

/// The Planner tab's wishlist section.
#[derive(Clone, Debug, Default, Serialize)]
pub struct WishlistView {
    /// False until the plan's inputs exist (no planner file, no sync, no catalog).
    pub available: bool,
    /// The tab shows this ranking instead of F5's single-goal one: the list has more than G1 alone.
    pub active: bool,
    /// Targets that are built or mastered; the next sync removes them from the stored list.
    pub finished: Vec<GoalId>,
    /// G1 was added because the stored list lacks it.
    pub fallback: bool,
    /// The goals as planned, G1 last; `WishRelic::serves` and `scores` index this.
    pub goals: Vec<Goal>,
    pub relics: Vec<WishRelic>,
}

/// The wishlist section for the stored list and settings: resolve the list, weigh each goal with
/// F5 under the scoring setting, and rank the held relics, valuing G4 in the economy setting.
pub fn view(
    list: &[GoalEntry],
    settings: &planner_state::Settings,
    data: &PlanData<'_>,
    item_state: impl Fn(&str) -> Option<ItemState>,
) -> WishlistView {
    let resolved = resolve(list, item_state);
    let wants = wants(
        &resolved.goals,
        data.needs,
        settings.scoring,
        data.prices,
        data.relics,
    );
    let values = Values {
        prices: data.prices,
        ducats: data.ducats,
        economy: settings.economy,
    };
    WishlistView {
        available: true,
        // `resolve` always ends in G1, so one goal means G1 alone: F5's own view is the same plan.
        active: resolved.goals.len() > 1,
        relics: rank(data.relics, data.held, &wants, &values),
        finished: resolved.finished,
        fallback: resolved.fallback,
        goals: resolved.goals,
    }
}
