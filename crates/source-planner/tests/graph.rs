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
    assert_eq!(chassis.recipes.len(), 1);
    let build = &chassis.recipes[0];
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

/// A resource has no drop list; the catalog's "Location:" line is all that says where it is.
/// The cut fixture drops descriptions, so this is the real catalog's entry.
#[test]
fn a_resource_carries_the_catalogs_location_line() {
    const OROKIN_CELL: &str = "/Lotus/Types/Items/MiscItems/OrokinCell";
    let catalog = br#"[{"uniqueName":"/Lotus/Types/Items/MiscItems/OrokinCell","name":"Orokin Cell","category":"Misc","description":"Ancient energy cell from the Orokin era.\n\nLocation: Ceres, Saturn, and Deimos"}]"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog,
        relics: b"[]",
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let facts = facts_from_graph(&graph, [OROKIN_CELL], None);
    assert_eq!(
        facts[OROKIN_CELL].location.as_deref(),
        Some("Ceres, Saturn, and Deimos")
    );
}

#[test]
fn a_path_the_graph_lacks_is_named_by_its_path_with_nothing_known() {
    let path = "/Lotus/Some/Unknown/Thing";
    let facts = facts_from_graph(&graph(), [path], None);
    let unknown = &facts[path];
    assert_eq!(unknown.name, path);
    assert!(unknown.sources.is_empty());
    assert!(unknown.recipes.is_empty());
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

/// Seen in the running app: "Build: /Lotus/…/DuviriRifleBarrelBlueprint 0/1". The blueprint is
/// not one of the needed paths, so its name has to come with the facts all the same.
#[test]
fn a_build_names_its_blueprint_not_its_path() {
    let view = run(&graph(), GARUDA_PRIME_CHASSIS, 1, &Holdings::default());
    let blueprint = view.items[0]
        .routes
        .iter()
        .find_map(|route| match route {
            Route::Craft { build, .. } => build.blueprint.clone(),
            _ => None,
        })
        .expect("a craft route with a blueprint");
    assert_eq!(blueprint.path, GARUDA_PRIME_CHASSIS_BP);
    assert_eq!(blueprint.name, "Garuda Prime Chassis Blueprint");
}

fn run(
    graph: &ItemGraph,
    path: &str,
    count: u32,
    holdings: &Holdings,
) -> source_planner::RoutesView {
    let needs = vec![Need {
        path: path.to_owned(),
        count,
        ..Need::default()
    }];
    let facts = facts_from_graph(graph, [path], None);
    plan(&PlanInput {
        needs: &needs,
        facts: &facts,
        holdings,
        prices: &Prices::default(),
        stock: &[],
        sources: Sources::Everything,
    })
}

fn holding(counts: &[(&str, u64)], credits: u64) -> Holdings {
    Holdings {
        counts: Some(counts.iter().map(|(p, n)| ((*p).to_owned(), *n)).collect()),
        credits: Some(credits),
        ..Holdings::default()
    }
}

const ALLOY: &str = "/Lotus/Types/Items/Gems/Eidolon/CommonOreAAlloyAItem";
const ALLOY_BP: &str = "/Lotus/Types/Recipes/EidolonRecipes/Prospecting/CommonOreAAlloyABlueprint";

#[test]
fn an_alloy_blueprint_builds_both_batches_of_twenty() {
    // DE: 20 per build for 20 ore, 200 Cryotic, 50 Rubedo and 1,000cr; the blueprint is kept.
    let held = holding(
        &[
            (ALLOY_BP, 1),
            ("/Lotus/Types/Items/Gems/Eidolon/CommonOreAItem", 40),
            ("/Lotus/Types/Items/MiscItems/Cryotic", 400),
            ("/Lotus/Types/Items/MiscItems/Rubedo", 100),
        ],
        2_000,
    );
    let view = run(&graph(), ALLOY, 21, &held);
    let item = &view.items[0];
    let build = item.build.as_ref().unwrap();
    assert_eq!((build.builds, build.credits), (2, Some(2_000)));
    assert_eq!(build.blueprint.as_ref().unwrap().needed, 1);
    assert!(
        matches!(
            item.routes[0],
            Route::Craft {
                blueprint_held: true,
                ready: true,
                ..
            }
        ),
        "{:?}",
        item.routes
    );
}

const DETRON: &str = "/Lotus/Weapons/Corpus/Pistols/CorpusHandShotgun/CorpusHandCannon";
const DETRON_BP: &str = "/Lotus/Types/Recipes/Weapons/DetronBlueprint";
const HANDCANNON_BP: &str = "/Lotus/Types/Recipes/Weapons/CorpusHandcannonBlueprint";

fn leading_craft(view: &source_planner::RoutesView) -> (String, bool, Option<u64>) {
    match &view.items[0].routes[0] {
        Route::Craft { ready, build, .. } => (
            build.blueprint.as_ref().unwrap().path.clone(),
            *ready,
            build.credits,
        ),
        other => panic!("expected a craft route first, got {other:?}"),
    }
}

#[test]
fn the_detron_recipe_you_hold_is_the_one_planned() {
    let graph = graph();
    let parts = holding(
        &[
            (DETRON_BP, 1),
            ("/Lotus/Types/Recipes/Weapons/WeaponParts/DetronBarrel", 1),
            ("/Lotus/Types/Recipes/Weapons/WeaponParts/DetronReceiver", 1),
            ("/Lotus/Types/Items/MiscItems/OrokinCell", 10),
        ],
        15_000,
    );
    let view = run(&graph, DETRON, 1, &parts);
    assert_eq!(
        leading_craft(&view),
        (DETRON_BP.to_owned(), true, Some(15_000))
    );
    assert_eq!(view.items[0].build.as_ref().unwrap().credits, Some(15_000));

    let resources = holding(
        &[
            (HANDCANNON_BP, 1),
            ("/Lotus/Types/Items/MiscItems/Neurode", 5),
            ("/Lotus/Types/Items/MiscItems/Circuits", 700),
            ("/Lotus/Types/Items/MiscItems/Salvage", 600),
            ("/Lotus/Types/Items/MiscItems/PolymerBundle", 500),
        ],
        25_000,
    );
    let view = run(&graph, DETRON, 1, &resources);
    assert_eq!(
        leading_craft(&view),
        (HANDCANNON_BP.to_owned(), true, Some(25_000))
    );
}

#[test]
fn a_wiki_entry_two_items_share_a_name_with_is_attached_to_neither() {
    let original = "/Lotus/Weapons/Tenno/Grimoire/TnGrimoire";
    let doppelganger = "/Lotus/Weapons/Tenno/Grimoire/TnDoppelgangerGrimoire";
    let mut cache = WikiCache::default();
    cache.insert(
        "Grimoire".to_owned(),
        WikiEntry {
            text: "Synthetic acquisition text.".to_owned(),
            url: "https://wiki.warframe.com/w/Grimoire".to_owned(),
            fetched: 1_796_000_000,
            version: 1,
        },
    );
    let facts = facts_from_graph(&graph(), [original, doppelganger], Some(&cache));
    assert_eq!(facts[original].name, "Grimoire");
    assert_eq!(facts[doppelganger].name, "Grimoire");
    assert_eq!(facts[original].wiki, None);
    assert_eq!(facts[doppelganger].wiki, None);
}

/// Cut from the real catalog (2026-12-06): two Boot Trophies whose blueprints are both "Boot
/// Trophy Blueprint", and Pride, whose two blades are both "Pride Blade".
const COLLIDING: &str = r#"[
 {"uniqueName": "/Lotus/Types/Items/ShipDecos/BothRareBootTrophy", "name": "Boot Trophy", "category": "Skins", "type": "Ship Decoration",
  "components": [{"uniqueName": "/Lotus/Types/Items/Fish/Eidolon/TrophyBlueprints/BothRareBootTrophyBlueprint", "name": "Blueprint", "itemCount": 1}]},
 {"uniqueName": "/Lotus/Types/Items/ShipDecos/Venus/CrewmanBootTrophy", "name": "Boot Trophy", "category": "Skins", "type": "Ship Decoration",
  "components": [{"uniqueName": "/Lotus/Types/Items/Fish/Solaris/TrophyBlueprints/CrewmanBootTrophyBlueprint", "name": "Blueprint", "itemCount": 1}]},
 {"uniqueName": "/Lotus/Weapons/Tenno/Melee/HeavyScythe/TnOrionSiriusScythe/TnSiriusScytheWeapon", "name": "Pride", "category": "Melee", "type": "Melee",
  "components": [
   {"uniqueName": "/Lotus/Types/Recipes/Weapons/WeaponParts/SiriusScytheBlade", "name": "Blade", "itemCount": 1},
   {"uniqueName": "/Lotus/Types/Recipes/Weapons/SiriusScytheBlueprint", "name": "Blueprint", "itemCount": 1},
   {"uniqueName": "/Lotus/Types/Recipes/Weapons/WeaponParts/SiriusScytheHandle", "name": "Handle", "itemCount": 1},
   {"uniqueName": "/Lotus/Types/Recipes/Weapons/WeaponParts/OrionScytheBlade", "name": "Blade", "itemCount": 1}]}
]"#;

fn wiki_entry(page: &str) -> WikiEntry {
    WikiEntry {
        text: "Synthetic acquisition text.".to_owned(),
        url: format!("https://wiki.warframe.com/w/{page}"),
        fetched: 1_796_000_000,
        version: 1,
    }
}

#[test]
fn a_component_sharing_its_name_gets_no_wiki_text_even_asked_for_alone() {
    let graph = ItemGraph::from_exports(Exports {
        catalog: COLLIDING.as_bytes(),
        relics: b"[]",
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let mut cache = WikiCache::default();
    for name in ["Boot Trophy Blueprint", "Pride Blade", "Pride Handle"] {
        cache.insert(name.to_owned(), wiki_entry(name));
    }
    for (path, name) in [
        (
            "/Lotus/Types/Items/Fish/Eidolon/TrophyBlueprints/BothRareBootTrophyBlueprint",
            "Boot Trophy Blueprint",
        ),
        (
            "/Lotus/Types/Items/Fish/Solaris/TrophyBlueprints/CrewmanBootTrophyBlueprint",
            "Boot Trophy Blueprint",
        ),
        (
            "/Lotus/Types/Recipes/Weapons/WeaponParts/SiriusScytheBlade",
            "Pride Blade",
        ),
        (
            "/Lotus/Types/Recipes/Weapons/WeaponParts/OrionScytheBlade",
            "Pride Blade",
        ),
    ] {
        let facts = facts_from_graph(&graph, [path], Some(&cache));
        assert_eq!(facts[path].name, name);
        assert_eq!(facts[path].wiki, None, "{path}");
    }
    // A name one path holds alone keeps its text.
    let handle = "/Lotus/Types/Recipes/Weapons/WeaponParts/SiriusScytheHandle";
    let facts = facts_from_graph(&graph, [handle], Some(&cache));
    assert_eq!(facts[handle].name, "Pride Handle");
    assert!(facts[handle].wiki.is_some());
}
