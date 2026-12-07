//! F4 completion engine: which set is closest to done.
//!
//! Two views over one inventory, both matched by internal path only:
//!
//! - [`SetsReport::sets`] ports Navid's `sets.py`: every catalog item of a gear type that has
//!   recipe parts, with its top-level parts held or missing and the final build's resources.
//!   [`SetsReport::listed`] is `sets.py`'s listing (started sets, finished ones on request).
//! - [`SetsReport::needs`], [`SetsReport::reserved`] and the resource shortfalls port Dominik's
//!   `plan.py` planner-wide needs: masterable goals neither mastered nor owned, nested
//!   masterables expanded, and the need given to built copies, then Foundry builds, then
//!   blueprints.
//!
//! Deliberate deviations from both scripts are listed in `docs/companion/STATUS.md`.

use std::collections::{BTreeMap, BTreeSet};

use item_graph::{
    EXPAND_DEPTH, Item, ItemGraph, Origin, Recipe, ResourceNeed, VaultStatus, base_id,
    is_blueprint_path, part_name,
};
use serde::Serialize;
use warframe_domain::{Category, Collection};

const RECIPE_PREFIX: &str = "/Lotus/Types/Recipes/";

// ---- holdings ------------------------------------------------------------------------------

/// One inventory row, as F4 reads it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Holding {
    pub quantity: u32,
    pub mastered: bool,
    pub category: Option<Category>,
    /// Builds waiting in the Foundry. `None` when the store doesn't record them (schema v5).
    pub pending: Option<u32>,
}

/// The inventory by base path (no `#rank`), rows of one path summed.
#[derive(Clone, Debug, Default)]
pub struct Holdings {
    rows: BTreeMap<String, Holding>,
}

impl Holdings {
    pub fn from_collection(collection: &Collection) -> Self {
        let mut holdings = Self::default();
        for entry in collection.entries() {
            holdings.add(
                entry.item.id.as_str(),
                Holding {
                    quantity: entry.quantity,
                    mastered: entry.mastered,
                    category: Some(entry.item.category),
                    pending: entry.pending,
                },
            );
        }
        holdings
    }

    pub fn add(&mut self, id: &str, holding: Holding) {
        let row = self.rows.entry(base_id(id).to_owned()).or_default();
        row.quantity += holding.quantity;
        row.mastered |= holding.mastered;
        row.category = row.category.or(holding.category);
        row.pending = match (row.pending, holding.pending) {
            (None, None) => None,
            (a, b) => Some(a.unwrap_or(0) + b.unwrap_or(0)),
        };
    }

    pub fn quantity(&self, path: &str) -> u32 {
        self.rows.get(path).map_or(0, |row| row.quantity)
    }

    /// Copies of a blueprint building in the Foundry. Without a `pending` column, TennoScope
    /// keeps a blueprint whose every copy is building at quantity 0 (upstream issue #35), so
    /// such a row counts as one build; a second copy building beside a held one is invisible.
    pub fn building(&self, path: &str) -> u32 {
        let Some(row) = self.rows.get(path) else {
            return 0;
        };
        match row.pending {
            Some(pending) => pending,
            None => u32::from(
                row.quantity == 0
                    && matches!(
                        row.category,
                        Some(Category::Blueprint | Category::PrimePart)
                    ),
            ),
        }
    }

    /// Held copies under any of these paths: built, blueprint and building in the Foundry.
    pub fn count(&self, ids: &[String]) -> u32 {
        ids.iter()
            .map(|id| self.quantity(id) + self.building(id))
            .sum()
    }

    fn gear(&self, path: &str) -> Option<&Holding> {
        self.rows.get(path).filter(|row| {
            matches!(
                row.category,
                Some(Category::Frame | Category::Weapon | Category::Companion | Category::Vehicle)
            )
        })
    }

    fn mastered(&self, path: &str) -> bool {
        self.rows.get(path).is_some_and(|row| row.mastered)
    }
}

// ---- types ---------------------------------------------------------------------------------

/// The spec's type filter, one per WFCD category.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Gear {
    Warframe,
    Primary,
    Secondary,
    Melee,
    Archgun,
    Archmelee,
    Archwing,
    Pet,
    Sentinel,
    Misc,
}

impl Gear {
    pub fn from_category(category: &str) -> Option<Self> {
        Some(match category {
            "Warframes" => Self::Warframe,
            "Primary" => Self::Primary,
            "Secondary" => Self::Secondary,
            "Melee" => Self::Melee,
            "Arch-Gun" => Self::Archgun,
            "Arch-Melee" => Self::Archmelee,
            "Archwing" => Self::Archwing,
            "Pets" => Self::Pet,
            "Sentinels" => Self::Sentinel,
            "Misc" => Self::Misc,
            _ => return None,
        })
    }

    /// Weapons, frames and companions used as an ingredient count as parts (sets.py's
    /// `equipment`); `misc` holds resources and crafting items, so it doesn't.
    fn is_equipment(self) -> bool {
        self != Self::Misc
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    NotStarted,
    SomeParts,
    AllParts,
    /// The main blueprint is building in the Foundry.
    Building,
    Built,
    Mastered,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RelicStatus {
    InRelics,
    Vaulted,
    NotInRelics,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissingPart {
    pub path: String,
    pub name: String,
    /// Inventory paths that hold it: the built part first, then its blueprints.
    pub held_as: Vec<String>,
    pub held: u32,
    pub needed: u32,
    /// The masterable item this leaf builds, when it comes from an expanded ingredient.
    pub sub_of: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceCount {
    pub path: String,
    pub name: String,
    pub held: u64,
    pub needed: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SetProgress {
    pub path: String,
    pub name: String,
    /// WFCD's category ("Warframes", "Arch-Gun"…).
    pub category: String,
    pub gear: Gear,
    pub prime: bool,
    /// The catalog's vaulted flag.
    pub vaulted: bool,
    /// Whether any unvaulted relic drops a part. None for non-Prime items.
    pub relic_status: Option<RelicStatus>,
    pub mastery_rank: Option<u32>,
    pub state: State,
    /// A recipe part is held (an ingredient weapon alone doesn't start a set).
    pub started: bool,
    /// plan.py's `have_n`: parts held, with a short masterable ingredient counted by the share
    /// of its own parts held. Above zero as soon as anything in the expansion is held.
    pub progress: f64,
    /// Sum over top-level parts of min(held, needed).
    pub parts_held: u32,
    pub parts_needed: u32,
    /// Top-level parts held short, in catalog order (an ingredient weapon is one entry).
    pub missing_parts: Vec<MissingPart>,
    /// The same, with every short masterable ingredient replaced by its own missing parts
    /// (`EXPAND_DEPTH` levels), as plan.py's `part_missing`.
    pub missing_leaves: Vec<MissingPart>,
    /// The final build's resources held short.
    pub missing_resources: Vec<ResourceCount>,
    /// Every resource left to build: the main recipe and each component held only as a
    /// blueprint or not at all. `needed` is the total, not the shortfall.
    pub build_resources: Vec<ResourceCount>,
    /// Credits for the main recipe and every component recipe not built yet.
    pub credits_needed: u64,
    /// None until the wallet is stored (F2): no inventory row holds credits today.
    pub credits_short: Option<u64>,
    /// The main blueprint's path.
    pub blueprint: Option<String>,
    /// Blueprints of components held only as blueprints: build these first.
    pub to_build: Vec<String>,
    /// Recipe paths of parts whose need only Foundry builds meet: the set waits for them.
    /// A part that held built copies and blueprints already cover is left out.
    pub awaiting: Vec<String>,
}

/// sets.py's listing options. An empty `gear` means every type but `misc`.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub gear: BTreeSet<Gear>,
    pub prime: Option<bool>,
    /// Also list sets that are built, mastered or building (sets.py `--all`).
    pub finished: bool,
}

impl Filter {
    pub fn matches(&self, set: &SetProgress) -> bool {
        let gear = if self.gear.is_empty() {
            set.gear != Gear::Misc
        } else {
            self.gear.contains(&set.gear)
        };
        gear && self.prime.is_none_or(|prime| prime == set.prime)
    }
}

/// One part still missing across every pending masterable goal (plan.py's needs after
/// `allocate_needs`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Need {
    /// The component path (plan.py's group uid).
    pub path: String,
    /// Copies still missing once built copies, Foundry builds and blueprints are used up.
    pub count: u32,
    /// The goals it completes.
    pub for_items: Vec<String>,
    /// It is the last missing part of at least one of them.
    pub last: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceShortfall {
    pub path: String,
    pub name: String,
    pub needed: u64,
    pub held: u64,
    pub short: u64,
    pub for_items: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Goal {
    path: String,
    /// Copies needed per part group (component path), with where it is held.
    groups: Vec<(String, Sources, u32)>,
    /// Counted toward needs: not covered by another goal's expansion.
    counted: bool,
    missing_kinds: usize,
    progress: f64,
    resources: Vec<ResourceNeed>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SetsReport {
    /// Every set in all states, sorted: held over needed parts descending, then fewest
    /// missing, then name.
    pub sets: Vec<SetProgress>,
    #[serde(skip)]
    goals: Vec<Goal>,
    #[serde(skip)]
    allocated: Allocation,
    #[serde(skip)]
    stock: BTreeMap<String, u32>,
    #[serde(skip)]
    hidden: BTreeSet<String>,
}

#[derive(Clone, Debug, Default)]
struct Allocation {
    reserved: BTreeMap<String, u32>,
    /// Per group: (path, copies still missing).
    remaining: Vec<(String, u32)>,
}

impl SetsReport {
    /// sets.py's listing: started sets (and building ones), finished ones only on request.
    pub fn listed<'a>(
        &'a self,
        filter: &Filter,
    ) -> impl Iterator<Item = &'a SetProgress> + use<'a> {
        let filter = filter.clone();
        self.sets.iter().filter(move |set| {
            let finished = matches!(set.state, State::Building | State::Built | State::Mastered);
            filter.matches(set)
                && (filter.finished || !finished)
                && (set.started || set.state == State::Building)
        })
    }

    /// The started set closest to done; sets with every part held come before it in `sets`.
    pub fn closest(&self) -> Option<&SetProgress> {
        self.sets.iter().find(|set| set.state == State::SomeParts)
    }

    /// Held copies reserved for pending goals, by inventory path (plan.py's `allocate_needs`).
    /// Foundry builds take need too, but are never held, so they are not in the map.
    pub fn reserved(&self) -> BTreeMap<String, u32> {
        self.allocated.reserved.clone()
    }

    /// Every part group still short after allocation.
    pub fn needs(&self) -> Vec<Need> {
        self.allocated
            .remaining
            .iter()
            .filter(|(path, count)| *count > 0 && !self.hidden.contains(path))
            .map(|(path, count)| {
                let goals: Vec<&Goal> = self
                    .goals
                    .iter()
                    .filter(|goal| goal.counted && goal.groups.iter().any(|(g, _, _)| g == path))
                    .collect();
                Need {
                    path: path.clone(),
                    count: *count,
                    for_items: goals.iter().map(|goal| goal.path.clone()).collect(),
                    last: goals.iter().any(|goal| goal.missing_kinds == 1),
                }
            })
            .collect()
    }

    /// Pending masterable items the catalog gives no parts for: a syndicate's Vaykor or Baro's
    /// Prisma weapon, bought whole. They are no set, so [`Self::sets`] leaves them out.
    pub fn whole_items(&self) -> impl Iterator<Item = &str> {
        self.goals
            .iter()
            .filter(|goal| goal.groups.is_empty())
            .map(|goal| goal.path.as_str())
    }

    /// plan.py's resource shortfall: goals with every part held, or one part kind missing
    /// and some progress. All needs per resource summed, stock subtracted once.
    pub fn resource_shortfall(&self) -> Vec<ResourceShortfall> {
        self.shortfall(|goal| {
            goal.missing_kinds == 0 || (goal.missing_kinds == 1 && goal.progress > 0.0)
        })
    }

    /// The same over every pending goal.
    pub fn resource_shortfall_all(&self) -> Vec<ResourceShortfall> {
        self.shortfall(|_| true)
    }

    fn shortfall(&self, scope: impl Fn(&Goal) -> bool) -> Vec<ResourceShortfall> {
        let mut out: Vec<ResourceShortfall> = Vec::new();
        for goal in self.goals.iter().filter(|goal| scope(goal)) {
            for need in &goal.resources {
                if self.hidden.contains(&need.path) {
                    continue;
                }
                let row = match out.iter_mut().find(|row| row.path == need.path) {
                    Some(row) => row,
                    None => {
                        out.push(ResourceShortfall {
                            path: need.path.clone(),
                            name: need.name.clone(),
                            needed: 0,
                            held: u64::from(self.stock.get(&need.path).copied().unwrap_or(0)),
                            short: 0,
                            for_items: Vec::new(),
                        });
                        out.last_mut().unwrap()
                    }
                };
                row.needed += u64::from(need.count);
                if !row.for_items.contains(&goal.path) {
                    row.for_items.push(goal.path.clone());
                }
            }
        }
        for row in &mut out {
            row.short = row.needed.saturating_sub(row.held);
        }
        out.retain(|row| row.short > 0);
        out
    }
}

// ---- the engine ----------------------------------------------------------------------------

pub fn sets(graph: &ItemGraph, holdings: &Holdings) -> SetsReport {
    sets_excluding(graph, holdings, BTreeSet::new())
}

/// Hidden targets don't reserve parts. Actual ingredients stay in visible recipes even if the
/// player doesn't want separate acquisition recommendations for them.
pub fn sets_excluding(
    graph: &ItemGraph,
    holdings: &Holdings,
    hidden: BTreeSet<String>,
) -> SetsReport {
    let mut sets: Vec<SetProgress> = graph
        .items()
        .filter(|item| !hidden.contains(&item.path))
        .filter_map(|item| set_progress(graph, holdings, item))
        .collect();
    sets.sort_by(|a, b| {
        // held/needed descending without floats: a.h/a.n > b.h/b.n ⇔ a.h·b.n > b.h·a.n.
        let ratio = (u64::from(b.parts_held) * u64::from(a.parts_needed))
            .cmp(&(u64::from(a.parts_held) * u64::from(b.parts_needed)));
        ratio
            .then((a.parts_needed - a.parts_held).cmp(&(b.parts_needed - b.parts_held)))
            .then_with(|| a.name.cmp(&b.name))
    });
    let goals = goals(graph, holdings, &hidden);
    let allocated = allocate(&goals, holdings);
    let stock = goals
        .iter()
        .flat_map(|goal| &goal.resources)
        .map(|need| (need.path.clone(), holdings.quantity(&need.path)))
        .collect();
    SetsReport {
        sets,
        goals,
        allocated,
        stock,
        hidden,
    }
}

fn is_recipe_part(path: &str) -> bool {
    path.starts_with(RECIPE_PREFIX) || is_blueprint_path(path)
}

/// Where a part is held. A part is held as itself (built) or as its blueprints, and Foundry
/// builds of those blueprints count too. An ingredient weapon (Vasto Prime in Akvasto Prime) is
/// held only as the weapon or as a build of any recipe that yields it: a loose blueprint without
/// its parts is not the weapon, and plan.py doesn't count it either.
#[derive(Clone, Debug, PartialEq)]
struct Sources {
    built: Vec<String>,
    building: Vec<String>,
    blueprints: Vec<String>,
}

impl Sources {
    fn of(graph: &ItemGraph, path: &str, ids: &[String]) -> Self {
        if !is_recipe_part(path) && graph.item(path).is_some() {
            return Self {
                built: vec![path.to_owned()],
                building: graph
                    .recipes_for(path)
                    .into_iter()
                    .map(|recipe| recipe.path.clone())
                    .collect(),
                blueprints: Vec::new(),
            };
        }
        Self {
            built: ids
                .iter()
                .filter(|id| !is_blueprint_path(id))
                .cloned()
                .collect(),
            // A Foundry build of a blueprint slot (Magnus Prime's own Blueprint) yields the
            // item, not the blueprint: it counts for the item's slot, never this one.
            building: ids
                .iter()
                .filter(|id| !(is_blueprint_path(path) && *id == path))
                .cloned()
                .collect(),
            blueprints: ids
                .iter()
                .filter(|id| is_blueprint_path(id))
                .cloned()
                .collect(),
        }
    }

    fn for_part(graph: &ItemGraph, path: &str) -> Self {
        Self::of(graph, path, &graph.part_ids(path))
    }

    fn built_count(&self, holdings: &Holdings) -> u32 {
        self.built.iter().map(|id| holdings.quantity(id)).sum()
    }

    fn building_count(&self, holdings: &Holdings) -> u32 {
        self.building.iter().map(|id| holdings.building(id)).sum()
    }

    fn in_hand(&self, holdings: &Holdings) -> u32 {
        self.built_count(holdings)
            + self
                .blueprints
                .iter()
                .map(|id| holdings.quantity(id))
                .sum::<u32>()
    }

    fn held(&self, holdings: &Holdings) -> u32 {
        self.in_hand(holdings) + self.building_count(holdings)
    }

    /// The paths whose held quantity counts: built copies, then blueprints.
    fn held_as(&self) -> Vec<String> {
        self.built.iter().chain(&self.blueprints).cloned().collect()
    }
}

/// A path's display name. Resources take their own item's name: `name_of` would also match
/// them as a component of another item (Salvage inside Orokin Cell).
fn display_name(graph: &ItemGraph, path: &str) -> String {
    graph
        .item(path)
        .map(|item| item.name.clone())
        .or_else(|| is_recipe_part(path).then(|| graph.name_of(path)).flatten())
        .unwrap_or_else(|| path.to_owned())
}

fn is_equipment(graph: &ItemGraph, path: &str) -> bool {
    graph
        .item(path)
        .and_then(|item| Gear::from_category(&item.category))
        .is_some_and(Gear::is_equipment)
}

/// One component slot of a recipe, duplicates merged.
struct Slot {
    path: String,
    name: String,
    count: u32,
}

/// Parts (recipe parts, blueprints, equipment) and resources, catalog order, merged by path.
fn split<'a>(
    graph: &ItemGraph,
    components: impl Iterator<Item = (&'a str, String, u32)>,
) -> (Vec<Slot>, Vec<Slot>) {
    let mut parts: Vec<Slot> = Vec::new();
    let mut resources: Vec<Slot> = Vec::new();
    for (path, name, count) in components {
        let bucket = if is_recipe_part(path) || is_equipment(graph, path) {
            &mut parts
        } else {
            &mut resources
        };
        match bucket.iter_mut().find(|slot| slot.path == path) {
            Some(known) => known.count += count,
            None => bucket.push(Slot {
                path: path.to_owned(),
                name,
                count,
            }),
        }
    }
    (parts, resources)
}

fn main_blueprint(item: &Item) -> Option<&str> {
    item.components
        .iter()
        .find(|component| component.name == "Blueprint")
        .map(|component| component.path.as_str())
}

/// Every blueprint that builds this item: WFCD's and DE's alternatives (Detron's
/// CorpusHandcannonBlueprint).
fn blueprints_for<'a>(graph: &'a ItemGraph, item: &'a Item) -> Vec<&'a str> {
    let mut out: Vec<&str> = main_blueprint(item).into_iter().collect();
    for recipe in graph.recipes_for(&item.path) {
        if !out.contains(&recipe.path.as_str()) {
            out.push(&recipe.path);
        }
    }
    out
}

/// A recipe's ingredient as an item component: WFCD's component name when the item lists the
/// path ("Chassis"), else the ingredient's own name.
fn component_name(graph: &ItemGraph, item: &Item, path: &str) -> String {
    item.components
        .iter()
        .find(|c| c.path == path)
        .map_or_else(|| display_name(graph, path), |c| c.name.clone())
}

/// A recipe as component slots: its blueprint, then its ingredients.
fn recipe_slots(graph: &ItemGraph, item: &Item, recipe: &Recipe) -> (Vec<Slot>, Vec<Slot>) {
    let components: Vec<(&str, String, u32)> =
        std::iter::once((recipe.path.as_str(), "Blueprint".to_owned(), 1))
            .chain(recipe.ingredients.iter().map(|i| {
                (
                    i.path.as_str(),
                    component_name(graph, item, &i.path),
                    i.count,
                )
            }))
            .collect();
    split(graph, components.into_iter())
}

/// The one recipe an item is planned with, at every level (its set row, its goal, nested
/// pricing): an alternative blueprint when only that one is held (Detron's
/// CorpusHandcannonBlueprint), else the main one. DE's ingredients win when DE's export is
/// loaded; on WFCD-only input it is WFCD's component list, which is sets.py's projection.
fn plan_recipe(
    graph: &ItemGraph,
    holdings: &Holdings,
    item: &Item,
) -> (Option<String>, Vec<Slot>, Vec<Slot>) {
    let main = main_blueprint(item);
    let main_held = main.is_some_and(|bp| holdings.quantity(bp) > 0);
    let alternative = graph
        .recipes_for(&item.path)
        .into_iter()
        .filter(|recipe| Some(recipe.path.as_str()) != main)
        .find(|recipe| holdings.quantity(&recipe.path) > 0);
    if let Some(recipe) = alternative.filter(|_| !main_held) {
        let (parts, resources) = recipe_slots(graph, item, recipe);
        return (Some(recipe.path.clone()), parts, resources);
    }
    let de = main
        .and_then(|bp| graph.recipe(bp))
        .filter(|recipe| recipe.origin == Origin::De && recipe.result == item.path);
    let (parts, resources) = match de {
        Some(recipe) => recipe_slots(graph, item, recipe),
        None => split(
            graph,
            item.components
                .iter()
                .map(|c| (c.path.as_str(), c.name.clone(), c.count)),
        ),
    };
    (main.map(str::to_owned), parts, resources)
}

/// One part of a planned recipe (F4's own `PartMatcher`). A short masterable ingredient is
/// expanded into its own recipe's parts times the shortfall, `EXPAND_DEPTH` levels deep.
struct Node {
    path: String,
    /// "Barrel", or "Magnus Prime Barrel" inside an expansion.
    name: String,
    need: u32,
    have: u32,
    sources: Sources,
    /// The masterable item this part is, expanded or not.
    sub_path: Option<String>,
    subparts: Vec<Node>,
}

/// An item's part tree under `plan_recipe` at every level, with the resources of the item and
/// of every expansion added to `resources`.
fn tree(
    graph: &ItemGraph,
    holdings: &Holdings,
    item: &Item,
    copies: u32,
    depth: usize,
    resources: &mut Vec<ResourceNeed>,
) -> Vec<Node> {
    let (_, parts, own) = plan_recipe(graph, holdings, item);
    for slot in &own {
        let count = slot.count * copies;
        match resources.iter_mut().find(|r| r.path == slot.path) {
            Some(known) => known.count += count,
            None => resources.push(ResourceNeed {
                name: slot.name.clone(),
                path: slot.path.clone(),
                count,
            }),
        }
    }
    parts
        .into_iter()
        .map(|slot| {
            let need = slot.count * copies;
            let sources = Sources::for_part(graph, &slot.path);
            let have = sources.held(holdings);
            let sub = graph.masterable_pick(&slot.path);
            let mut node = Node {
                name: if depth == 0 {
                    slot.name.clone()
                } else {
                    part_name(&item.name, &slot.name)
                },
                path: slot.path,
                need,
                have,
                sources,
                sub_path: sub.map(|sub| sub.path.clone()),
                subparts: Vec::new(),
            };
            if let Some(sub) = sub
                && have < need
                && depth < EXPAND_DEPTH
            {
                node.subparts = tree(graph, holdings, sub, need - have, depth + 1, resources);
            }
            node
        })
        .collect()
}

#[derive(Default)]
struct Cost {
    credits: u64,
    resources: Vec<(String, u64)>,
}

impl Cost {
    fn add(&mut self, path: &str, count: u64) {
        match self.resources.iter_mut().find(|(p, _)| p == path) {
            Some(known) => known.1 += count,
            None => self.resources.push((path.to_owned(), count)),
        }
    }
}

/// Credits and resources still to pay for `copies` builds of a recipe. Builds already paid
/// for are skipped: built components and Foundry builds of a component, and ingredient weapons
/// held or building. A short ingredient weapon is priced as its own build, `EXPAND_DEPTH`
/// levels deep (two Magnus Prime for Akmagnus Prime).
#[allow(clippy::too_many_arguments)]
fn add_build_cost(
    graph: &ItemGraph,
    holdings: &Holdings,
    blueprint: Option<&str>,
    parts: &[Slot],
    resources: &[Slot],
    copies: u32,
    depth: usize,
    cost: &mut Cost,
) {
    if copies == 0 {
        return;
    }
    if let Some(recipe) = blueprint.and_then(|bp| graph.recipe(bp)) {
        cost.credits += u64::from(copies) * u64::from(recipe.credits.unwrap_or(0));
    }
    for slot in resources {
        cost.add(&slot.path, u64::from(copies) * u64::from(slot.count));
    }
    for slot in parts {
        let need = slot.count * copies;
        let sources = Sources::for_part(graph, &slot.path);
        if slot.path.ends_with("Component") {
            // Weapon parts are their own blueprint; a Warframe component has its own recipe.
            let unbuilt = need
                .saturating_sub(sources.built_count(holdings) + sources.building_count(holdings));
            if unbuilt > 0
                && let Some(recipe) = sources.blueprints.iter().find_map(|id| graph.recipe(id))
            {
                cost.credits += u64::from(unbuilt) * u64::from(recipe.credits.unwrap_or(0));
                for ingredient in &recipe.ingredients {
                    cost.add(
                        &ingredient.path,
                        u64::from(unbuilt) * u64::from(ingredient.count),
                    );
                }
            }
        } else if !is_recipe_part(&slot.path)
            && depth < EXPAND_DEPTH
            && let Some(sub) = graph.item(&slot.path)
        {
            let short = need.saturating_sub(sources.held(holdings));
            let (sub_blueprint, sub_parts, sub_resources) = plan_recipe(graph, holdings, sub);
            add_build_cost(
                graph,
                holdings,
                sub_blueprint.as_deref(),
                &sub_parts,
                &sub_resources,
                short,
                depth + 1,
                cost,
            );
        }
    }
}

fn set_progress(graph: &ItemGraph, holdings: &Holdings, item: &Item) -> Option<SetProgress> {
    let gear = Gear::from_category(&item.category)?;
    let (blueprint, parts, resources) = plan_recipe(graph, holdings, item);
    if !parts.iter().any(|slot| is_recipe_part(&slot.path)) {
        return None;
    }

    let mut parts_held = 0;
    let mut parts_needed = 0;
    let mut started = false;
    let mut missing_parts = Vec::new();
    let mut to_build = Vec::new();
    let mut awaiting = Vec::new();
    for slot in &parts {
        let needed = slot.count;
        let sources = Sources::for_part(graph, &slot.path);
        let held = sources.held(holdings);
        parts_held += held.min(needed);
        parts_needed += needed;
        // Navid's rule for listing: a recipe part held, not just an ingredient weapon.
        started |= held > 0 && is_recipe_part(&slot.path);
        if sources.in_hand(holdings) < needed {
            awaiting.extend(
                sources
                    .building
                    .iter()
                    .filter(|id| holdings.building(id) > 0)
                    .cloned(),
            );
        }
        if held < needed {
            missing_parts.push(MissingPart {
                path: slot.path.clone(),
                name: slot.name.clone(),
                held_as: sources.held_as(),
                held,
                needed,
                sub_of: None,
            });
        }
        if slot.path.ends_with("Component") {
            let unbuilt = needed
                .saturating_sub(sources.built_count(holdings) + sources.building_count(holdings));
            if unbuilt > 0
                && held >= needed
                && let Some(bp) = sources
                    .blueprints
                    .iter()
                    .find(|id| holdings.quantity(id) > 0)
            {
                to_build.push(bp.clone());
            }
        }
    }

    let mut missing_resources: Vec<ResourceCount> = resources
        .iter()
        .filter(|slot| holdings.quantity(&slot.path) < slot.count)
        .map(|slot| ResourceCount {
            path: slot.path.clone(),
            name: slot.name.clone(),
            held: u64::from(holdings.quantity(&slot.path)),
            needed: u64::from(slot.count),
        })
        .collect();
    // sets.py's order: by name, then count.
    missing_resources.sort_by(|a, b| a.name.cmp(&b.name).then(a.needed.cmp(&b.needed)));

    let state = if holdings.mastered(&item.path) {
        State::Mastered
    } else if holdings
        .gear(&item.path)
        .is_some_and(|row| row.quantity > 0)
    {
        State::Built
    } else if blueprints_for(graph, item)
        .into_iter()
        .any(|bp| holdings.building(bp) > 0)
    {
        State::Building
    } else if parts_held >= parts_needed {
        State::AllParts
    } else if parts_held > 0 {
        State::SomeParts
    } else {
        State::NotStarted
    };

    // Nothing is left to pay once the item is building, built or mastered.
    let mut cost = Cost::default();
    if state <= State::AllParts {
        add_build_cost(
            graph,
            holdings,
            blueprint.as_deref(),
            &parts,
            &resources,
            1,
            0,
            &mut cost,
        );
    } else {
        to_build.clear();
    }

    let mut missing_leaves = Vec::new();
    let nodes = tree(graph, holdings, item, 1, 0, &mut Vec::new());
    for node in &nodes {
        leaves(node, None, &mut missing_leaves);
    }

    let relic_status = item.is_prime.then(|| {
        let statuses: Vec<VaultStatus> = parts
            .iter()
            .map(|slot| graph.vault_status(&slot.path))
            .collect();
        if statuses.contains(&VaultStatus::InRelics) {
            RelicStatus::InRelics
        } else if statuses.contains(&VaultStatus::Vaulted) {
            RelicStatus::Vaulted
        } else {
            RelicStatus::NotInRelics
        }
    });

    Some(SetProgress {
        path: item.path.clone(),
        name: item.name.clone(),
        category: item.category.clone(),
        gear,
        prime: item.is_prime,
        vaulted: item.vaulted.unwrap_or(false),
        relic_status,
        mastery_rank: item.mastery_req,
        state,
        started,
        progress: nodes.iter().map(progress).sum(),
        parts_held,
        parts_needed,
        missing_parts,
        missing_leaves,
        missing_resources,
        build_resources: cost
            .resources
            .into_iter()
            .map(|(path, needed)| ResourceCount {
                name: display_name(graph, &path),
                held: u64::from(holdings.quantity(&path)),
                path,
                needed,
            })
            .collect(),
        credits_needed: cost.credits,
        credits_short: None,
        blueprint,
        to_build,
        awaiting,
    })
}

/// plan.py's `part_missing`: an expanded part is replaced by its missing sub-parts.
fn leaves(node: &Node, sub_of: Option<&str>, out: &mut Vec<MissingPart>) {
    if node.have >= node.need {
        return;
    }
    if node.subparts.is_empty() {
        out.push(MissingPart {
            path: node.path.clone(),
            name: node.name.clone(),
            held_as: node.sources.held_as(),
            held: node.have,
            needed: node.need,
            sub_of: sub_of.map(str::to_owned),
        });
        return;
    }
    for sub in &node.subparts {
        leaves(sub, node.sub_path.as_deref(), out);
    }
}

/// plan.py's `part_progress`: fractional when an expanded part is partly held.
fn progress(node: &Node) -> f64 {
    let done = f64::from(node.have.min(node.need));
    if node.subparts.is_empty() {
        return done;
    }
    let sub_need: u32 = node.subparts.iter().map(|sub| sub.need).sum();
    let frac = if sub_need == 0 {
        0.0
    } else {
        node.subparts.iter().map(progress).sum::<f64>() / f64::from(sub_need)
    };
    done + (f64::from(node.need) - done) * frac
}

fn flat<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
    for node in nodes {
        out.push(node);
        flat(&node.subparts, out);
    }
}

/// Masterable goals neither mastered nor owned, with plan.py's `collect_all_needs`: a goal
/// another goal's expansion already covers (Magnus Prime inside Akmagnus Prime) adds nothing.
fn goals(graph: &ItemGraph, holdings: &Holdings, hidden: &BTreeSet<String>) -> Vec<Goal> {
    let held: BTreeSet<String> = holdings
        .rows
        .iter()
        .filter(|(_, row)| row.quantity > 0 || row.mastered)
        .map(|(path, _)| path.clone())
        .collect();
    let mut goals = Vec::new();
    let mut expands: Vec<BTreeSet<String>> = Vec::new();
    for group in graph.masterable_groups(&held) {
        let Some(item) = std::iter::once(&group.pick)
            .chain(&group.members)
            .filter(|path| !hidden.contains(*path))
            .find_map(|path| graph.item(path))
        else {
            continue;
        };
        if group.members.iter().any(|path| holdings.mastered(path)) {
            continue;
        }
        let owned = group.members.iter().any(|path| holdings.quantity(path) > 0)
            || blueprints_for(graph, item)
                .into_iter()
                .any(|bp| holdings.building(bp) > 0);
        if owned {
            continue;
        }
        let mut resources = Vec::new();
        let nodes = tree(graph, holdings, item, 1, 0, &mut resources);
        let mut all = Vec::new();
        flat(&nodes, &mut all);
        let mut groups: Vec<(String, Sources, u32)> = Vec::new();
        for node in all.iter().filter(|node| node.subparts.is_empty()) {
            match groups.iter_mut().find(|(path, _, _)| *path == node.path) {
                Some(known) => known.2 += node.need,
                None => groups.push((node.path.clone(), node.sources.clone(), node.need)),
            }
        }
        let mut missing = Vec::new();
        for node in &nodes {
            leaves(node, None, &mut missing);
        }
        expands.push(
            all.iter()
                .filter(|node| !node.subparts.is_empty())
                .filter_map(|node| node.sub_path.clone())
                .collect(),
        );
        goals.push(Goal {
            path: item.path.clone(),
            groups,
            counted: false,
            missing_kinds: missing.len(),
            progress: nodes.iter().map(progress).sum(),
            resources,
        });
    }
    // Decide top-down: a goal no undecided goal expands is counted, and covers what it expands.
    let mut undecided: BTreeSet<usize> = (0..goals.len()).collect();
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    while !undecided.is_empty() {
        undecided.retain(|&i| !covered.contains(goals[i].path.as_str()));
        let mut roots: Vec<usize> = undecided
            .iter()
            .copied()
            .filter(|&i| {
                !undecided
                    .iter()
                    .any(|&j| j != i && expands[j].contains(&goals[i].path))
            })
            .collect();
        if roots.is_empty() {
            // A cycle, never in real data: count them all.
            roots = undecided.iter().copied().collect();
        }
        for &i in &roots {
            undecided.remove(&i);
            covered.extend(expands[i].iter().map(String::as_str));
        }
        for i in roots {
            goals[i].counted = true;
        }
    }
    goals
}

/// plan.py's `allocate_needs`: per group, built copies first, then Foundry builds, then
/// blueprints. A Foundry build takes need but is never a held copy.
fn allocate(goals: &[Goal], holdings: &Holdings) -> Allocation {
    let mut needed: Vec<(&str, &Sources, u32)> = Vec::new();
    for goal in goals.iter().filter(|goal| goal.counted) {
        for (path, sources, need) in &goal.groups {
            match needed.iter_mut().find(|(known, _, _)| known == path) {
                Some(known) => known.2 += need,
                None => needed.push((path, sources, *need)),
            }
        }
    }
    let mut out = Allocation::default();
    let mut used_building: BTreeMap<&str, u32> = BTreeMap::new();
    for (path, sources, need) in needed {
        let mut rem = need;
        for id in &sources.built {
            take_held(&mut out.reserved, holdings, id, &mut rem);
        }
        for id in &sources.building {
            let used = used_building.entry(id).or_default();
            let take = rem.min(holdings.building(id).saturating_sub(*used));
            *used += take;
            rem -= take;
        }
        for id in &sources.blueprints {
            take_held(&mut out.reserved, holdings, id, &mut rem);
        }
        out.remaining.push((path.to_owned(), rem));
    }
    out.reserved.retain(|_, count| *count > 0);
    out
}

fn take_held(reserved: &mut BTreeMap<String, u32>, holdings: &Holdings, id: &str, rem: &mut u32) {
    let taken = reserved.entry(id.to_owned()).or_default();
    let take = (*rem).min(holdings.quantity(id).saturating_sub(*taken));
    *taken += take;
    *rem -= take;
}
