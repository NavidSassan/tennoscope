//! Builds already paid for, nested ingredient weapons and DE's alternative recipes, on F1's
//! fixtures cut from the real WFCD catalog and DE's ExportRecipes.

use std::path::PathBuf;

use completion::{Holding, Holdings, SetProgress, SetsReport, State};
use item_graph::{Exports, ItemGraph};
use warframe_domain::Category;

const WF: &str = "/Lotus/Types/Recipes/WarframeRecipes/";
const GARUDA_PRIME: &str = "/Lotus/Powersuits/Garuda/GarudaPrime";
const AKMAGNUS_PRIME: &str = "/Lotus/Weapons/Tenno/Akimbo/DualMagnusPrime";
const MAGNUS_PRIME: &str = "/Lotus/Weapons/Tenno/Pistols/PrimeMagnus/PrimeMagnusWeapon";
const MAGNUS_BP: &str = "/Lotus/Types/Recipes/Weapons/MagnusPrimeBlueprint";
const DETRON: &str = "/Lotus/Weapons/Corpus/Pistols/CorpusHandShotgun/CorpusHandCannon";
const DETRON_ALT_BP: &str = "/Lotus/Types/Recipes/Weapons/CorpusHandcannonBlueprint";
const CELL: &str = "/Lotus/Types/Items/MiscItems/OrokinCell";

fn graph() -> ItemGraph {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../item-graph/tests/fixtures");
    let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
    ItemGraph::from_exports(Exports {
        catalog: &read("fixture-catalog.json"),
        relics: &read("fixture-relics.json"),
        recipes: Some(&read("fixture-recipes.json")),
        drop_tables: None,
    })
    .unwrap()
}

fn holdings(rows: &[(&str, u32, Option<u32>)]) -> Holdings {
    let mut holdings = Holdings::default();
    for &(path, quantity, pending) in rows {
        let category = if path.contains("/Recipes/") {
            Category::PrimePart
        } else {
            Category::Weapon
        };
        holdings.add(
            path,
            Holding {
                quantity,
                mastered: false,
                category: Some(category),
                pending,
            },
        );
    }
    holdings
}

fn set<'a>(report: &'a SetsReport, path: &str) -> &'a SetProgress {
    report.sets.iter().find(|set| set.path == path).unwrap()
}

fn resources(set: &SetProgress) -> Vec<(&str, u64)> {
    set.build_resources
        .iter()
        .map(|r| (r.path.as_str(), r.needed))
        .collect()
}

/// Chassis and Systems built, Neuroptics building: only the main build is left to pay.
#[test]
fn paid_component_builds_cost_nothing_again() {
    let chassis = format!("{WF}GarudaPrimeChassisComponent");
    let systems = format!("{WF}GarudaPrimeSystemsComponent");
    let helmet_bp = format!("{WF}GarudaPrimeHelmetBlueprint");
    for helmet_bp_held in [0, 1] {
        let h = holdings(&[
            (&chassis, 1, None),
            (&systems, 1, None),
            (&helmet_bp, helmet_bp_held, Some(1)),
        ]);
        let report = completion::sets(&graph(), &h);
        let garuda = set(&report, GARUDA_PRIME);
        assert_eq!(
            garuda.credits_needed, 25_000,
            "spare BP held: {helmet_bp_held}"
        );
        assert_eq!(resources(garuda), [(CELL, 5)]);
        // The spare Neuroptics blueprint isn't needed: a copy is already building.
        assert!(garuda.to_build.is_empty(), "{:?}", garuda.to_build);
        // With a spare blueprint in hand the set isn't waiting on the Foundry (F10's rule).
        let awaiting: &[String] = if helmet_bp_held == 0 {
            std::slice::from_ref(&helmet_bp)
        } else {
            &[]
        };
        assert_eq!(garuda.awaiting, awaiting);
    }
}

/// An empty Akmagnus Prime costs its own build plus two Magnus Prime builds.
#[test]
fn short_ingredient_weapons_are_priced_as_their_own_builds() {
    let report = completion::sets(&graph(), &Holdings::default());
    let akmagnus = set(&report, AKMAGNUS_PRIME);
    assert_eq!(akmagnus.credits_needed, 45_000);
    assert_eq!(resources(akmagnus), [(CELL, 20)]);
}

/// Two Magnus Prime building meet Akmagnus Prime's need; two loose blueprints don't.
#[test]
fn building_ingredient_weapons_count_but_loose_blueprints_do_not() {
    let building = holdings(&[(MAGNUS_BP, 0, Some(2))]);
    let report = completion::sets(&graph(), &building);
    let akmagnus = set(&report, AKMAGNUS_PRIME);
    assert!(
        akmagnus
            .missing_parts
            .iter()
            .all(|p| p.path != MAGNUS_PRIME)
    );
    assert_eq!(akmagnus.awaiting, [MAGNUS_BP]);
    assert_eq!(akmagnus.state, State::SomeParts);
    assert_eq!(akmagnus.credits_needed, 15_000);
    assert!(
        report
            .needs()
            .iter()
            .all(|n| !n.path.contains("MagnusPrime") || n.path.contains("Akmagnus"))
    );

    let loose = holdings(&[(MAGNUS_BP, 2, Some(0))]);
    let report = completion::sets(&graph(), &loose);
    let akmagnus = set(&report, AKMAGNUS_PRIME);
    let magnus = akmagnus
        .missing_parts
        .iter()
        .find(|p| p.path == MAGNUS_PRIME)
        .unwrap();
    assert_eq!((magnus.held, magnus.needed), (0, 2));
    assert!(akmagnus.awaiting.is_empty());
    // The loose blueprints are reserved for the two Magnus Prime builds Akmagnus expands into.
    assert_eq!(report.reserved().get(MAGNUS_BP), Some(&2));
}

/// DE lists a second Detron blueprint whose ingredients are resources only.
#[test]
fn alternative_blueprint_building_is_building() {
    let h = holdings(&[(DETRON_ALT_BP, 0, Some(1))]);
    let report = completion::sets(&graph(), &h);
    assert_eq!(set(&report, DETRON).state, State::Building);
    assert!(report.needs().iter().all(|n| !n.path.contains("Detron")));
}

#[test]
fn held_alternative_blueprint_is_planned_with_its_own_ingredients() {
    let h = holdings(&[(DETRON_ALT_BP, 1, Some(0))]);
    let report = completion::sets(&graph(), &h);
    let detron = set(&report, DETRON);
    assert_eq!(detron.blueprint.as_deref(), Some(DETRON_ALT_BP));
    assert_eq!(detron.state, State::AllParts);
    assert!(
        detron.missing_parts.is_empty(),
        "{:?}",
        detron.missing_parts
    );
    assert_eq!(detron.credits_needed, 25_000);
    // DE's ingredients, not the WFCD recipe's Orokin Cells. Names come from the catalog,
    // which F1's cut doesn't carry for these resources, so compare paths.
    let mut paths: Vec<&str> = detron
        .missing_resources
        .iter()
        .map(|r| r.path.rsplit('/').next().unwrap())
        .collect();
    paths.sort_unstable();
    assert_eq!(paths, ["Circuits", "Neurode", "PolymerBundle", "Salvage"]);
    // The same recipe everywhere: no Detron part is a leaf or a need, and the held
    // blueprint is reserved for it.
    assert!(
        detron.missing_leaves.is_empty(),
        "{:?}",
        detron.missing_leaves
    );
    assert!(report.needs().iter().all(|n| !n.path.contains("Detron")));
    assert_eq!(report.reserved().get(DETRON_ALT_BP), Some(&1));
}

/// One pending Magnus Prime build is one weapon, not also the second weapon's blueprint.
/// (pending, loose) -> (Magnus held, Magnus BP still needed, Magnus BP reserved).
#[test]
fn a_pending_build_counts_once() {
    let barrel = "/Lotus/Types/Recipes/Weapons/WeaponParts/MagnusPrimeBarrel";
    for (pending, loose, held, bp_needed, bp_reserved) in [
        (0, 0, 0, 2, None),
        (1, 0, 1, 1, None),
        (2, 0, 2, 0, None),
        (1, 1, 1, 0, Some(1)),
    ] {
        let case = format!("pending {pending}, loose {loose}");
        let h = holdings(&[(MAGNUS_BP, loose, Some(pending))]);
        let report = completion::sets(&graph(), &h);
        let akmagnus = set(&report, AKMAGNUS_PRIME);
        let magnus_held = akmagnus
            .missing_parts
            .iter()
            .find(|p| p.path == MAGNUS_PRIME)
            .map_or(2, |p| p.held);
        assert_eq!(magnus_held, held, "{case}");
        let leaf = |path: &str| {
            akmagnus
                .missing_leaves
                .iter()
                .find(|p| p.path == path)
                .map_or(0, |p| p.needed - p.held)
        };
        assert_eq!(leaf(MAGNUS_BP), bp_needed, "{case}");
        assert_eq!(leaf(barrel), 2 - held, "{case}");
        let need = |path: &str| {
            report
                .needs()
                .into_iter()
                .find(|n| n.path == path)
                .map_or(0, |n| n.count)
        };
        assert_eq!(need(MAGNUS_BP), bp_needed, "{case}");
        assert_eq!(
            report.reserved().get(MAGNUS_BP).copied(),
            bp_reserved,
            "{case}"
        );
    }
}
