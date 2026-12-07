//! The item graph: every Warframe item, its recipes, and every source with odds or cost, indexed
//! by internal game path. Display names are carried for the UI only; nothing here joins by them
//! except relic rewards, which the relic tables name and the catalog resolves to a path once.
//!
//! Sources, and which wins (see `docs/companion/STATUS.md`, F1):
//! - Recipes: DE's `ExportRecipes` wins over WFCD. Recipes are keyed by blueprint path, so a
//!   result DE lists two blueprints for (Detron, Sheev) keeps both; WFCD's copy of a blueprint
//!   DE also lists is replaced, and WFCD's recipes stand only where DE's export is absent.
//! - Relic rewards: WFCD's relic-generation.json, with the item catalog's relic entries for
//!   relics the former lacks (Neo Y2). Reward paths come from the catalog's entries.
//! - Drops, market prices, masterable flags: the WFCD item catalog, with bounty stages and
//!   syndicate standing from the official drop tables.
//! - Vaulted: the official drop tables when present (a relic some mission or bounty drops is
//!   unvaulted); otherwise the newer WFCD file's flag. See [`VaultAuthority`].
//!
//! Ported from the Python planner (`plan.relic_tables`, `plan.PartMatcher`, `plan.part_ids`,
//! `plan.dedup_items`, `wfdata.decode_relic_path`, `wfdata.Catalog`); `tests/parity.rs` checks
//! it against the planner's own output.

mod drop_tables;
mod path;
mod public_export;
mod raw;
mod relics;
mod sources;

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use thiserror::Error;

pub use drop_tables::DROP_TABLES_HOST;
pub use path::{
    Refinement, RelicPath, base_id, is_blueprint_path, parse_relic_path, part_name, store_to_path,
};
pub use public_export::{
    DropTablesCache, ExportFetch, FetchError, HttpExportFetch, PUBLIC_EXPORT_HOST,
    PUBLIC_EXPORT_MAX_AGE_SECS, PublicExportCache, RefreshError, SourceHealth,
};
pub use relics::{
    Chances, Location, Relic, RelicReward, RelicSource, RelicTable, VaultAuthority, VaultStatus,
};
pub use sources::{Adversary, Availability, Source, drop_quantity, parse_drop_location};

use raw::{DeRecipesDoc, WfcdDrop, WfcdItem};

/// How deep a masterable component you are short of is expanded into its own parts: Vasto Prime
/// inside Akvasto Prime is one level. The planner's value.
pub const EXPAND_DEPTH: usize = 2;

/// Catalog categories that count for mastery.
const MASTER_CATEGORIES: [&str; 10] = [
    "Warframes",
    "Primary",
    "Secondary",
    "Melee",
    "Pets",
    "Sentinels",
    "Archwing",
    "Arch-Gun",
    "Arch-Melee",
    "Misc",
];
/// Modular parts: TennoScope cannot see which of them were mastered, so they are not goals.
const MODULAR_TYPES: [&str; 3] = ["Zaw Component", "Kitgun Component", "K-Drive Component"];
/// Founders items nobody can obtain any more.
const UNOBTAINABLE: [&str; 3] = ["Excalibur Prime", "Lato Prime", "Skana Prime"];

#[derive(Debug, Error, Eq, PartialEq)]
pub enum GraphError {
    #[error("an item data export was not valid JSON in the expected shape")]
    InvalidJson,
}

/// The raw exports the graph is built from.
pub struct Exports<'a> {
    /// WFCD's item catalog, as TennoScope caches it (`catalog-generation.json`) or bare.
    pub catalog: &'a [u8],
    /// WFCD's relic catalog (`relic-generation.json`) or bare `Relics.json`.
    pub relics: &'a [u8],
    /// DE's `ExportRecipes_en.json`. None until it has been fetched once; WFCD's recipes stand
    /// in, without component recipes.
    pub recipes: Option<&'a [u8]>,
    /// The official drop tables (`drops.warframestat.us/data/all.json`): bounty stages and
    /// syndicate standing prices. None until fetched once; those fields are then None.
    pub drop_tables: Option<&'a [u8]>,
}

/// How the drop tables joined to the graph: records joined, and records skipped because their
/// name means no item or more than one.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct JoinReport {
    pub joined: usize,
    pub unknown: usize,
    pub ambiguous: usize,
}

/// A catalog item's facts, for the UI and for the planner's filters.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub path: String,
    pub name: String,
    /// WFCD's category: "Warframes", "Arch-Gun", "Pets", "Relics", "Enemy"…
    pub category: String,
    /// WFCD's type: "Warframe", "Necramech", "Pistol"…
    pub item_type: String,
    pub masterable: bool,
    /// None when the catalog does not say.
    pub tradable: Option<bool>,
    pub is_prime: bool,
    /// WFCD's flag; for a relic, the decided one (see [`Relic::vaulted_by`]).
    pub vaulted: Option<bool>,
    pub max_level_cap: Option<u32>,
    pub mastery_req: Option<u32>,
    /// "Common", "Uncommon", "Rare", "Legendary" for mods and arcanes.
    pub rarity: Option<String>,
    pub exclude_from_codex: Option<bool>,
    /// Where a resource (category Misc or Resources) is found: the text after "Location:" in
    /// its catalog description, as the planner shows it ("Duviri"). None when there is none.
    pub location: Option<String>,
    /// The highest rank a mod or arcane fuses to: a mod's `fusionLimit`, an arcane's rank count
    /// less one. None when the catalog does not say, or says something no rank can be (every
    /// riven placeholder carries 515).
    pub max_rank: Option<u32>,
    /// Market price in platinum.
    pub market_cost: Option<u32>,
    /// Market price of the blueprint in credits.
    pub bp_cost: Option<u32>,
    /// WFCD's component list, in its order and with its repeats.
    pub components: Vec<Component>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Component {
    pub path: String,
    pub name: String,
    pub count: u32,
    pub ducats: Option<u32>,
    pub tradable: Option<bool>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Wfcd,
    De,
}

/// One blueprint: what it takes and what it builds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Recipe {
    /// The blueprint's path.
    pub path: String,
    /// The path of what it builds.
    pub result: String,
    pub credits: Option<u32>,
    pub build_secs: Option<u32>,
    /// How many one build yields.
    pub quantity: Option<u32>,
    /// DE's `consumeOnUse`: false for a blueprint kept after building (Eidolon alloys: one
    /// blueprint, many builds). None for a WFCD-only recipe, which does not say.
    pub consume_on_use: Option<bool>,
    /// Every ingredient once, with its total count, in the export's order.
    pub ingredients: Vec<Ingredient>,
    pub origin: Origin,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Ingredient {
    pub path: String,
    pub count: u32,
}

/// One node of an item's full recipe tree.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecipeNode {
    pub path: String,
    pub name: Option<String>,
    /// How many the parent's recipe takes (1 at the root).
    pub count: u32,
    /// Inventory paths that count as holding it: the built item, then its blueprints.
    pub held_as: Vec<String>,
    pub sources: Vec<Source>,
    /// Every recipe that builds it, each expanded. Empty for a resource or a drop-only part.
    pub recipes: Vec<RecipeBranch>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecipeBranch {
    pub recipe: Recipe,
    pub ingredients: Vec<RecipeNode>,
}

/// One masterable item, with the catalog duplicates that share its name.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct MasterableGroup {
    /// The entry to plan with: the one held, else the one with components, else the first.
    pub pick: String,
    /// Every path in the group, catalog order.
    pub members: Vec<String>,
}

/// An item's components as its build needs them, before anything is held.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Slots {
    pub parts: Vec<Slot>,
    pub resources: Vec<ResourceNeed>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Slot {
    pub path: String,
    pub name: String,
    pub need: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceNeed {
    pub name: String,
    pub path: String,
    pub count: u32,
}

/// One part of an item against what is held (the planner's `make_part`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PartNode {
    /// "Link", or "for Vasto Prime: Barrel" inside an expanded sub-item.
    pub label: String,
    /// "Link", or the full part name inside an expanded sub-item.
    pub short: String,
    pub path: String,
    pub need: u32,
    pub have: u32,
    pub held_as: Vec<String>,
    /// The masterable item this part is, whether or not it was expanded.
    pub sub_path: Option<String>,
    /// That item's name, only when it was expanded.
    pub sub: Option<String>,
    pub sub_resources: Vec<ResourceNeed>,
    pub subparts: Vec<PartNode>,
}

/// A relic path decoded against the relic tables (the planner's `decode_relic_path`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DecodedRelic {
    pub path: String,
    pub tier: u8,
    pub era: Option<String>,
    pub internal: String,
    pub refinement: Option<Refinement>,
    /// "Axi K3 Radiant".
    pub name: Option<String>,
    /// "Axi K3".
    pub base: Option<String>,
    pub intact_path: String,
    pub vaulted: Option<bool>,
    pub source: Option<RelicSource>,
}

pub struct ItemGraph {
    items: Vec<Item>,
    drops: Vec<Vec<WfcdDrop>>,
    by_path: BTreeMap<String, usize>,
    /// Component path -> the first (item, component) that lists it.
    component_of: BTreeMap<String, (usize, usize)>,
    component_drops: BTreeMap<String, Vec<WfcdDrop>>,
    by_name: BTreeMap<String, Vec<usize>>,
    enemies: BTreeSet<String>,
    masterable: Vec<usize>,
    /// Every member of a masterable group -> its pick, with nothing held.
    masterable_by_path: BTreeMap<String, usize>,
    masterable_names: BTreeSet<String>,
    recipes: BTreeMap<String, Recipe>,
    /// Result -> blueprints, DE's export order first.
    recipes_by_result: BTreeMap<String, Vec<String>>,
    relics: RelicTable,
    /// Display name -> every canonical path it names (items, parts, their blueprints, relic
    /// rewards). Only the drop tables join by it, and only to a name with one path.
    paths_by_name: BTreeMap<String, BTreeSet<String>>,
    table_bounties: BTreeMap<String, Vec<(drop_tables::BountyRecord, u32)>>,
    table_offers: BTreeMap<String, Vec<drop_tables::OfferRecord>>,
    join_report: JoinReport,
    /// The official drop tables' relic records: a relic's only current farm routes. None
    /// without the tables, when WFCD's relic locations stand in.
    relic_routes: Option<BTreeMap<String, drop_tables::RelicRoutes>>,
    /// Records other features add (worldstate, wiki, vendors), by canonical path.
    offers: BTreeMap<String, Vec<Source>>,
}

impl ItemGraph {
    pub fn from_exports(exports: Exports<'_>) -> Result<Self, GraphError> {
        let catalog: Vec<WfcdItem> = raw::catalog(exports.catalog)?;
        let generation: Vec<WfcdItem> = raw::catalog(exports.relics)?;
        let de = match exports.recipes {
            Some(bytes) => Some(
                serde_json::from_slice::<DeRecipesDoc>(bytes)
                    .map_err(|_| GraphError::InvalidJson)?
                    .recipes,
            ),
            None => None,
        };

        let catalog_relics: Vec<&WfcdItem> = catalog
            .iter()
            .filter(|item| item.unique_name.contains("/Projections/"))
            .collect();
        let mut relics = RelicTable::build(&generation, &catalog_relics);
        let mut tables = exports.drop_tables.map(drop_tables::parse).transpose()?;
        let relic_routes = tables
            .as_mut()
            .and_then(|tables| tables.relic_routes.take());
        match relic_routes.as_ref() {
            Some(dropping) => relics.decide_vaulting(|relic| {
                (
                    !dropping.contains_key(&relic.table_name()),
                    VaultAuthority::DropTables,
                )
            }),
            None => {
                let flags = |items: &[&WfcdItem]| -> BTreeMap<String, bool> {
                    items
                        .iter()
                        .filter_map(|item| Some((item.unique_name.clone(), item.vaulted?)))
                        .collect()
                };
                let generation_flags = flags(&generation.iter().collect::<Vec<_>>());
                let catalog_flags = flags(&catalog_relics);
                // The later fetch is the fresher flag; with no times to compare, the planner's
                // choice: relic-generation.json first.
                let catalog_newer = matches!(
                    (raw::fetched_unix(exports.catalog), raw::fetched_unix(exports.relics)),
                    (Some(catalog), Some(relics)) if catalog > relics
                );
                let mut order = [
                    (&generation_flags, VaultAuthority::RelicGeneration),
                    (&catalog_flags, VaultAuthority::Catalog),
                ];
                if catalog_newer {
                    order.reverse();
                }
                relics.decide_vaulting(|relic| {
                    let path = relic.drop_path();
                    order
                        .iter()
                        .find_map(|(flags, authority)| Some((*flags.get(&path)?, *authority)))
                        .unwrap_or((relic.vaulted, relic.vaulted_by))
                });
            }
        }

        let mut graph = Self {
            items: Vec::with_capacity(catalog.len()),
            drops: Vec::with_capacity(catalog.len()),
            by_path: BTreeMap::new(),
            component_of: BTreeMap::new(),
            component_drops: BTreeMap::new(),
            by_name: BTreeMap::new(),
            enemies: BTreeSet::new(),
            masterable: Vec::new(),
            masterable_by_path: BTreeMap::new(),
            masterable_names: BTreeSet::new(),
            recipes: BTreeMap::new(),
            recipes_by_result: BTreeMap::new(),
            relics,
            paths_by_name: BTreeMap::new(),
            table_bounties: BTreeMap::new(),
            table_offers: BTreeMap::new(),
            join_report: JoinReport::default(),
            relic_routes,
            offers: BTreeMap::new(),
        };

        for mut raw_item in catalog {
            let index = graph.items.len();
            if !raw_item.unique_name.is_empty() {
                graph
                    .by_path
                    .entry(raw_item.unique_name.clone())
                    .or_insert(index);
            }
            graph
                .by_name
                .entry(raw_item.name.clone())
                .or_default()
                .push(index);
            if raw_item.category == "Enemy" {
                graph.enemies.insert(raw_item.name.clone());
            }
            if is_masterable_goal(&raw_item) {
                graph.masterable.push(index);
            }
            let mut components = Vec::with_capacity(raw_item.components.len());
            for (slot, component) in std::mem::take(&mut raw_item.components)
                .into_iter()
                .enumerate()
            {
                graph
                    .component_of
                    .entry(component.unique_name.clone())
                    .or_insert((index, slot));
                if !component.drops.is_empty() {
                    graph
                        .component_drops
                        .entry(component.unique_name.clone())
                        .or_insert(component.drops);
                }
                components.push(Component {
                    path: component.unique_name,
                    name: component.name,
                    count: component.item_count.unwrap_or(1),
                    ducats: component.ducats,
                    tradable: component.tradable,
                });
            }
            graph.add_wfcd_recipe(&raw_item, &components);
            let max_rank = fusion_max_rank(&raw_item);
            let location = resource_location(&raw_item);
            graph.drops.push(raw_item.drops);
            graph.items.push(Item {
                path: raw_item.unique_name,
                name: raw_item.name,
                category: raw_item.category,
                item_type: raw_item.item_type,
                masterable: raw_item.masterable,
                tradable: raw_item.tradable,
                is_prime: raw_item.is_prime,
                vaulted: raw_item.vaulted,
                max_level_cap: raw_item.max_level_cap,
                mastery_req: raw_item.mastery_req,
                max_rank,
                rarity: raw_item.rarity,
                exclude_from_codex: raw_item.exclude_from_codex,
                location,
                market_cost: raw_item.market_cost,
                bp_cost: raw_item.bp_cost,
                components,
            });
        }

        if let Some(de) = de {
            let mut de_by_result: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for recipe in de {
                let mut ingredients: Vec<Ingredient> = Vec::new();
                for ingredient in recipe.ingredients {
                    add_ingredient(
                        &mut ingredients,
                        store_to_path(&ingredient.item_type),
                        ingredient.item_count.unwrap_or(1),
                    );
                }
                let result = store_to_path(&recipe.result_type);
                let blueprints = de_by_result.entry(result.clone()).or_default();
                if !blueprints.contains(&recipe.unique_name) {
                    blueprints.push(recipe.unique_name.clone());
                }
                graph.recipes.insert(
                    recipe.unique_name.clone(),
                    Recipe {
                        path: recipe.unique_name,
                        result,
                        credits: recipe.build_price,
                        build_secs: recipe.build_time,
                        quantity: recipe.num,
                        consume_on_use: recipe.consume_on_use,
                        ingredients,
                        origin: Origin::De,
                    },
                );
            }
            // DE's order first, then any WFCD blueprint DE does not list for that result.
            for (result, wfcd) in std::mem::take(&mut graph.recipes_by_result) {
                let blueprints = de_by_result.entry(result).or_default();
                for blueprint in wfcd {
                    if !blueprints.contains(&blueprint) {
                        blueprints.push(blueprint);
                    }
                }
            }
            // A WFCD blueprint DE files under another result keeps only DE's.
            for blueprints in de_by_result.values_mut() {
                let recipes = &graph.recipes;
                blueprints.retain(|blueprint| recipes.contains_key(blueprint));
            }
            graph.recipes_by_result = de_by_result;
            let recipes = &graph.recipes;
            for (result, blueprints) in &mut graph.recipes_by_result {
                blueprints.retain(|blueprint| &recipes[blueprint].result == result);
            }
        }

        graph.index_names();
        if let Some(tables) = tables {
            graph.join_drop_tables(tables);
        }

        let groups = graph.masterable_groups(&BTreeSet::new());
        for group in groups {
            let pick = graph.by_path[&group.pick];
            graph
                .masterable_names
                .insert(graph.items[pick].name.clone());
            for member in group.members {
                graph.masterable_by_path.insert(member, pick);
            }
        }
        // A relic's catalog entry carries WFCD's raw flag; the item reports the decided one.
        for index in 0..graph.items.len() {
            if let Some(relic) = graph.relic_at(&graph.items[index].path) {
                graph.items[index].vaulted = Some(relic.vaulted);
            }
        }
        Ok(graph)
    }

    /// The one key a part is known by: a store path is its inventory path, and a Warframe
    /// part's `…Blueprint` is its `…Component` (the two are one part; see [`Self::part_ids`]).
    pub fn canonical_path(&self, path: &str) -> String {
        let path = store_to_path(base_id(path));
        if let Some(stem) = path.strip_suffix("Blueprint") {
            let component = format!("{stem}Component");
            if self.component_of.contains_key(&component) {
                return component;
            }
        }
        path
    }

    fn index_names(&mut self) {
        let mut names: Vec<(String, String)> = Vec::new();
        for item in &self.items {
            names.push((item.name.clone(), item.path.clone()));
            for component in &item.components {
                let name = part_name(&item.name, &component.name);
                if component.path.ends_with("Component") {
                    names.push((format!("{name} Blueprint"), component.path.clone()));
                }
                names.push((name, component.path.clone()));
            }
        }
        for relic in self.relics.iter() {
            // The drop tables name a relic as it drops: "Neo A16 Relic" is the Intact one.
            if relic.refinable {
                names.push((format!("{} Relic", relic.base), relic.drop_path()));
            }
            for reward in &relic.rewards {
                if let Some(path) = &reward.path {
                    names.push((reward.name.clone(), path.clone()));
                }
            }
        }
        for (name, path) in names {
            let path = self.canonical_path(&path);
            self.paths_by_name.entry(name).or_default().insert(path);
        }
    }

    /// The one canonical path a display name means, with the stack its count prefix names
    /// ("100X Oxium"). Unknown is Err(false), ambiguous Err(true).
    fn resolve_name(&self, name: &str) -> Result<(String, u32), bool> {
        let mut candidates = vec![(name, 1)];
        if let Some((count, rest)) = name.split_once(' ')
            && let Some(count) = count.strip_suffix('X')
            && let Ok(count) = count.replace(',', "").parse::<u32>()
        {
            candidates.push((rest, count));
        }
        for (name, quantity) in candidates {
            match self.paths_by_name.get(name) {
                Some(paths) if paths.len() == 1 => {
                    return Ok((paths.first().cloned().unwrap_or_default(), quantity));
                }
                Some(_) => return Err(true),
                None => {}
            }
        }
        Err(false)
    }

    fn join_drop_tables(&mut self, tables: drop_tables::DropTables) {
        let mut report = JoinReport::default();
        let mut count = |outcome: &Result<(String, u32), bool>| match outcome {
            Ok(_) => report.joined += 1,
            Err(true) => report.ambiguous += 1,
            Err(false) => report.unknown += 1,
        };
        for record in tables.bounties {
            let outcome = self.resolve_name(&record.item);
            count(&outcome);
            if let Ok((path, quantity)) = outcome {
                self.table_bounties
                    .entry(path)
                    .or_default()
                    .push((record, quantity));
            }
        }
        for record in tables.offers {
            let outcome = self.resolve_name(&record.item);
            count(&outcome);
            if let Ok((path, _)) = outcome {
                self.table_offers.entry(path).or_default().push(record);
            }
        }
        self.join_report = report;
    }

    /// How the drop tables joined, for diagnostics and tests.
    pub fn drop_table_join(&self) -> JoinReport {
        self.join_report
    }

    /// Adds a source another feature knows (a worldstate offer, a wiki route, a vendor's stock)
    /// to the item at `path`. [`Self::sources`] returns it after the graph's own.
    pub fn add_offer(&mut self, path: &str, source: Source) {
        let path = self.canonical_path(path);
        let offers = self.offers.entry(path).or_default();
        if !offers.contains(&source) {
            offers.push(source);
        }
    }

    fn add_wfcd_recipe(&mut self, item: &WfcdItem, components: &[Component]) {
        let Some(blueprint) = components
            .iter()
            .find(|component| component.name == "Blueprint")
        else {
            return;
        };
        if self.recipes.contains_key(&blueprint.path) {
            return;
        }
        let mut ingredients = Vec::new();
        for component in components {
            if component.path != blueprint.path {
                add_ingredient(&mut ingredients, component.path.clone(), component.count);
            }
        }
        self.recipes_by_result
            .entry(item.unique_name.clone())
            .or_default()
            .push(blueprint.path.clone());
        self.recipes.insert(
            blueprint.path.clone(),
            Recipe {
                path: blueprint.path.clone(),
                result: item.unique_name.clone(),
                credits: item.build_price,
                build_secs: item.build_time,
                quantity: item.build_quantity,
                consume_on_use: None,
                ingredients,
                origin: Origin::Wfcd,
            },
        );
    }

    // ---- lookups --------------------------------------------------------------------------

    /// The catalog's top-level entry at this path (store paths and `#rank` ids accepted).
    pub fn item(&self, path: &str) -> Option<&Item> {
        let path = store_to_path(base_id(path));
        self.by_path.get(&path).map(|index| &self.items[*index])
    }

    /// Every top-level catalog item, catalog order (duplicate paths included as WFCD lists them).
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.items.iter()
    }

    /// The first top-level item whose component list names this path: Garuda Prime for
    /// `GarudaPrimeChassisComponent`. A part's `…Blueprint` sibling answers too.
    pub fn parent_of(&self, component: &str) -> Option<&Item> {
        let path = store_to_path(base_id(component));
        let found = self.component_of.get(&path).or_else(|| {
            let stem = path.strip_suffix("Blueprint")?;
            self.component_of.get(&format!("{stem}Component"))
        })?;
        Some(&self.items[found.0])
    }

    /// Every top-level path with this display name (exact match). Names are not unique (two Grimoires).
    pub fn paths_named(&self, name: &str) -> Vec<&str> {
        self.by_name
            .get(name)
            .into_iter()
            .flatten()
            .map(|index| self.items[*index].path.as_str())
            .collect()
    }

    /// Every canonical path this exact display name means, the index the drop tables join by:
    /// top-level items, components and their "… Blueprint" names, and relic rewards. Empty for
    /// an unknown name. Two paths mean the name is ambiguous (two "Boot Trophy Blueprint"s).
    pub fn canonical_paths_named(&self, name: &str) -> Vec<&str> {
        self.paths_by_name
            .get(name)
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect()
    }

    /// A display name for a top-level item or a component ("Garuda Prime Chassis").
    pub fn name_of(&self, path: &str) -> Option<String> {
        let path = store_to_path(base_id(path));
        if let Some(index) = self.by_path.get(&path) {
            return Some(self.items[*index].name.clone());
        }
        if let Some((item, slot)) = self.component_of.get(&path) {
            let parent = &self.items[*item];
            return Some(part_name(&parent.name, &parent.components[*slot].name));
        }
        // A blueprint the catalog does not list (DE's component recipes): name it after what
        // it builds. Before those recipes are fetched, a `…Blueprint` still builds its
        // `…Component`, which is how relics and the inventory hold every Warframe part.
        let builds = match self.recipes.get(&path) {
            Some(recipe) => recipe.result.clone(),
            None => Some(self.canonical_path(&path)).filter(|component| *component != path)?,
        };
        let result = self.name_of(&builds)?;
        Some(if result.ends_with(" Blueprint") {
            result
        } else {
            format!("{result} Blueprint")
        })
    }

    /// Whether the item or component at this path can be traded; None when the catalog does not
    /// say or does not know the path. A top-level entry answers before a component.
    pub fn tradable(&self, path: &str) -> Option<bool> {
        if let Some(item) = self.item(path) {
            return item.tradable;
        }
        let (item, slot) = self.component_of.get(&store_to_path(base_id(path)))?;
        self.items[*item].components[*slot].tradable
    }

    /// Inventory paths that count as holding this part: the built item or component first,
    /// then the blueprints that build it (`…Component` is held as `…Blueprint` too).
    pub fn part_ids(&self, path: &str) -> Vec<String> {
        let path = store_to_path(base_id(path));
        path::part_ids(
            &path,
            self.recipes_by_result
                .get(&path)
                .into_iter()
                .flatten()
                .map(String::as_str),
        )
    }

    /// Every recipe that builds this result, by blueprint path.
    pub fn recipes_for(&self, result: &str) -> Vec<&Recipe> {
        let mut recipes: Vec<&Recipe> = self
            .recipes_by_result
            .get(&store_to_path(base_id(result)))
            .into_iter()
            .flatten()
            .filter_map(|blueprint| self.recipes.get(blueprint))
            .collect();
        recipes.sort_by(|a, b| a.path.cmp(&b.path));
        recipes
    }

    /// The recipe a blueprint path holds (store paths and `#rank` ids accepted).
    pub fn recipe(&self, blueprint: &str) -> Option<&Recipe> {
        self.recipes.get(&store_to_path(base_id(blueprint)))
    }

    pub fn relics(&self) -> &RelicTable {
        &self.relics
    }

    /// Decodes a relic path, store path or EE.log line holding one.
    pub fn decode_relic(&self, text: &str) -> Option<DecodedRelic> {
        let parsed = parse_relic_path(text)?;
        let entry = self.relics.entry(&parsed.path);
        let name = entry.map(|entry| entry.name.clone());
        let era = if parsed.vanguard {
            Some("Vanguard".to_owned())
        } else {
            name.as_deref()
                .and_then(|name| name.split(' ').next())
                .filter(|word| path::ERAS.contains(word))
                .or(path::era_of_tier(parsed.tier))
                .map(str::to_owned)
        };
        let base = match (&name, parsed.refinement) {
            (Some(name), Some(refinement)) => Some(
                name.strip_suffix(refinement.name())
                    .and_then(|rest| rest.strip_suffix(' '))
                    .unwrap_or(name)
                    .to_owned(),
            ),
            (name, _) => name.clone(),
        };
        // The relic's decided flag; a path no relic in the table holds keeps its entry's.
        let vaulted = base
            .as_deref()
            .and_then(|base| self.relics.by_base(base))
            .map(|relic| relic.vaulted)
            .or(entry.and_then(|entry| entry.vaulted));
        Some(DecodedRelic {
            intact_path: match parsed.refinement {
                Some(_) => format!("{}Bronze", parsed.stem),
                None => parsed.path.clone(),
            },
            path: parsed.path,
            tier: parsed.tier,
            era,
            internal: parsed.internal,
            refinement: parsed.refinement,
            name,
            base,
            vaulted,
            source: entry.map(|entry| entry.source),
        })
    }

    /// Whether any unvaulted relic still drops this part (by any path it is held as).
    pub fn vault_status(&self, path: &str) -> VaultStatus {
        let mut any = false;
        for id in self.part_ids(path) {
            for relic in self.relics.dropping(&id) {
                if !relic.vaulted {
                    return VaultStatus::InRelics;
                }
                any = true;
            }
        }
        if any {
            VaultStatus::Vaulted
        } else {
            VaultStatus::NotInRelics
        }
    }

    /// Every known source for an item or part: relic rewards at all four refinements, typed
    /// drop locations (with bounty stages and standing prices from the official drop tables),
    /// Market prices, Lich and Sister weapons, and the offers other features added. A relic's
    /// own path gives where the relic drops, or for a refined one, the refinement it is made by.
    pub fn sources(&self, path: &str) -> Vec<Source> {
        let path = store_to_path(base_id(path));
        let mut out = Vec::new();
        let is_relic = self.relic_item_sources(&path, &mut out);
        let canonical = self.canonical_path(&path);
        let mut seen_relics = BTreeSet::new();
        for id in self.part_ids(&canonical) {
            for relic in self.relics.dropping(&id) {
                if !seen_relics.insert(relic.base.clone()) {
                    continue;
                }
                let reward = relic
                    .rewards
                    .iter()
                    .find(|reward| reward.path.as_deref() == Some(id.as_str()));
                let Some(reward) = reward else { continue };
                out.push(Source::Relic {
                    relic: relic.stem.clone(),
                    name: relic.base.clone(),
                    rarity: reward.rarity,
                    chances: reward.chances,
                    vaulted: relic.vaulted,
                });
            }
        }
        let drops = match self.by_path.get(&path) {
            // A relic's routes are its relic-table entry's, filled above.
            Some(_) if is_relic => None,
            Some(index) => Some(&self.drops[*index]),
            None => self
                .component_drops
                .get(&path)
                .or_else(|| self.component_drops.get(&canonical)),
        };
        let is_enemy = |name: &str| self.enemies.contains(name);
        for drop in drops.into_iter().flatten() {
            // Relic rewards come from the relic table, with every refinement. A drop without a
            // chance is an enemy's own mod-table record, not a way to get the item.
            let Some(chance) = drop.chance else { continue };
            if is_relic_location(&drop.location) {
                continue;
            }
            let quantity = drop_quantity(&drop.drop_type);
            let source = parse_drop_location(&drop.location, chance, quantity, &is_enemy);
            if !out.contains(&source) {
                out.push(source);
            }
        }
        self.table_sources(&canonical, &mut out);
        if let Some(item) = self.item(&path) {
            if item.market_cost.is_some() || item.bp_cost.is_some() {
                out.push(Source::Market {
                    platinum: item.market_cost,
                    blueprint_credits: item.bp_cost,
                });
            }
            if let Some(kind) = adversary_weapon(item) {
                out.push(Source::Adversary { kind });
            }
        }
        for offer in self.offers.get(&canonical).into_iter().flatten() {
            if !out.contains(offer) {
                out.push(offer.clone());
            }
        }
        out
    }

    /// A relic as an item: the Intact (or unrefinable) relic drops where its table says; a
    /// refined one is made from the Intact relic with Void Traces.
    /// The relic a relic path (any refinement, store or inventory) holds.
    pub fn relic_at(&self, path: &str) -> Option<&Relic> {
        self.decode_relic(path)?
            .base
            .as_deref()
            .and_then(|base| self.relics.by_base(base))
    }

    /// Fills a relic path's sources and returns true, or returns false for any other path.
    /// With the official drop tables, their mission, key, rotating-mission and bounty records
    /// are the relic's only farm routes (none for a vaulted relic); WFCD's locations stand in
    /// only without them.
    fn relic_item_sources(&self, path: &str, out: &mut Vec<Source>) -> bool {
        let Some(decoded) = self.decode_relic(path) else {
            return false;
        };
        let Some(relic) = decoded
            .base
            .as_deref()
            .and_then(|base| self.relics.by_base(base))
        else {
            return false;
        };
        let refinement = decoded.refinement.unwrap_or(Refinement::Intact);
        if refinement != Refinement::Intact {
            out.push(Source::Refine {
                from: relic.drop_path(),
                void_traces: refinement_traces(refinement),
            });
        }
        let push = |out: &mut Vec<Source>, source: Source| {
            if !out.contains(&source) {
                out.push(source);
            }
        };
        match &self.relic_routes {
            Some(routes) => {
                let routes = routes.get(&relic.table_name());
                let current = match refinement {
                    Refinement::Intact => routes.map(|routes| &routes.intact),
                    Refinement::Radiant => routes.map(|routes| &routes.radiant),
                    _ => None,
                };
                for source in current.into_iter().flatten() {
                    push(out, source.clone());
                }
            }
            None if refinement == Refinement::Intact => {
                let is_enemy = |name: &str| self.enemies.contains(name);
                for location in &relic.locations {
                    push(
                        out,
                        parse_drop_location(&location.location, location.chance, 1, &is_enemy),
                    );
                }
            }
            None => {}
        }
        true
    }

    /// The drop tables' records for a part: each bounty reward with its stage, replacing the
    /// catalog's stage-less copy of the same bounty and rotation, and each syndicate offering
    /// with its standing, replacing the catalog's priceless copy.
    fn table_sources(&self, canonical: &str, out: &mut Vec<Source>) {
        let bounties = self
            .table_bounties
            .get(canonical)
            .map_or(&[][..], Vec::as_slice);
        let mut staged = Vec::new();
        for (record, quantity) in bounties {
            let place = out
                .iter()
                .find_map(|source| match source {
                    Source::Bounty {
                        place,
                        bounty,
                        rotation,
                        ..
                    } if drop_tables::same_bounty(bounty, &record.bounty)
                        && *rotation == record.rotation =>
                    {
                        Some(place.clone())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| record.place.to_owned());
            staged.push(Source::Bounty {
                place,
                bounty: record.bounty.clone(),
                rotation: record.rotation,
                stage: record.stage.clone(),
                chance: record.chance,
                quantity: *quantity,
            });
        }
        if !staged.is_empty() {
            out.retain(|source| match source {
                Source::Bounty {
                    bounty,
                    rotation,
                    stage: None,
                    ..
                } => !bounties.iter().any(|(record, _)| {
                    drop_tables::same_bounty(bounty, &record.bounty) && *rotation == record.rotation
                }),
                _ => true,
            });
            for source in staged {
                if !out.contains(&source) {
                    out.push(source);
                }
            }
        }
        for record in self.table_offers.get(canonical).into_iter().flatten() {
            out.retain(|source| {
                !matches!(source, Source::Syndicate { syndicate, vendor, rank, standing: None }
                    if *syndicate == record.syndicate && *vendor == record.vendor && *rank == record.rank)
            });
            let source = Source::Syndicate {
                syndicate: record.syndicate.clone(),
                vendor: record.vendor.clone(),
                rank: record.rank.clone(),
                standing: record.standing,
            };
            if !out.contains(&source) {
                out.push(source);
            }
        }
    }

    /// The full recipe tree under an item: every recipe that builds it, every ingredient's own
    /// recipes, down to resources, with every node's sources. None for a path the graph does
    /// not know at all.
    pub fn recipe_tree(&self, path: &str) -> Option<RecipeNode> {
        let path = store_to_path(base_id(path));
        if self.name_of(&path).is_none()
            && self.recipes_for(&path).is_empty()
            && self.recipe(&path).is_none()
        {
            return None;
        }
        Some(self.node(&path, 1, &mut Vec::new()))
    }

    /// The recipes a node expands: what builds it, or for a blueprint, the recipe it holds.
    fn node_recipes(&self, path: &str) -> Vec<&Recipe> {
        let building = self.recipes_for(path);
        if building.is_empty() {
            self.recipe(path).into_iter().collect()
        } else {
            building
        }
    }

    fn node(&self, path: &str, count: u32, ancestors: &mut Vec<String>) -> RecipeNode {
        let mut recipes = Vec::new();
        // An item that is its own ancestor would recurse forever; it stays a leaf there.
        if !ancestors.iter().any(|ancestor| ancestor == path) {
            ancestors.push(path.to_owned());
            for recipe in self.node_recipes(path) {
                let ingredients = recipe
                    .ingredients
                    .iter()
                    .map(|ingredient| self.node(&ingredient.path, ingredient.count, ancestors))
                    .collect();
                recipes.push(RecipeBranch {
                    recipe: recipe.clone(),
                    ingredients,
                });
            }
            ancestors.pop();
        }
        RecipeNode {
            path: path.to_owned(),
            name: self.name_of(path),
            count,
            held_as: self.part_ids(path),
            sources: self.sources(path),
            recipes,
        }
    }

    // ---- masterables and parts (the planner's PartMatcher) ---------------------------------

    /// Masterable goals, catalog duplicates collapsed ("Sirius & Orion" and "Orion & Sirius",
    /// the two Grimoires). `held` decides which entry of a group is planned with.
    pub fn masterable_groups(&self, held: &BTreeSet<String>) -> Vec<MasterableGroup> {
        let mut groups: Vec<Vec<usize>> = Vec::new();
        let mut group_of: BTreeMap<String, usize> = BTreeMap::new();
        for &index in &self.masterable {
            let key = name_key(&self.items[index].name);
            let group = *group_of.entry(key).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[group].push(index);
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for candidates in groups {
            let unique: Vec<&Item> = candidates
                .into_iter()
                .map(|index| &self.items[index])
                .filter(|item| seen.insert(item.path.clone()))
                .collect();
            let Some(first) = unique.first() else {
                continue;
            };
            let pick = unique
                .iter()
                .find(|item| held.contains(&item.path))
                .or_else(|| unique.iter().find(|item| !item.components.is_empty()))
                .unwrap_or(first);
            out.push(MasterableGroup {
                pick: pick.path.clone(),
                members: unique.iter().map(|item| item.path.clone()).collect(),
            });
        }
        out
    }

    /// The masterable item a path belongs to (any member of its group), as the planner's
    /// `masterable_by_uid` with nothing held.
    pub fn masterable_pick(&self, path: &str) -> Option<&Item> {
        self.masterable_by_path
            .get(path)
            .map(|index| &self.items[*index])
    }

    /// An item's components merged by path: parts (blueprints, recipe parts, masterable
    /// ingredients) and resources.
    pub fn slots(&self, path: &str) -> Option<Slots> {
        let item = self.item(path)?;
        let (parts, resources) = self.merge_components(item);
        Some(Slots {
            parts: parts
                .into_iter()
                .map(|(component, need)| Slot {
                    path: component.path.clone(),
                    name: component.name.clone(),
                    need,
                })
                .collect(),
            resources,
        })
    }

    /// An item's parts against what is held. `held(ids)` says how many copies the inventory
    /// holds under those ids (built, blueprint and building copies, as the caller counts them).
    /// A masterable part held short of its need is expanded into its own parts times the
    /// shortfall, `depth` levels deep. The resources include every expanded sub-item's.
    pub fn parts(
        &self,
        path: &str,
        depth: usize,
        held: &dyn Fn(&[String]) -> u32,
    ) -> Option<(Vec<PartNode>, Vec<ResourceNeed>)> {
        let item = self.item(path)?;
        let (slots, mut resources) = self.merge_components(item);
        let parts: Vec<PartNode> = slots
            .into_iter()
            .map(|(component, need)| self.make_part(item, component, need, 0, None, depth, held))
            .collect();
        for part in &parts {
            collect_resources(part, &mut resources);
        }
        Some((parts, resources))
    }

    fn is_part(&self, component: &Component) -> bool {
        component.name == "Blueprint"
            || component.path.contains("/Recipes/")
            || self.masterable_by_path.contains_key(&component.path)
            || self.masterable_names.contains(&component.name)
    }

    fn merge_components<'a>(
        &self,
        item: &'a Item,
    ) -> (Vec<(&'a Component, u32)>, Vec<ResourceNeed>) {
        let mut parts: Vec<(&Component, u32)> = Vec::new();
        let mut resources: Vec<ResourceNeed> = Vec::new();
        for component in &item.components {
            if !self.is_part(component) {
                match resources
                    .iter_mut()
                    .find(|need| need.name == component.name && need.path == component.path)
                {
                    Some(need) => need.count += component.count,
                    None => resources.push(ResourceNeed {
                        name: component.name.clone(),
                        path: component.path.clone(),
                        count: component.count,
                    }),
                }
                continue;
            }
            match parts
                .iter_mut()
                .find(|(known, _)| known.path == component.path)
            {
                Some((_, need)) => *need += component.count,
                None => parts.push((component, component.count)),
            }
        }
        (parts, resources)
    }

    #[allow(clippy::too_many_arguments)]
    fn make_part(
        &self,
        parent: &Item,
        component: &Component,
        need: u32,
        level: usize,
        prefix: Option<&str>,
        depth: usize,
        held: &dyn Fn(&[String]) -> u32,
    ) -> PartNode {
        let held_as = self.part_ids(&component.path);
        let have = held(&held_as);
        let (label, short) = match prefix {
            None => (component.name.clone(), component.name.clone()),
            Some(prefix) => (
                format!("for {prefix}: {}", component.name),
                part_name(&parent.name, &component.name),
            ),
        };
        let sub_item = self.masterable_pick(&component.path);
        let mut part = PartNode {
            label,
            short,
            path: component.path.clone(),
            need,
            have,
            held_as,
            sub_path: sub_item.map(|item| item.path.clone()),
            sub: None,
            sub_resources: Vec::new(),
            subparts: Vec::new(),
        };
        if let Some(sub) = sub_item
            && have < need
            && level < depth
        {
            let short = need - have;
            let (sub_slots, sub_resources) = self.merge_components(sub);
            part.sub = Some(sub.name.clone());
            part.subparts = sub_slots
                .into_iter()
                .map(|(component, sub_need)| {
                    self.make_part(
                        sub,
                        component,
                        sub_need * short,
                        level + 1,
                        Some(&sub.name),
                        depth,
                        held,
                    )
                })
                .collect();
            part.sub_resources = sub_resources
                .into_iter()
                .map(|need| ResourceNeed {
                    count: need.count * short,
                    ..need
                })
                .collect();
        }
        part
    }
}

/// The game's own ceiling: no mod or arcane ranks past 10.
const HIGHEST_REAL_RANK: u32 = 10;

fn fusion_max_rank(item: &WfcdItem) -> Option<u32> {
    let rank = match item.category.as_str() {
        "Arcanes" => item
            .level_stats
            .as_ref()
            .and_then(|stats| (stats.len() as u32).checked_sub(1)),
        _ => item.fusion_limit,
    };
    rank.filter(|rank| *rank <= HIGHEST_REAL_RANK)
}

fn collect_resources(part: &PartNode, out: &mut Vec<ResourceNeed>) {
    out.extend(part.sub_resources.iter().cloned());
    for sub in &part.subparts {
        collect_resources(sub, out);
    }
}

fn add_ingredient(ingredients: &mut Vec<Ingredient>, path: String, count: u32) {
    match ingredients.iter_mut().find(|known| known.path == path) {
        Some(known) => known.count += count,
        None => ingredients.push(Ingredient { path, count }),
    }
}

fn is_masterable_goal(item: &WfcdItem) -> bool {
    item.masterable
        && MASTER_CATEGORIES.contains(&item.category.as_str())
        && !MODULAR_TYPES.contains(&item.item_type.as_str())
        && !UNOBTAINABLE.contains(&item.name.as_str())
        // Moa and Hound parts are listed as masterable but are built into one companion.
        && !item.name.ends_with(" Moa")
        && !item.name.ends_with(" Hound")
}

fn name_key(name: &str) -> String {
    let mut parts: Vec<&str> = name.split(" & ").collect();
    parts.sort_unstable();
    parts.join(" & ")
}

/// Void Traces to refine an Intact relic to this refinement.
fn refinement_traces(refinement: Refinement) -> u32 {
    match refinement {
        Refinement::Intact => 0,
        Refinement::Exceptional => 25,
        Refinement::Flawless => 50,
        Refinement::Radiant => 100,
    }
}

/// Adversary weapons filed outside their family's path (checked against the catalog: each
/// path's entry is the named weapon).
const KUVA_ELSEWHERE: [&str; 4] = [
    "/Lotus/Weapons/Grineer/Bows/GrnBow/GrnBowWeapon", // Kuva Bramma
    "/Lotus/Weapons/Grineer/HeavyWeapons/GrnHeavyGrenadeLauncher", // Kuva Ayanga
    "/Lotus/Weapons/Grineer/LongGuns/GrnKuvaLichRifle/GrnKuvaLichRifleWeapon", // Kuva Chakkhurr
    "/Lotus/Weapons/Grineer/Melee/GrnKuvaLichScythe/GrnKuvaLichScytheWeapon", // Kuva Shildeg
];
const TENET_ELSEWHERE: [&str; 3] = [
    "/Lotus/Weapons/Corpus/LongGuns/CrpBriefcaseLauncher/CrpBriefcaseLauncher", // Tenet Envoy
    "/Lotus/Weapons/Corpus/Pistols/CrpBriefcaseAkimbo/CrpBriefcaseAkimboPistol", // Tenet Diplos
    "/Lotus/Weapons/Corpus/Pistols/CrpIgniterPistol/CrpIgniterPistol",          // Tenet Spirex
];
/// Tenet weapons no Sister carries: only Ergo Glast sells them (the planner's
/// `TENET_GLAST_ONLY`: Ferrox, Livia, Agendus, Exec, Grigori). F14 adds his offer.
const TENET_GLAST_ONLY: [&str; 5] = [
    "/Lotus/Weapons/Corpus/BoardExec/Primary/CrpBEFerrox/CrpBEFerrox",
    "/Lotus/Weapons/Corpus/Melee/CrpBriefcase2HKatana/CrpBriefcase2HKatana",
    "/Lotus/Weapons/Corpus/Melee/ShieldAndSword/CrpHammerShield/CrpHammerShield",
    "/Lotus/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash",
    "/Lotus/Weapons/Corpus/Melee/CrpBriefcaseScythe/CrpBriefcaseScythe",
];

/// Kuva Lich, Sister of Parvos and Technocyte Coda weapons, by path only: the family's folder,
/// or the listed paths filed elsewhere. Ergo Glast's Tenet exclusives are not Sister weapons.
fn adversary_weapon(item: &Item) -> Option<Adversary> {
    let path = item.path.as_str();
    if TENET_GLAST_ONLY.contains(&path) {
        None
    } else if path.contains("/Weapons/Grineer/KuvaLich/") || KUVA_ELSEWHERE.contains(&path) {
        Some(Adversary::KuvaLich)
    } else if path.contains("/Weapons/Corpus/BoardExec/") || TENET_ELSEWHERE.contains(&path) {
        Some(Adversary::SisterOfParvos)
    } else if path.contains("/Weapons/Infested/InfestedLich/") {
        Some(Adversary::TechnocyteCoda)
    } else {
        None
    }
}

/// "Axi A5 Relic (Radiant)": a relic reward, which the relic table covers.
fn is_relic_location(location: &str) -> bool {
    location
        .split(' ')
        .next()
        .is_some_and(|era| path::ERAS.contains(&era))
        && location.contains(" Relic")
}

/// plan.py's `re.search(r"Location:\s*(.+)", description)`: the first "Location:", then the
/// next line with text (`\s*` crosses line breaks), trimmed; resources only.
fn resource_location(item: &WfcdItem) -> Option<String> {
    if !matches!(item.category.as_str(), "Misc" | "Resources") {
        return None;
    }
    let (_, rest) = item.description.as_deref()?.split_once("Location:")?;
    let line = rest.trim_start().lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_owned())
}
