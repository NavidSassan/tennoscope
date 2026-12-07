//! The adapter on F1's committed cut of the real exports (`crates/item-graph/tests/fixtures`).

use item_graph::{Exports, ItemGraph};
use relic_planner::{Refinement, adapt};

fn fixture(name: &str) -> Vec<u8> {
    let path = format!(
        "{}/../item-graph/tests/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn graph() -> ItemGraph {
    ItemGraph::from_exports(Exports {
        catalog: &fixture("fixture-catalog.json"),
        relics: &fixture("fixture-relics.json"),
        recipes: None,
        drop_tables: Some(&fixture("fixture-drop-tables.json")),
    })
    .unwrap()
}

const AXI_A1: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionEBronze";
const REQUIEM_ETERNA: &str = "/Lotus/Types/Game/Projections/T5VoidProjectionImmortalOmniA";

#[test]
fn relics_carry_f1s_vault_decision_and_all_four_chances() {
    let graph = graph();
    let relics = adapt::relics(&graph);
    let by_name = |n: &str| relics.iter().find(|r| r.name == n).unwrap();

    // relic-generation.json calls Axi S20 unvaulted; no current mission or bounty drops it.
    assert!(by_name("Axi S20").vaulted);
    let a1 = by_name("Axi A1");
    assert_eq!(a1.path, AXI_A1);
    let barrel = a1
        .rewards
        .iter()
        .find(|w| w.name == "Akstiletto Prime Barrel")
        .unwrap();
    assert_eq!(barrel.chances, [11.0, 13.0, 17.0, 20.0]);
    assert!(
        barrel
            .path
            .as_deref()
            .unwrap()
            .ends_with("AkstilettoPrimeBarrel")
    );

    // Requiem Eterna has one chance, the same at every refinement: refining never gains.
    let eterna = by_name("Requiem Eterna Relic");
    assert_eq!(eterna.path, REQUIEM_ETERNA);
    let lohk = eterna.rewards.iter().find(|w| w.name == "Lohk").unwrap();
    assert_eq!(lohk.chances, [9.5; 4]);
}

/// Both WFCD files call Axi C13 vaulted and list no location for it; the official drop tables
/// have current missions, which is why F1 calls it unvaulted. The farm list must name one of
/// them, so the routes are F1's sources, not WFCD's raw list.
#[test]
fn a_relics_farm_routes_are_f1s_sources_best_first() {
    let graph = graph();
    let relics = adapt::relics(&graph);
    let c13 = relics.iter().find(|r| r.name == "Axi C13").unwrap();
    assert!(!c13.vaulted);
    let best = c13.locations.first().expect("a farm route");
    assert_eq!(
        (best.location.as_str(), best.chance),
        ("Sedna/Berehynia (Interception), Rotation B", 12.5)
    );
    // Rotation C of the same node pays the same 12.5%; B comes sooner, so it leads.
    assert!(
        c13.locations
            .iter()
            .any(|l| l.location == "Sedna/Berehynia (Interception), Rotation C" && l.chance == 12.5)
    );
    assert!(
        c13.locations.windows(2).all(|w| w[0].chance >= w[1].chance),
        "best chance first"
    );
    // A vaulted relic has no route, whatever WFCD's stale list says.
    let s20 = relics.iter().find(|r| r.name == "Axi S20").unwrap();
    assert!(s20.locations.is_empty(), "{:?}", s20.locations);
}

#[test]
fn held_relics_are_decoded_by_path_and_refinement() {
    let graph = graph();
    let rows = [
        ("/Lotus/Types/Game/Projections/T4VoidProjectionESilver", 2),
        ("/Lotus/Types/Game/Projections/T4VoidProjectionEPlatinum", 1),
        (AXI_A1, 3),
        // A zero row (sold or used) and rows that aren't relics are skipped.
        ("/Lotus/Types/Game/Projections/T4VoidProjectionEGold", 0),
        ("/Lotus/Types/Items/MiscItems/VoidTearDrop", 489),
        (REQUIEM_ETERNA, 4),
    ];
    let held = adapt::held(&graph, rows);
    assert_eq!(held.len(), 2, "{held:?}");
    assert_eq!(held[AXI_A1], [3, 2, 0, 1]);
    assert_eq!(held[REQUIEM_ETERNA][Refinement::Intact.index()], 4);
}
