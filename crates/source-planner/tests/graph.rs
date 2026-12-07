//! Facts read from F1's real item graph, built from its cut fixtures (WFCD, DE's recipes and the
//! official drop tables).

use std::collections::BTreeMap;
use std::path::Path;

use item_graph::{Exports, ItemGraph};
use source_planner::wiki::{WikiCache, WikiEntry};
use source_planner::{
    Holdings, Need, PlanInput, Prices, Route, Sources, WikiText, facts_from_graph, plan,
};

const GARUDA_PRIME_CHASSIS: &str =
    "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisComponent";
const GARUDA_PRIME_CHASSIS_BP: &str =
    "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint";
const ALLOY_PLATE: &str = "/Lotus/Types/Items/MiscItems/AlloyPlate";
const AKVASTO_PRIME_LINK: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../item-graph/tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn graph() -> ItemGraph {
    ItemGraph::from_exports(Exports {
        catalog: &fixture("fixture-catalog.json"),
        relics: &fixture("fixture-relics.json"),
        recipes: Some(&fixture("fixture-recipes.json")),
        drop_tables: Some(&fixture("fixture-drop-tables.json")),
    })
    .unwrap()
}

#[test]
fn a_part_carries_its_graph_name_sources_and_build() {
    let graph = graph();
    let facts = facts_from_graph(&graph, [GARUDA_PRIME_CHASSIS], None);
    let chassis = &facts[GARUDA_PRIME_CHASSIS];
    assert_eq!(chassis.name, "Garuda Prime Chassis");
    assert_eq!(chassis.sources, graph.sources(GARUDA_PRIME_CHASSIS));
    let build = chassis.build.as_ref().expect("DE's export has the recipe");
    assert_eq!(build.blueprint.as_deref(), Some(GARUDA_PRIME_CHASSIS_BP));
    assert_eq!(
        (build.credits, build.build_secs),
        (Some(15_000), Some(43_200))
    );
    let alloy = build
        .ingredients
        .iter()
        .find(|i| i.path == ALLOY_PLATE)
        .expect("alloy plate");
    assert_eq!(alloy.count, 5_500);
    assert!(!alloy.name.is_empty());
    assert_eq!(chassis.wiki, None);
}

#[test]
fn a_path_the_graph_lacks_is_named_by_its_path_with_nothing_known() {
    let path = "/Lotus/Some/Unknown/Thing";
    let facts = facts_from_graph(&graph(), [path], None);
    let unknown = &facts[path];
    assert_eq!(unknown.name, path);
    assert!(unknown.sources.is_empty());
    assert_eq!(unknown.build, None);
}

#[test]
fn the_cached_wiki_text_is_attached_by_name_and_an_empty_answer_is_not() {
    let mut cache = WikiCache::default();
    cache.insert(
        "Garuda Prime Chassis".to_owned(),
        WikiEntry {
            text: "Synthetic acquisition text.".to_owned(),
            url: "https://wiki.warframe.com/w/Garuda_Prime".to_owned(),
            fetched: 1_796_000_000,
            version: 1,
        },
    );
    let unknown = "/Lotus/Some/Unknown/Thing";
    cache.insert(unknown.to_owned(), WikiEntry::default());
    let facts = facts_from_graph(&graph(), [GARUDA_PRIME_CHASSIS, unknown], Some(&cache));
    assert_eq!(
        facts[GARUDA_PRIME_CHASSIS].wiki,
        Some(WikiText {
            text: "Synthetic acquisition text.".to_owned(),
            url: "https://wiki.warframe.com/w/Garuda_Prime".to_owned(),
        })
    );
    assert_eq!(facts[unknown].wiki, None);
}

#[test]
fn the_graph_facts_plan_a_relic_route() {
    let graph = graph();
    let needs = vec![Need {
        path: AKVASTO_PRIME_LINK.to_owned(),
        count: 1,
        ..Need::default()
    }];
    let facts = facts_from_graph(&graph, needs.iter().map(|n| n.path.as_str()), None);
    let view = plan(&PlanInput {
        needs: &needs,
        facts: &facts,
        holdings: &Holdings::default(),
        prices: &Prices {
            live_total: BTreeMap::new(),
            daily: BTreeMap::new(),
        },
        stock: &[],
        sources: Sources::Everything,
    });
    assert!(view.no_source.is_empty());
    let item = &view.items[0];
    assert_eq!(item.name, "Akvasto Prime Link");
    // Axi A5 is vaulted, and an unknown inventory may still hold one.
    assert!(
        item.routes.iter().any(|r| matches!(
            r,
            Route::Relic { relic_name, vaulted: true, held: None, .. } if relic_name == "Axi A5"
        )),
        "{:?}",
        item.routes
    );
    assert!(item.vaulted);
}
