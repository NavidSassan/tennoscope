//! The overlay card for each screen context, ported from `wf-overlay.py`'s `Director`.
//!
//! [`Director`] turns EE.log events and [`State`] plus the planner's [`Plan`] into at most one
//! [`Card`]. It is pure: every method takes `now` (unix seconds live, log seconds in replays).
//!
//! New against the Python reference:
//! - O2: on the reward screen, the best of the four cards for the goal ([`best_reward`]), once the
//!   card names are known ([`Director::set_reward_cards`], from TennoScope's reward recognition).
//! - O3: after a reward screen closes, the next relic to run for the fissure's era.
//! - The Orbiter's NOW line counts F8's entries down locally from their expiry.
//!
//! [`Plan`] reads `summary.json`'s shape, so the Python planner's output and, once F5, F8 and F10
//! are merged, an adapter from their types feed the same cards.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::eelog::{
    Context, Era, Event, EventKind, Location, MissionKind, ProjectedRelic, Refinement, State,
};

/// Never show a picker card longer than this (the game's timer is 20 s).
pub const PICKER_MAX: f64 = 60.0;
/// The chosen relic's rewards after a confirm, also after the picker closes (the game often closes
/// it 0.1 s after the confirm, inside the same poll).
pub const EQUIP_VIEW: f64 = 6.0;
pub const LOADING_MAX: f64 = 60.0;
pub const ORBITER_SHOW: f64 = 12.0;
/// After an inventory sync, wait this long for the planner to refresh before showing old data.
pub const ORBITER_WAIT: f64 = 90.0;
pub const FOUNDRY_SHOW: f64 = 20.0;
pub const MISSION_SHOW: f64 = 10.0;
/// The planner's snapshot counts as fresh this long after the DB went quiet.
pub const SYNC_QUIET: f64 = 20.0;
/// Reward card names published while no reward screen shows are kept this long: recognition can
/// publish before the log's screen-open line is read. The game's reward screen lasts 15 s.
pub const REWARD_CARDS_HOLD: f64 = 20.0;
/// A squad countdown digit counts as live this long (the load follows ~1.2 s after "1").
pub const COUNTDOWN_HOLD: f64 = 7.0;

const CINEMATIC: &str = "/Lotus/Types/Game/InputFilters/LotusCinematicInputFilter";
const TENNO_FILTER: &str = "/Lotus/Types/Player/TennoInputFilter";

pub const GOLD: &str = "#d9b45a";
pub const DIM: &str = "#9aa3b2";
pub const GREEN: &str = "#6fd39a";

// --- the planner's input --------------------------------------------------------------------

/// What the planner knows, in `summary.json`'s shape. Every field is optional.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Plan {
    /// Unix seconds of the inventory snapshot this plan was computed from.
    pub synced: Option<f64>,
    /// Every owned relic, best first.
    pub relics: Vec<PlanRelic>,
    /// Relic name -> the parts it drops that the goal needs (catalog-only relics included).
    pub need_relics: BTreeMap<String, Vec<String>>,
    /// Projection path stem (`T4VoidProjectionLimboPrimeA`) -> relic name.
    pub relic_names: BTreeMap<String, String>,
    pub parts: BTreeMap<String, PartInfo>,
    /// First goal served by each drop path; value only when that goal is G4.
    #[serde(skip)]
    pub reward_priorities: BTreeMap<String, (usize, Option<f64>)>,
    pub void_traces: Option<u32>,
    pub traces_to_radiant: Option<u32>,
    /// The relics carry F5's refining advice (`PlanRelic::refine`), so the cards give that and
    /// no rule of their own. False for the Python planner's plan, which has none.
    pub refine_known: bool,
    /// F8's ranked entries. When given (even empty), they are the NOW line; `today` is only for
    /// a plan that has no `now` at all (the Python planner's).
    pub now: Option<Vec<NowLine>>,
    /// Pre-formatted world-state lines (the Python planner's `today`).
    pub today: Vec<String>,
    /// The live planner shares this view with the Foundry tab. Legacy summaries have no timers.
    #[serde(skip)]
    pub foundry: Option<foundry::FoundryView>,
    pub ready_now: Vec<String>,
    pub ready_blocked: Vec<String>,
    pub closest: Vec<Closest>,
    pub crack: Vec<Crack>,
    pub level: Vec<String>,
    pub mastery: Option<Mastery>,
    pub delta_session: Option<Delta>,
    pub delta_last: Option<Delta>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PlanRelic {
    /// "Axi C5": the era is the first word.
    pub base: String,
    pub era: String,
    /// Copies held, all refinements.
    pub n: u32,
    /// Copies held per refinement name.
    pub refs: BTreeMap<String, u32>,
    /// The refinement to run.
    #[serde(rename = "use")]
    pub use_refinement: Option<String>,
    /// Chance in percent of a needed part at the refinement to run, and at Radiant.
    pub p: f64,
    pub p_rad: f64,
    /// Display value instead of a drop chance when G4 drives this recommendation.
    pub value_per_run: Option<String>,
    pub last: bool,
    pub rewards: Vec<RewardRow>,
    /// No mission drops it any more: every copy run is one fewer for good.
    pub vaulted: bool,
    /// F5's advice for it, when refining raises its value.
    pub refine: Option<Refine>,
}

/// F5's refining advice for one relic (its trace plan's `Refine` or `Later` verdict).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Refine {
    /// The refinement to raise it to, by name.
    pub to: String,
    /// Traces for the copies refined now; for a later refine, for one copy.
    pub traces: u32,
    /// The traces held cover it now. False: better relics take the traces first, or too few.
    pub now: bool,
    /// Chance in percent of a needed part once refined.
    pub p: f64,
}

impl PlanRelic {
    /// A vaulted relic that should be refined and cannot be yet: it waits rather than being
    /// run down at a refinement that wastes it.
    fn held_back(&self) -> bool {
        self.vaulted && self.refine.as_ref().is_some_and(|refine| !refine.now)
    }
}

/// `[name, rarity, Intact %, Exceptional %, Flawless %, Radiant %]`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RewardRow(pub String, pub String, pub f64, pub f64, pub f64, pub f64);

impl RewardRow {
    pub fn chance(&self, refinement: Refinement) -> f64 {
        [self.2, self.3, self.4, self.5][refinement.index()]
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PartInfo {
    pub need: bool,
    /// Copies held; `None` when unknown (F5's plan doesn't carry holdings).
    pub have: Option<u32>,
    pub plat: Option<f64>,
    pub ducats: Option<f64>,
    /// The last missing part of its set.
    pub last: bool,
    /// The set it completes.
    #[serde(rename = "for")]
    pub for_item: Option<String>,
    pub ids: Vec<String>,
}

/// One F8 now-feed entry, counted down locally.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct NowLine {
    pub short: String,
    /// Unix seconds. F8's `Entry` serializes it as `expiresAt`: its entries load as they are.
    #[serde(alias = "expiresAt", alias = "expires_at")]
    pub expires: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Closest {
    pub name: String,
    pub missing: Vec<String>,
    pub via: Vec<Option<String>>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Crack {
    pub relic: String,
    pub p: f64,
    pub last: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Mastery {
    pub done: u32,
    pub total: u32,
    pub xp_left: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Delta {
    pub text: Option<String>,
}

// --- cards ----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    /// Top-centre.
    Top,
    /// Left edge, below the objective block.
    Left,
    /// Right edge, below the minimap's corner: beside the relic picker's grid, clear of its
    /// tabs and search box.
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    Picker,
    Equipped,
    Loading,
    Mission,
    Orbiter,
    Foundry,
    Reward,
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Plain,
    Bold,
    Dim,
    /// Something you need (green ★).
    Star,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub style: Style,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub label: String,
    pub spans: Vec<Span>,
}

impl Row {
    pub fn text(&self) -> String {
        self.spans.iter().map(|s| s.text.as_str()).collect()
    }

    /// Pango markup, escaped, in the Python overlay's colours.
    pub fn markup(&self) -> String {
        self.spans
            .iter()
            .map(|s| {
                let t = escape(&s.text);
                match s.style {
                    Style::Plain => t,
                    Style::Bold => format!("<b>{t}</b>"),
                    Style::Dim => format!("<span foreground='{DIM}'>{t}</span>"),
                    Style::Star => format!("<span foreground='{GREEN}'>{t}</span>"),
                }
            })
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub surface: Surface,
    pub kind: CardKind,
    pub title: String,
    pub rows: Vec<Row>,
}

impl Card {
    /// Plain text of a card (tests and logs).
    pub fn text(&self) -> String {
        let mut out = self.title.clone();
        for row in &self.rows {
            out.push_str(&format!("\n  {:<10} {}", row.label, row.text()));
        }
        out
    }

    pub fn row(&self, label: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.label == label)
    }
}

pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&#39;")
}

/// A tiny builder, so card code reads like the Python markup it ports.
#[derive(Default)]
struct Line(Vec<Span>);

impl Line {
    fn push(mut self, style: Style, text: impl Into<String>) -> Self {
        let text = text.into();
        if !text.is_empty() {
            self.0.push(Span { style, text });
        }
        self
    }
    fn plain(self, t: impl Into<String>) -> Self {
        self.push(Style::Plain, t)
    }
    fn bold(self, t: impl Into<String>) -> Self {
        self.push(Style::Bold, t)
    }
    fn dim(self, t: impl Into<String>) -> Self {
        self.push(Style::Dim, t)
    }
    fn star(self, t: impl Into<String>) -> Self {
        self.push(Style::Star, t)
    }
    fn extend(mut self, other: Line) -> Self {
        self.0.extend(other.0);
        self
    }
    fn row(self, label: &str) -> Row {
        Row {
            label: label.to_owned(),
            spans: self.0,
        }
    }
}

fn names_list(names: &[String], n: usize) -> Line {
    let line = Line::default().plain(names.iter().take(n).cloned().collect::<Vec<_>>().join(", "));
    if names.len() > n {
        line.dim(format!(" +{}", names.len() - n))
    } else {
        line
    }
}

fn pct(x: f64) -> String {
    format!("{}%", (x * 100.0).round() / 100.0)
}

fn short_xp(x: u64) -> String {
    if x >= 1_000_000 {
        format!("{:.2}M", x as f64 / 1e6)
    } else if x >= 1000 {
        format!("{:.0}k", x as f64 / 1e3)
    } else {
        x.to_string()
    }
}

/// `MT_SURVIVAL` -> `Survival`.
fn pretty_type(mission_type: &str) -> String {
    mission_type
        .trim_start_matches("MT_")
        .split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let lower = w.to_ascii_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn faction(code: &str) -> Option<&'static str> {
    Some(match code {
        "FC_GRINEER" => "Grineer",
        "FC_CORPUS" => "Corpus",
        "FC_INFESTATION" => "Infested",
        "FC_OROKIN" => "Orokin",
        "FC_CORRUPTED" => "Corrupted",
        "FC_SENTIENT" => "Sentient",
        "FC_NARMER" => "Narmer",
        "FC_MITW" => "Murmur",
        "FC_SCALDRA" => "Scaldra",
        "FC_TECHROT" => "Techrot",
        "FC_CRYSTALLINE" => "Anarch",
        _ => return None,
    })
}

/// The era named in a mission display name such as "Mot (Void) - Axi Fissure".
fn era_in_display(display: &str) -> Option<Era> {
    if !(display.contains("Fissure") || display.contains("Storm")) {
        return None;
    }
    display
        .split(|c: char| !c.is_ascii_alphanumeric())
        .find_map(Era::from_word)
}

/// "3h 20m", "41m", or "ending".
pub fn time_left(expires: i64, now: f64) -> String {
    let left = expires - now as i64;
    if left < 60 {
        return "ending".to_owned();
    }
    let (d, h, m) = (left / 86_400, left % 86_400 / 3600, left % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{m}m")
    }
}

// --- O2: the best reward card for the goal --------------------------------------------------

/// One reward card on screen: its display name as TennoScope's reward recognition read it, and
/// the catalog paths that name resolves to (empty when the catalog doesn't know it).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RewardCard {
    pub name: String,
    pub paths: Vec<String>,
}

impl RewardCard {
    /// A card from its display name and every catalog path with that name. Paths that are not
    /// one part (the same path, or its `…Component`/`…Blueprint` sibling) make the name
    /// ambiguous: the card keeps no paths and stays unknown to O2.
    pub fn resolved(name: impl Into<String>, mut paths: Vec<String>) -> Self {
        paths.sort();
        paths.dedup();
        let one_part = paths
            .first()
            .is_some_and(|first| paths.iter().all(|p| path_aliases(first).contains(p)));
        if !one_part {
            paths.clear();
        }
        Self {
            name: name.into(),
            paths,
        }
    }
}

/// A part path and its `…Component`/`…Blueprint` sibling: a relic drops the blueprint, the plan
/// may list either.
fn path_aliases(path: &str) -> [String; 2] {
    let other = if let Some(stem) = path.strip_suffix("Component") {
        format!("{stem}Blueprint")
    } else if let Some(stem) = path.strip_suffix("Blueprint") {
        format!("{stem}Component")
    } else {
        path.to_owned()
    };
    [path.to_owned(), other]
}

/// The plan's part a reward card is, joined on catalog paths (`PartInfo.ids`), never on the
/// display name. `None` when no plan part matches, or when the card's paths match more than one
/// (an ambiguous name stays unknown).
pub fn reward_part<'a>(plan: &'a Plan, card: &RewardCard) -> Option<&'a PartInfo> {
    let wanted: Vec<String> = card.paths.iter().flat_map(|p| path_aliases(p)).collect();
    let mut found: Option<&PartInfo> = None;
    for part in plan.parts.values() {
        if part.ids.iter().any(|id| wanted.contains(id)) {
            if found.is_some() {
                return None;
            }
            found = Some(part);
        }
    }
    found
}

fn reward_priority(plan: &Plan, card: &RewardCard) -> Option<(usize, Option<f64>)> {
    if plan.reward_priorities.is_empty() {
        return None;
    }
    card.paths
        .iter()
        .flat_map(|path| path_aliases(path))
        .find_map(|path| plan.reward_priorities.get(&path).copied())
}

/// First goal served wins. Within a value goal, compare the chosen currency; within a part
/// goal, prefer the last part of a set, then platinum and ducats.
pub fn best_reward(plan: &Plan, cards: &[RewardCard]) -> Option<usize> {
    let key = |i: usize, card: &RewardCard| {
        let p = reward_part(plan, card)?;
        let (goal, value) = reward_priority(plan, card).unwrap_or((usize::MAX, None));
        let rank = (
            std::cmp::Reverse(goal),
            relic_planner::order_key(value.unwrap_or(0.0)),
            p.need,
            p.need && p.last,
            (p.plat.unwrap_or(0.0) * 100.0) as i64,
            (p.ducats.unwrap_or(0.0) * 100.0) as i64,
            std::cmp::Reverse(i),
        );
        Some(rank)
    };
    cards
        .iter()
        .enumerate()
        .filter_map(|(i, card)| key(i, card).map(|k| (k, i)))
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, i)| i)
}

// --- the director ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Choice {
    name: String,
    refinement: Option<Refinement>,
}

#[derive(Clone, Debug)]
struct EquipView {
    choice: Choice,
    until: f64,
    at: Location,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TimedKind {
    Mission,
    Foundry,
}

#[derive(Clone, Debug)]
struct Timed {
    kind: TimedKind,
    until: f64,
    at: &'static [Location],
}

const HOME: &[Location] = &[Location::Orbiter, Location::Dojo, Location::Relay];
const IN_MISSION: &[Location] = &[Location::Mission];

/// Picks the one card to show. Feed it every event with the state after it, then ask [`card`].
///
/// [`card`]: Director::card
#[derive(Clone, Debug, Default)]
pub struct Director {
    plan: Plan,
    /// Whether a plan was loaded at all: without one, the plan's cards say so instead of
    /// claiming nothing is needed.
    plan_loaded: bool,
    plan_at: Option<f64>,
    relic_by_base: HashMap<String, usize>,
    /// Relic name -> copies used that the plan doesn't show yet.
    used: HashMap<String, u32>,
    used_log: Vec<(f64, String)>,
    /// Inventory syncs the plan doesn't reflect yet.
    sync_pending: Vec<f64>,
    choice: Option<Choice>,
    choice_at: Option<f64>,
    picker_at: Option<f64>,
    equip_view: Option<EquipView>,
    loading_at: Option<f64>,
    countdown_at: Option<f64>,
    timed: Option<Timed>,
    sync_at: Option<f64>,
    orbiter_until: Option<f64>,
    mission_panel_due: bool,
    /// The reward-to-picker handoff can straddle a buffered log write or an interim results UI.
    awaiting_picker: bool,
    reward_cards: Vec<RewardCard>,
    /// When the reward cards were published.
    reward_cards_at: Option<f64>,
}

impl Director {
    pub fn new(plan: Plan, plan_at: Option<f64>) -> Self {
        let mut d = Self::default();
        d.set_plan(plan, plan_at);
        d
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// A new plan (`plan_at`: when it was written, in `now` units).
    pub fn set_plan(&mut self, plan: Plan, plan_at: Option<f64>) {
        self.relic_by_base = plan
            .relics
            .iter()
            .enumerate()
            .map(|(i, r)| (r.base.clone(), i))
            .collect();
        self.plan = plan;
        self.plan_at = plan_at;
        self.plan_loaded = true;
        self.drop_uses_the_plan_counts();
        self.settle_used();
    }

    /// The relics cracked since the plan's snapshot, with when (the caller's clock): what the
    /// shell keeps across a restart.
    pub fn uses(&self) -> &[(f64, String)] {
        &self.used_log
    }

    /// Puts back the uses kept from an earlier run of the app.
    pub fn set_uses(&mut self, uses: Vec<(f64, String)>) {
        self.used_log = uses;
        self.drop_uses_the_plan_counts();
    }

    /// A relic cracked before the plan's inventory snapshot is already missing from the
    /// plan's count; subtracting it again would hide a copy that is still held.
    fn drop_uses_the_plan_counts(&mut self) {
        if let Some(synced) = self.plan.synced {
            self.used_log.retain(|(t, _)| *t > synced);
        }
        self.used.clear();
        for (_, name) in &self.used_log {
            *self.used.entry(name.clone()).or_default() += 1;
        }
    }

    /// No plan (none written yet, or unreadable): the cards that need one stay unknown.
    pub fn clear_plan(&mut self) {
        self.set_plan(Plan::default(), None);
        self.plan_loaded = false;
    }

    pub fn plan_loaded(&self) -> bool {
        self.plan_loaded
    }

    /// The reward cards on screen, from TennoScope's reward recognition (O2).
    ///
    /// Empty means a previously read screen became unreadable. Drop TAKE but keep NEXT: OCR
    /// can see the screen disappear before EE.log, and can read it again after a false miss.
    pub fn set_reward_cards(&mut self, cards: Vec<RewardCard>, now: f64) {
        if cards.is_empty() && self.reward_cards_at.is_none() {
            return;
        }
        self.reward_cards = cards;
        self.reward_cards_at = Some(now);
    }

    fn clear_reward_cards(&mut self) {
        self.reward_cards.clear();
        self.reward_cards_at = None;
    }

    /// Drop a publication older than the hold unless its screen is showing.
    fn expire_reward_cards(&mut self, st: &State, now: f64) {
        let on_screen = st.context() == Context::RewardScreen;
        if !on_screen
            && self
                .reward_cards_at
                .is_some_and(|at| now - at > REWARD_CARDS_HOLD)
        {
            self.clear_reward_cards();
        }
    }

    /// Does the plan reflect the inventory written after the sync at `sync_at`?
    fn fresh_for(&self, sync_at: f64) -> bool {
        if let Some(synced) = self.plan.synced {
            return synced >= sync_at - 5.0;
        }
        self.plan_at.is_some_and(|at| at >= sync_at + SYNC_QUIET)
    }

    /// Forget relic uses the plan already counts; uses after the covered sync stay subtracted.
    fn settle_used(&mut self) {
        let Some(covered) = self
            .sync_pending
            .iter()
            .copied()
            .filter(|t| self.fresh_for(*t))
            .reduce(f64::max)
        else {
            return;
        };
        self.sync_pending.retain(|t| *t > covered);
        self.used_log.retain(|(t, _)| *t >= covered);
        self.used.clear();
        for (_, name) in &self.used_log {
            *self.used.entry(name.clone()).or_default() += 1;
        }
    }

    /// The log was read silently (the follower's bootstrap).
    pub fn restored(&mut self, st: &State, now: f64) {
        self.picker_at = st.picker.as_ref().map(|_| now);
        self.loading_at = (st.location == Location::Loading).then_some(now);
        self.countdown_at = None;
        // A publication is kept even when the restored state shows no reward screen: the
        // restore ends at the log's size when it started, and the screen may open in lines
        // appended since, which arrive as live events next. Its close, a reset or the hold
        // still drop it.
    }

    /// The game started a new log: everything but the relic uses starts over.
    pub fn reset(&mut self) {
        let keep = (
            std::mem::take(&mut self.used),
            std::mem::take(&mut self.used_log),
            std::mem::take(&mut self.sync_pending),
        );
        let (plan, plan_at, loaded) = (
            std::mem::take(&mut self.plan),
            self.plan_at,
            self.plan_loaded,
        );
        *self = Self::new(plan, plan_at);
        self.plan_loaded = loaded;
        (self.used, self.used_log, self.sync_pending) = keep;
    }

    pub fn on_event(&mut self, ev: &Event, st: &State, now: f64) {
        match &ev.kind {
            EventKind::InventorySync => {
                self.sync_pending.push(now);
                let excess = self.sync_pending.len().saturating_sub(20);
                self.sync_pending.drain(..excess);
                self.sync_at = Some(now);
                self.orbiter_until = None;
                self.settle_used();
            }
            EventKind::PickerOpen { .. } => {
                self.picker_at = Some(now);
                self.choice = None;
                self.choice_at = None;
                self.equip_view = None;
                self.awaiting_picker = false;
                self.clear_reward_cards();
            }
            EventKind::RelicEquipped {
                name, refinement, ..
            } => {
                self.awaiting_picker = false;
                self.choice = Some(Choice {
                    name: name.clone(),
                    refinement: *refinement,
                });
                self.choice_at = Some(now);
                if st.picker.is_none() {
                    self.commit_choice(st, now);
                }
            }
            EventKind::PickerClose { .. } => {
                self.commit_choice(st, now);
                if st.location == Location::Mission {
                    self.mission_panel_due = true;
                }
            }
            EventKind::Loading { .. } | EventKind::MissionLoading { .. } => {
                self.loading_at.get_or_insert(now);
                self.equip_view = None;
                self.awaiting_picker = false;
                self.clear_reward_cards();
                self.countdown_at = None;
            }
            EventKind::Countdown { .. } => {
                self.loading_at.get_or_insert(now);
                self.equip_view = None;
                self.countdown_at = Some(now);
            }
            EventKind::CountdownCancel { .. } => {
                self.countdown_at = None;
                if st.location != Location::Loading {
                    self.loading_at = None;
                }
            }
            EventKind::Location { .. } => {
                self.equip_view = None;
                self.countdown_at = None;
                self.awaiting_picker = false;
                self.clear_reward_cards();
            }
            EventKind::MissionEnd { .. } => {
                self.equip_view = None;
                self.awaiting_picker = false;
                self.clear_reward_cards();
            }
            EventKind::RewardScreenOpen => {
                self.equip_view = None;
                // The relic the mission panel showed is spent.
                if self
                    .timed
                    .as_ref()
                    .is_some_and(|t| t.kind == TimedKind::Mission)
                {
                    self.timed = None;
                }
            }
            EventKind::RewardScreenClose { .. } => {
                self.clear_reward_cards();
                self.awaiting_picker = true;
            }
            EventKind::Context { to, .. } => {
                if *to != Context::Loading && st.countdown.is_none() {
                    self.loading_at = None;
                }
            }
            EventKind::MissionStarted { .. } => self.mission_panel_due = true,
            EventKind::InputFilter { filter } => {
                if filter == TENNO_FILTER
                    && self.mission_panel_due
                    && st.location == Location::Mission
                {
                    self.mission_panel_due = false;
                    if self.mission_card(st).is_some() {
                        self.timed = Some(Timed {
                            kind: TimedKind::Mission,
                            until: now + MISSION_SHOW,
                            at: IN_MISSION,
                        });
                    }
                }
            }
            EventKind::FoundryClose { .. } => {
                if self
                    .timed
                    .as_ref()
                    .is_some_and(|t| t.kind == TimedKind::Foundry)
                {
                    self.timed = None;
                }
            }
            EventKind::FoundryOpen => {
                self.timed = Some(Timed {
                    kind: TimedKind::Foundry,
                    until: now + FOUNDRY_SHOW,
                    at: HOME,
                });
            }
            _ => {}
        }
        if matches!(
            ev.kind,
            EventKind::Location { .. } | EventKind::Loading { .. }
        ) && self
            .timed
            .as_ref()
            .is_some_and(|t| !t.at.contains(&st.location))
        {
            self.timed = None;
        }
    }

    fn commit_choice(&mut self, st: &State, now: f64) {
        let Some(choice) = self.choice.take() else {
            return;
        };
        let choice_at = self.choice_at.take();
        let t = choice_at.unwrap_or(now);
        self.used_log.push((t, choice.name.clone()));
        let excess = self.used_log.len().saturating_sub(500);
        self.used_log.drain(..excess);
        *self.used.entry(choice.name.clone()).or_default() += 1;
        if let Some(at) = choice_at
            && st.location != Location::Loading
        {
            // Keep the chosen relic's rewards up for the rest of EQUIP_VIEW.
            self.equip_view = Some(EquipView {
                choice,
                until: at + EQUIP_VIEW,
                at: st.location,
            });
        }
    }

    fn countdown_live(&self, st: &State, now: f64) -> bool {
        st.countdown.is_some()
            && self
                .countdown_at
                .is_some_and(|at| now - at <= COUNTDOWN_HOLD)
    }

    /// The one card to show now, or none.
    pub fn card(&mut self, st: &State, now: f64) -> Option<Card> {
        self.expire_reward_cards(st, now);
        let ctx = st.context();
        if ctx == Context::RelicPicker {
            if self.picker_at.is_some_and(|at| now - at > PICKER_MAX) {
                return None;
            }
            if let Some(choice) = &self.choice {
                if self.choice_at.is_some_and(|at| now - at > EQUIP_VIEW) {
                    return None;
                }
                return Some(self.relic_card(&choice.name, choice.refinement));
            }
            return Some(self.picker_card(st));
        }
        let active_mission = st.location == Location::Mission
            && st.mission.as_ref().is_none_or(|mission| !mission.ended);
        let ocr_screen = active_mission && self.reward_cards_at.is_some();
        if ctx == Context::RewardScreen || ocr_screen {
            self.awaiting_picker = true;
            let (era, _) = fissure_era(st);
            return self.reward_card(era).or_else(|| self.next_card(era));
        }
        // A transient results screen or input filter isn't the end of the mission. Don't let
        // either hide the advice while EE.log still hasn't delivered the picker line.
        if self.awaiting_picker && active_mission {
            let (era, _) = fissure_era(st);
            return self.next_card(era);
        }
        if st.input_filter.as_deref() == Some(CINEMATIC) || ctx == Context::EndOfMission {
            return None;
        }
        if let Some(view) = &self.equip_view {
            if now < view.until && st.location == view.at {
                return Some(self.relic_card(&view.choice.name, view.choice.refinement));
            }
            self.equip_view = None;
        }
        if (st.location == Location::Loading
            || (self.countdown_live(st, now) && HOME.contains(&st.location)))
            && self.loading_at.is_none_or(|at| now - at <= LOADING_MAX)
        {
            // Going home shows nothing (and falls through to the cards below).
            if let Some(card) = self.loading_card(st) {
                return Some(card);
            }
        }
        if let Some(t) = &self.timed
            && now < t.until
            && t.at.contains(&st.location)
        {
            let card = match t.kind {
                TimedKind::Mission => self.mission_card(st),
                TimedKind::Foundry => self.foundry_card(now),
            };
            if card.is_some() {
                return card;
            }
        }
        if let Some(sync_at) = self.sync_at
            && st.location == Location::Orbiter
        {
            if self.orbiter_until.is_none()
                && (self.fresh_for(sync_at) || now - sync_at > ORBITER_WAIT)
            {
                self.orbiter_until = Some(now + ORBITER_SHOW);
            }
            if let Some(until) = self.orbiter_until {
                if now < until {
                    return self.orbiter_card(now);
                }
                self.sync_at = None;
                self.orbiter_until = None;
            }
        }
        None
    }

    // --- relic picker -------------------------------------------------------------------------

    fn relic_line(&self, r: &PlanRelic, left: u32) -> Line {
        // A valuable common drop can make a lower held refinement the better pick.
        let refinement = r
            .use_refinement
            .as_deref()
            .and_then(Refinement::from_word)
            .unwrap_or_else(|| {
                r.refs
                    .keys()
                    .filter_map(|k| Refinement::from_word(k))
                    .max()
                    .unwrap_or(Refinement::Intact)
            });
        let mut need: Vec<&String> = self
            .plan
            .need_relics
            .get(&r.base)
            .map(|v| v.iter().collect())
            .unwrap_or_default();
        need.sort_by_key(|nm| !self.is_last(nm)); // last parts (★) first
        let mut line = Line::default().bold(&r.base);
        if r.vaulted {
            line = line.dim(" (V)");
        }
        line = line
            .plain(" ")
            .dim(format!("{} ×{left}", refinement.abbr()))
            .plain("  ");
        // What refining buys, next to what it gives as held.
        line = match (&r.value_per_run, &r.refine) {
            (Some(value), _) => line.bold(value),
            (None, Some(refine)) => line.plain(pct(r.p)).dim(" → ").bold(pct(refine.p)),
            (None, None) => line.bold(pct(r.p)),
        };
        for (i, nm) in need.iter().take(2).enumerate() {
            line = line.plain(if i == 0 { "  " } else { ", " });
            if i == 0 {
                line = line.dim("·").plain(" ");
            }
            if self.is_last(nm) {
                line = line.star("★ ");
            }
            line = line.plain(nm.as_str());
        }
        line
    }

    fn is_last(&self, part: &str) -> bool {
        self.plan.parts.get(part).is_some_and(|p| p.last)
    }

    fn is_needed(&self, part: &str) -> bool {
        self.plan.parts.get(part).is_some_and(|p| p.need)
    }

    /// The best `n` held relics for `era` (`None`: any era) that serve a goal, minus the
    /// copies used since the plan's snapshot.
    pub fn best_relics(&self, era: Option<Era>, n: usize) -> Vec<(&PlanRelic, u32)> {
        let mut best = self
            .plan
            .relics
            .iter()
            .filter_map(|r| {
                let left =
                    r.n.saturating_sub(self.used.get(&r.base).copied().unwrap_or(0));
                let era_ok = era.is_none_or(|e| r.era == e.name());
                ((r.p > 0.0 || r.value_per_run.is_some()) && left > 0 && era_ok)
                    .then_some((r, left))
            })
            .collect::<Vec<_>>();
        // A vaulted relic waiting for its traces goes behind every relic that can be run now;
        // the sort is stable, so the plan's order holds within each group.
        best.sort_by_key(|(r, _)| r.held_back());
        best.truncate(n);
        best
    }

    /// A projection path's relic name, from the plan.
    pub fn relic_name_known(&self, path: &str) -> Option<String> {
        let relic = ProjectedRelic::from_path(path)?;
        let file = path.rsplit('/').next().unwrap_or_default();
        self.plan
            .relic_names
            .get(&relic.stem())
            .or_else(|| self.plan.relic_names.get(file))
            .cloned()
    }

    fn relic_name(&self, relic: &ProjectedRelic) -> String {
        self.relic_name_known(&relic.path)
            .unwrap_or_else(|| format!("{} relic", relic.era.map_or("?", Era::name)))
    }

    /// The squad's relics this round (radshare copies show once), ★ when one drops a part you
    /// need. Shown, never used to rank (review-notes amendment 3).
    fn squad_line(&self, st: &State) -> Option<Line> {
        let own = self
            .choice
            .as_ref()
            .and(st.relic.as_ref())
            .and_then(|r| r.path.as_deref());
        let mut line = Line::default();
        let mut any = false;
        for relic in &st.round_relics {
            if own == Some(relic.path.as_str()) {
                continue;
            }
            if any {
                line = line.plain(", ");
            }
            any = true;
            let name = self.relic_name(relic);
            let needed = self.plan.need_relics.contains_key(&name);
            line = line.plain(&name).plain(" ").dim(relic.refinement.abbr());
            if needed {
                line = line.plain(" ").star("★");
            }
        }
        any.then_some(line)
    }

    fn picker_card(&self, st: &State) -> Card {
        let (era, label) = fissure_era(st);
        let best = self.best_relics(era, 3);
        let mut rows: Vec<Row> = best
            .iter()
            .enumerate()
            .map(|(i, (r, left))| {
                self.relic_line(r, *left)
                    .row(if i == 0 { "CRACK" } else { "" })
            })
            .collect();
        if !self.plan_loaded {
            rows.push(
                Line::default()
                    .dim("no plan loaded: ranking unknown")
                    .row("CRACK"),
            );
        } else if best.is_empty() {
            let era_name = era.map_or("", Era::name);
            rows.push(
                Line::default()
                    .dim(format!(
                        "none of your {era_name} relics drops a part you still need"
                    ))
                    .row("CRACK"),
            );
        }
        if let Some(squad) = self.squad_line(st) {
            let squad = if st.squad_count > 1 {
                let role = match st.is_host {
                    Some(true) => " host",
                    Some(false) => " client",
                    None => "",
                };
                squad.dim(format!("  ({}p{role})", st.squad_count))
            } else {
                squad
            };
            rows.push(squad.row("SQUAD"));
        }
        if let Some(refine) = self.refine_line(&best) {
            rows.push(refine.row("REFINE"));
        }
        if let Some(tip) = self.picker_tip(&best) {
            rows.push(tip.row("TIP"));
        }
        Card {
            surface: Surface::Right,
            kind: CardKind::Picker,
            title: format!("RELIC · {label}"),
            rows,
        }
    }

    /// What to do about refining before cracking: the first listed relic F5 says to refine now,
    /// else the first vaulted one that is waiting for traces. An open relic F5 would refine
    /// later needs no line: running it as held loses nothing that cannot be farmed again.
    fn refine_line(&self, best: &[(&PlanRelic, u32)]) -> Option<Line> {
        let held = self.plan.void_traces.map_or_else(
            || "traces unknown".to_owned(),
            |traces| format!("{traces} held"),
        );
        let advised = |now: bool| {
            best.iter().find_map(|(r, _)| {
                let refine = r.refine.as_ref()?;
                (refine.now == now && (now || r.vaulted)).then_some((*r, refine))
            })
        };
        if let Some((r, refine)) = advised(true) {
            return Some(
                Line::default()
                    .bold(&r.base)
                    .plain(format!(
                        " to {} first: {} traces ",
                        refine.to, refine.traces
                    ))
                    .dim(format!("({held})")),
            );
        }
        let (r, refine) = advised(false)?;
        Some(
            Line::default()
                .bold(&r.base)
                .plain(format!(" is vaulted: keep it for {} ", refine.to))
                .dim(format!("({} traces, {held})", refine.traces)),
        )
    }

    fn picker_tip(&self, best: &[(&PlanRelic, u32)]) -> Option<Line> {
        let (r, _) = best.first()?;
        let rad = r.refs.get("Radiant").copied().unwrap_or(0);
        if rad >= 4 {
            return Some(Line::default().plain(format!(
                "you hold {rad}× {} Radiant: enough for a radshare",
                r.base
            )));
        }
        // F5's trace plan, when the plan carries it, is the refining advice (the REFINE row).
        if self.plan.refine_known {
            return None;
        }
        let traces = self.plan.void_traces.unwrap_or(0);
        let cost = self.plan.traces_to_radiant.unwrap_or(100);
        if r.use_refinement.as_deref() != Some("Radiant") && r.p_rad - r.p >= 10.0 && traces >= cost
        {
            return Some(
                Line::default()
                    .plain(format!(
                        "refine {} to Radiant: {} → {} ",
                        r.base,
                        pct(r.p),
                        pct(r.p_rad)
                    ))
                    .dim(format!("({traces} traces)")),
            );
        }
        None
    }

    fn relic_card(&self, name: &str, refinement: Option<Refinement>) -> Card {
        let refinement = refinement.unwrap_or(Refinement::Intact);
        let mut rows = Vec::new();
        if let Some(r) = self.relic_by_base.get(name).map(|&i| &self.plan.relics[i]) {
            for rw in &r.rewards {
                let p = self.plan.parts.get(&rw.0).cloned().unwrap_or_default();
                let mut info: Vec<String> =
                    p.have.map(|n| format!("have {n}")).into_iter().collect();
                let money: Vec<String> = [
                    p.plat.filter(|x| *x > 0.0).map(|x| format!("{x}p")),
                    p.ducats.filter(|x| *x > 0.0).map(|x| format!("{x}d")),
                ]
                .into_iter()
                .flatten()
                .collect();
                if !money.is_empty() {
                    info.push(money.join(" · "));
                }
                let line = if p.need {
                    Line::default().star("★ ").bold(&rw.0)
                } else {
                    Line::default().plain(&rw.0)
                };
                rows.push(
                    line.plain("  ")
                        .dim(info.join(" · "))
                        .row(&pct(rw.chance(refinement))),
                );
            }
        } else {
            for nm in self
                .plan
                .need_relics
                .get(name)
                .into_iter()
                .flatten()
                .take(6)
            {
                rows.push(Line::default().star("★ ").plain(nm).row(""));
            }
            if rows.is_empty() {
                let unknown = if self.plan_loaded {
                    "nothing you need"
                } else {
                    "no plan loaded: needs unknown"
                };
                rows.push(Line::default().dim(unknown).row(""));
            }
        }
        Card {
            surface: Surface::Top,
            kind: CardKind::Equipped,
            title: format!(
                "{} · {}",
                name.to_uppercase(),
                refinement.name().to_uppercase()
            ),
            rows,
        }
    }

    /// The needed parts the equipped relic can drop, with their chance at its refinement.
    pub fn own_relic_need(&self, st: &State) -> Vec<(String, Option<f64>)> {
        let Some(own) = &st.relic else {
            return Vec::new();
        };
        let refinement = own.refinement.unwrap_or(Refinement::Intact);
        match self.relic_by_base.get(&own.name) {
            Some(&i) => self.plan.relics[i]
                .rewards
                .iter()
                .filter(|rw| self.is_needed(&rw.0))
                .map(|rw| (rw.0.clone(), Some(rw.chance(refinement))))
                .collect(),
            None => self
                .plan
                .need_relics
                .get(&own.name)
                .into_iter()
                .flatten()
                .map(|nm| (nm.clone(), None))
                .collect(),
        }
    }

    // --- loading and mission ------------------------------------------------------------------

    fn loading_card(&self, st: &State) -> Option<Card> {
        let mission = st
            .mission
            .as_ref()
            .filter(|m| !m.ended && m.kind == MissionKind::Mission);
        let pending = st.pending_mission.as_ref();
        let target = st.loading_target.as_deref().unwrap_or_default();
        if target.contains("PlayerShip")
            || target.contains("ClanDojo")
            || (mission.is_none() && pending.is_none())
        {
            return None; // going home (the pending mission still names the one just left)
        }
        let display = mission
            .and_then(|m| m.display.clone())
            .or_else(|| pending.and_then(|p| p.display.clone()));
        let node = mission
            .and_then(|m| m.node.clone())
            .or_else(|| pending.and_then(|p| p.node.clone()));
        let name = display.or(node).unwrap_or_else(|| "mission".to_owned());
        let mut bits: Vec<String> = Vec::new();
        if let Some(m) = mission {
            if let Some(t) = &m.mission_type {
                bits.push(pretty_type(t));
            }
            if let Some(f) = m.faction.as_deref().and_then(faction) {
                bits.push(f.to_owned());
            }
            if let Some(min) = m.min_enemy_level {
                let max = m
                    .max_enemy_level
                    .map_or_else(|| "?".to_owned(), |x| x.to_string());
                bits.push(format!("lvl {min}-{max}"));
            }
        }
        let mut rows = Vec::new();
        if !bits.is_empty() {
            rows.push(Line::default().plain(bits.join(" · ")).row("MISSION"));
        }
        let tier = mission
            .and_then(|m| m.tier)
            .or_else(|| {
                pending
                    .and_then(|p| p.void_tier.as_deref())
                    .and_then(Era::from_void_tier)
            })
            .or_else(|| era_in_display(&name));
        if let (Some(_), Some(own)) = (tier, &st.relic) {
            let mut line = Line::default()
                .plain(&own.name)
                .plain(" ")
                .dim(own.refinement.map_or("", Refinement::abbr));
            let need = self.own_relic_need(st);
            if !self.plan_loaded {
                // Without a plan the needs are unknown, not empty.
            } else if need.is_empty() {
                line = line.plain("  ").dim("nothing you need");
            } else {
                for (i, (nm, ch)) in need.iter().take(2).enumerate() {
                    line = line
                        .plain(if i == 0 { "  " } else { ", " })
                        .star("★ ")
                        .plain(nm);
                    if let Some(ch) = ch {
                        line = line.dim(format!(" {}", pct(*ch)));
                    }
                }
            }
            rows.push(line.row("RELIC"));
        }
        if st.squad_count > 1 {
            let role = match st.is_host {
                Some(true) => " · you host",
                Some(false) => " · you're a client",
                None => "",
            };
            rows.push(
                Line::default()
                    .plain(format!("{} players", st.squad_count))
                    .dim(role)
                    .row("SQUAD"),
            );
        }
        if !self.plan.level.is_empty() && rows.len() < 4 {
            rows.push(
                Line::default()
                    .plain("bring one: ")
                    .extend(names_list(&self.plan.level, 3))
                    .row("LEVEL"),
            );
        }
        rows.truncate(4);
        Some(Card {
            surface: Surface::Top,
            kind: CardKind::Loading,
            title: format!("LOADING · {name}"),
            rows,
        })
    }

    /// In mission (left edge): only when the equipped fissure relic drops a part you need.
    pub fn mission_card(&self, st: &State) -> Option<Card> {
        let mission = st.mission.as_ref()?;
        let own = st.relic.as_ref()?;
        if !mission.fissure {
            return None;
        }
        let need = self.own_relic_need(st);
        if need.is_empty() {
            return None;
        }
        let mut rows: Vec<Row> = need
            .iter()
            .take(3)
            .map(|(nm, ch)| {
                let line = Line::default().plain(nm);
                match ch {
                    Some(ch) => line.dim(format!("  {}", pct(*ch))),
                    None => line,
                }
                .row("★")
            })
            .collect();
        rows.push(Line::default().dim("collect reactant to open it").row(""));
        Some(Card {
            surface: Surface::Left,
            kind: CardKind::Mission,
            title: format!(
                "{} {}",
                own.name.to_uppercase(),
                own.refinement.map_or("", Refinement::abbr).to_uppercase()
            ),
            rows,
        })
    }

    // --- reward screen (O2) and after it (O3) -------------------------------------------------

    fn reward_card(&self, era: Option<Era>) -> Option<Card> {
        let best = best_reward(&self.plan, &self.reward_cards)?;
        let picked = &self.reward_cards[best];
        let name = &picked.name;
        let part = reward_part(&self.plan, picked).cloned().unwrap_or_default();
        let why = if reward_priority(&self.plan, picked).is_some_and(|(_, value)| value.is_some()) {
            "best value for your goal".to_owned()
        } else if part.need && part.last {
            format!(
                "last part{}",
                part.for_item
                    .as_ref()
                    .map(|f| format!(" for {f}"))
                    .unwrap_or_default()
            )
        } else if part.need {
            part.for_item
                .as_ref()
                .map_or_else(|| "you need it".to_owned(), |f| format!("for {f}"))
        } else {
            "most platinum, nothing here is needed".to_owned()
        };
        let mut take = if part.need {
            Line::default().star("★ ").bold(name.as_str())
        } else {
            Line::default().bold(name.as_str())
        };
        take = take.plain("  ").dim(why);
        let mut rows = vec![take.row("TAKE")];
        let others: Vec<String> = self
            .reward_cards
            .iter()
            .enumerate()
            .filter(|(i, card)| *i != best && reward_part(&self.plan, card).is_some_and(|p| p.need))
            .map(|(_, card)| card.name.clone())
            .collect();
        if !others.is_empty() {
            rows.push(names_list(&others, 3).dim("  (also needed)").row("ALSO"));
        }
        for (i, (relic, left)) in self.best_relics(era, 2).iter().enumerate() {
            rows.push(
                self.relic_line(relic, *left)
                    .row(if i == 0 { "NEXT" } else { "" }),
            );
        }
        Some(Card {
            surface: Surface::Right,
            kind: CardKind::Reward,
            title: format!("REWARD · CARD {} OF {}", best + 1, self.reward_cards.len()),
            rows,
        })
    }

    fn next_card(&self, era: Option<Era>) -> Option<Card> {
        let best = self.best_relics(era, 2);
        if best.is_empty() {
            return None;
        }
        let rows = best
            .iter()
            .enumerate()
            .map(|(i, (r, left))| {
                self.relic_line(r, *left)
                    .row(if i == 0 { "NEXT" } else { "" })
            })
            .collect();
        Some(Card {
            surface: Surface::Right,
            kind: CardKind::Next,
            title: format!(
                "NEXT RELIC · {}",
                era.map_or("ANY ERA", Era::name).to_uppercase()
            ),
            rows,
        })
    }

    // --- orbiter and foundry ------------------------------------------------------------------

    /// The NOW line: F8's entries with their time left. The planner's `today` lines only when no
    /// F8 entries were supplied at all: expired entries show nothing rather than older text.
    pub fn now_line(&self, now: f64, n: usize) -> Option<String> {
        let live: Vec<String> = self
            .plan
            .now
            .iter()
            .flatten()
            // F8 leaves `short` empty for entries never meant for the overlay (Regal Aya sales).
            .filter(|e| !e.short.is_empty() && e.expires.is_none_or(|x| (x as f64) > now))
            .take(n)
            .map(|e| match e.expires {
                Some(x) => format!("{} ({})", e.short, time_left(x, now)),
                None => e.short.clone(),
            })
            .collect();
        let lines = if self.plan.now.is_none() {
            self.plan.today.iter().take(n).cloned().collect()
        } else {
            live
        };
        // F8's `Feed::orbiter_line` format, so TennoScope and the overlay read the same.
        (!lines.is_empty()).then(|| lines.join(" · "))
    }

    fn orbiter_card(&self, now: f64) -> Option<Card> {
        let p = &self.plan;
        let mut rows = Vec::new();
        for (delta, label) in [(&p.delta_session, "SESSION"), (&p.delta_last, "SINCE")] {
            if let Some(text) = delta.as_ref().and_then(|d| d.text.as_ref()) {
                rows.push(Line::default().plain(text).row(label));
                break;
            }
        }
        if let Some(line) = self.now_line(now, 2) {
            rows.push(Line::default().plain(line).row("NOW"));
        }
        if let Some(view) = &p.foundry {
            if let Some(line) = foundry::orbiter_line(view, (now * 1_000.0) as i64) {
                rows.push(Line::default().plain(line).row("FOUNDRY"));
            }
        } else if !p.ready_now.is_empty() {
            rows.push(names_list(&p.ready_now, 3).row("BUILD"));
        }
        if let Some(c) = p.crack.first() {
            let mut line = Line::default().plain(&c.relic).plain(" ").bold(pct(c.p));
            if c.last {
                line = line.plain(" ").star("★");
            }
            rows.push(line.row("CRACK"));
        }
        if let Some(m) = p.mastery.as_ref().filter(|m| m.total > 0) {
            rows.push(
                Line::default()
                    .plain(format!("{}/{}", m.done, m.total))
                    .dim(format!(" · {} XP to go", short_xp(m.xp_left)))
                    .row("MASTERY"),
            );
        }
        rows.truncate(4);
        (!rows.is_empty()).then(|| Card {
            surface: Surface::Top,
            kind: CardKind::Orbiter,
            title: "ORBITER".to_owned(),
            rows,
        })
    }

    pub fn foundry_card(&self, now: f64) -> Option<Card> {
        let p = &self.plan;
        let mut rows = Vec::new();
        if let Some(view) = &p.foundry {
            if let Some(card) = foundry::card(view, (now * 1_000.0) as i64) {
                rows.extend(
                    card.rows
                        .into_iter()
                        .map(|(label, text)| Line::default().plain(text).row(&label)),
                );
            }
        } else {
            if !p.ready_now.is_empty() {
                rows.push(names_list(&p.ready_now, 4).row("BUILD NOW"));
            }
            if !p.ready_blocked.is_empty() {
                rows.push(
                    names_list(&p.ready_blocked, 3)
                        .dim("  (all parts held)")
                        .row("NEED RES."),
                );
            }
        }
        if rows.len() < 4
            && let Some(c) = p.closest.first()
        {
            let mut line = Line::default()
                .plain(&c.name)
                .plain(" ")
                .dim("—")
                .plain(" ");
            for (i, part) in c.missing.iter().enumerate() {
                if i > 0 {
                    line = line.plain(", ");
                }
                line = line.plain(part);
                if let Some(Some(via)) = c.via.get(i) {
                    line = line.dim(format!(" ({via})"));
                }
            }
            rows.push(line.row("CLOSEST"));
        }
        (!rows.is_empty()).then(|| Card {
            surface: Surface::Top,
            kind: CardKind::Foundry,
            title: "FOUNDRY".to_owned(),
            rows,
        })
    }
}

/// The fissure's era (`None`: any) and the picker's title label.
pub fn fissure_era(st: &State) -> (Option<Era>, String) {
    let mission = st
        .mission
        .as_ref()
        .filter(|m| !m.ended && st.location != Location::Orbiter);
    let tier = mission.and_then(|m| m.tier).or_else(|| {
        let display = st
            .pending_mission
            .as_ref()
            .and_then(|p| p.display.as_deref())
            .or(mission.and_then(|m| m.display.as_deref()))
            .unwrap_or_default();
        era_in_display(display)
    });
    match tier {
        Some(Era::Omnia) => (None, "OMNIA FISSURE · ANY ERA".to_owned()),
        Some(era) => (Some(era), format!("{} FISSURE", era.name().to_uppercase())),
        None => (None, "ANY ERA".to_owned()),
    }
}
