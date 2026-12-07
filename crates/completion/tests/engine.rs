//! The spec's rules (requirements.md F4) on a small synthetic catalog, by path. These cover
//! what the recorded DB copy can't: Foundry builds (schema v6 `pending`), the six states,
//! component credits and resources, and plan.py's allocation of needs.

use completion::{Holding, Holdings, State};
use item_graph::{Exports, ItemGraph};
use warframe_domain::Category;

const WF: &str = "/Lotus/Types/Recipes/WarframeRecipes/";
const FRAME: &str = "/Lotus/Powersuits/Test/TestPrime";
const MAGNUS: &str = "/Lotus/Weapons/Test/MagnusPrime";
const AKMAGNUS: &str = "/Lotus/Weapons/Test/AkmagnusPrime";
const WP: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/";
const CELL: &str = "/Lotus/Types/Items/MiscItems/OrokinCell";
const PLASTIDS: &str = "/Lotus/Types/Items/MiscItems/Plastids";

fn graph() -> ItemGraph {
    let catalog = serde_json::json!([
        {"uniqueName": FRAME, "name": "Test Prime", "category": "Warframes", "type": "Warframe",
         "isPrime": true, "masterable": true, "buildPrice": 25000, "buildTime": 259200,
         "components": [
            {"uniqueName": format!("{WF}TestPrimeBlueprint"), "name": "Blueprint", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeChassisComponent"), "name": "Chassis", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeHelmetComponent"), "name": "Neuroptics", "itemCount": 1},
            {"uniqueName": format!("{WF}TestPrimeSystemsComponent"), "name": "Systems", "itemCount": 1},
            {"uniqueName": CELL, "name": "Orokin Cell", "itemCount": 5}
         ]},
        {"uniqueName": MAGNUS, "name": "Magnus Prime", "category": "Secondary", "type": "Pistol",
         "isPrime": true, "masterable": true, "buildPrice": 15000,
         "components": [
            {"uniqueName": "/Lotus/Types/Recipes/Weapons/MagnusPrimeBlueprint", "name": "Blueprint", "itemCount": 1},
            {"uniqueName": format!("{WP}MagnusPrimeBarrel"), "name": "Barrel", "itemCount": 1}
         ]},
        {"uniqueName": AKMAGNUS, "name": "Akmagnus Prime", "category": "Secondary", "type": "Pistol",
         "isPrime": true, "masterable": true, "buildPrice": 15000,
         "components": [
            {"uniqueName": "/Lotus/Types/Recipes/Weapons/AkmagnusPrimeBlueprint", "name": "Blueprint", "itemCount": 1},
            {"uniqueName": MAGNUS, "name": "Magnus Prime", "itemCount": 1},
            {"uniqueName": MAGNUS, "name": "Magnus Prime", "itemCount": 1}
         ]},
        {"uniqueName": CELL, "name": "Orokin Cell", "category": "Misc", "type": "Resource"},
        {"uniqueName": PLASTIDS, "name": "Plastids", "category": "Misc", "type": "Resource"}
    ]);
    // DE's component recipes: each Warframe part costs 15,000 credits and 100 Plastids.
    let component = |part: &str| {
        serde_json::json!({
            "uniqueName": format!("{WF}TestPrime{part}Blueprint"),
            "resultType": format!("{WF}TestPrime{part}Component"),
            "buildPrice": 15000, "buildTime": 43200, "num": 1,
            "ingredients": [{"ItemType": PLASTIDS, "ItemCount": 100}]
        })
    };
    let recipes = serde_json::json!({"ExportRecipes": [
        {"uniqueName": format!("{WF}TestPrimeBlueprint"), "resultType": FRAME,
         "buildPrice": 25000, "buildTime": 259200, "num": 1,
         "ingredients": [
            {"ItemType": format!("{WF}TestPrimeChassisComponent"), "ItemCount": 1},
            {"ItemType": format!("{WF}TestPrimeHelmetComponent"), "ItemCount": 1},
            {"ItemType": format!("{WF}TestPrimeSystemsComponent"), "ItemCount": 1},
            {"ItemType": CELL, "ItemCount": 5}
         ]},
        component("Chassis"), component("Helmet"), component("Systems")
    ]});
    ItemGraph::from_exports(Exports {
        catalog: &serde_json::to_vec(&catalog).unwrap(),
        relics: b"[]",
        recipes: Some(&serde_json::to_vec(&recipes).unwrap()),
        drop_tables: None,
    })
    .unwrap()
}

fn row(category: Category, quantity: u32, pending: Option<u32>) -> Holding {
    Holding {
        quantity,
        mastered: false,
        category: Some(category),
        pending,
    }
}

fn holdings(rows: &[(&str, Holding)]) -> Holdings {
    let mut holdings = Holdings::default();
    for (path, holding) in rows {
        holdings.add(path, *holding);
    }
    holdings
}

fn frame(report: &completion::SetsReport) -> &completion::SetProgress {
    report.sets.iter().find(|set| set.path == FRAME).unwrap()
}

#[test]
fn nothing_held_is_not_started() {
    let report = completion::sets(&graph(), &Holdings::default());
    let set = frame(&report);
    assert_eq!(set.state, State::NotStarted);
    assert_eq!((set.parts_held, set.parts_needed), (0, 4));
    assert_eq!(set.missing_parts.len(), 4);
}

/// A built Chassis, a Neuroptics blueprint, and a Systems blueprint whose only copy is
/// building (schema v6: quantity 0, pending 1) all count as held.
#[test]
fn built_blueprint_and_building_parts_all_count() {
    let h = holdings(&[
        (
            &format!("{WF}TestPrimeChassisComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            &format!("{WF}TestPrimeHelmetBlueprint"),
            row(Category::PrimePart, 1, Some(0)),
        ),
        (
            &format!("{WF}TestPrimeSystemsBlueprint"),
            row(Category::PrimePart, 0, Some(1)),
        ),
    ]);
    let report = completion::sets(&graph(), &h);
    let set = frame(&report);
    assert_eq!(set.state, State::SomeParts);
    assert_eq!((set.parts_held, set.parts_needed), (3, 4));
    let missing: Vec<&str> = set.missing_parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(missing, ["Blueprint"]);
    assert_eq!(report.closest().map(|s| s.path.as_str()), Some(FRAME));
}

/// A second copy building beside a held one: only `pending` can tell (sets.py and plan.py
/// without foundry.txt both miss it).
#[test]
fn pending_counts_copies_beside_a_held_blueprint() {
    let h = holdings(&[(
        &format!("{WF}TestPrimeChassisBlueprint"),
        row(Category::PrimePart, 1, Some(1)),
    )]);
    assert_eq!(h.count(&[format!("{WF}TestPrimeChassisBlueprint")]), 2);
    // Without the column a held row hides its build; a row at 0 is one build.
    let v5 = holdings(&[(
        &format!("{WF}TestPrimeChassisBlueprint"),
        row(Category::PrimePart, 0, None),
    )]);
    assert_eq!(v5.building(&format!("{WF}TestPrimeChassisBlueprint")), 1);
}

#[test]
fn every_part_held_is_all_parts_and_main_blueprint_building_is_building() {
    let parts = [
        (
            format!("{WF}TestPrimeBlueprint"),
            row(Category::PrimePart, 1, Some(0)),
        ),
        (
            format!("{WF}TestPrimeChassisComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            format!("{WF}TestPrimeHelmetComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            format!("{WF}TestPrimeSystemsComponent"),
            row(Category::PrimePart, 1, None),
        ),
    ];
    let rows: Vec<(&str, Holding)> = parts.iter().map(|(p, h)| (p.as_str(), *h)).collect();
    let report = completion::sets(&graph(), &holdings(&rows));
    assert_eq!(frame(&report).state, State::AllParts);

    let building = holdings(&[(
        &format!("{WF}TestPrimeBlueprint"),
        row(Category::PrimePart, 0, Some(1)),
    )]);
    let report = completion::sets(&graph(), &building);
    assert_eq!(frame(&report).state, State::Building);
    // The item is in the Foundry: it's owned, so it adds no planner-wide needs.
    assert!(
        report
            .needs()
            .iter()
            .all(|n| !n.for_items.contains(&FRAME.to_owned()))
    );
}

#[test]
fn built_and_mastered_states() {
    let built = holdings(&[(FRAME, row(Category::Frame, 1, None))]);
    assert_eq!(
        frame(&completion::sets(&graph(), &built)).state,
        State::Built
    );
    let mut mastered = Holdings::default();
    mastered.add(
        FRAME,
        Holding {
            quantity: 0,
            mastered: true,
            category: Some(Category::Frame),
            pending: None,
        },
    );
    assert_eq!(
        frame(&completion::sets(&graph(), &mastered)).state,
        State::Mastered
    );
}

/// The spec counts credits and every resource left to build, component recipes included
/// (plan.py and sets.py count only the main recipe's resources and no credits).
#[test]
fn credits_and_resources_include_unbuilt_component_recipes() {
    let h = holdings(&[
        (
            &format!("{WF}TestPrimeChassisComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            &format!("{WF}TestPrimeHelmetBlueprint"),
            row(Category::PrimePart, 1, Some(0)),
        ),
        (CELL, row(Category::Resource, 2, None)),
        (PLASTIDS, row(Category::Resource, 150, None)),
    ]);
    let report = completion::sets(&graph(), &h);
    let set = frame(&report);
    // Main 25,000 + Neuroptics and Systems not built yet, 15,000 each.
    assert_eq!(set.credits_needed, 55_000);
    assert_eq!(set.credits_short, None);
    let res: Vec<(&str, u64, u64)> = set
        .build_resources
        .iter()
        .map(|r| (r.path.as_str(), r.held, r.needed))
        .collect();
    assert_eq!(res, [(CELL, 2, 5), (PLASTIDS, 150, 200)]);
    // The final build's shortfall only, as sets.py prints it.
    let short: Vec<(&str, u64, u64)> = set
        .missing_resources
        .iter()
        .map(|r| (r.path.as_str(), r.held, r.needed))
        .collect();
    assert_eq!(short, [(CELL, 2, 5)]);
    assert_eq!(
        set.blueprint.as_deref(),
        Some(format!("{WF}TestPrimeBlueprint").as_str())
    );
    assert_eq!(set.to_build, [format!("{WF}TestPrimeHelmetBlueprint")]);
}

/// plan.py's NestedNeedsTest: Akmagnus needs two Magnus; Magnus alone is pending too but is
/// covered by Akmagnus's expansion, so its barrel is needed twice, not three times.
#[test]
fn nested_masterable_is_expanded_and_not_counted_twice() {
    let barrel = format!("{WP}MagnusPrimeBarrel");
    let h = holdings(&[(&barrel, row(Category::PrimePart, 3, None))]);
    let report = completion::sets(&graph(), &h);
    assert_eq!(report.reserved().get(&barrel), Some(&2));
    let ak = report.sets.iter().find(|s| s.path == AKMAGNUS).unwrap();
    // Top level: its blueprint and two Magnus Prime; leaves: the Magnus blueprints, labelled.
    let top: Vec<(&str, u32, u32)> = ak
        .missing_parts
        .iter()
        .map(|p| (p.name.as_str(), p.held, p.needed))
        .collect();
    assert_eq!(top, [("Blueprint", 0, 1), ("Magnus Prime", 0, 2)]);
    let leaves: Vec<(&str, u32, Option<&str>)> = ak
        .missing_leaves
        .iter()
        .map(|p| (p.path.as_str(), p.needed, p.sub_of.as_deref()))
        .collect();
    assert_eq!(
        leaves,
        [
            (
                "/Lotus/Types/Recipes/Weapons/AkmagnusPrimeBlueprint",
                1,
                None
            ),
            (
                "/Lotus/Types/Recipes/Weapons/MagnusPrimeBlueprint",
                2,
                Some(MAGNUS)
            ),
        ]
    );
    let need = report
        .needs()
        .into_iter()
        .find(|n| n.path == "/Lotus/Types/Recipes/Weapons/MagnusPrimeBlueprint")
        .unwrap();
    assert_eq!(need.count, 2);
    assert_eq!(need.for_items, [AKMAGNUS]);
}

/// plan.py's `have_n`: a part held anywhere in the expansion is progress, also when the level
/// above still shows nothing held. Two Magnus barrels cover both Magnus of Akmagnus, so they
/// are no missing leaf and no top-level part, and `started` (sets.py's listing rule) stays off.
#[test]
fn progress_counts_parts_held_inside_an_expansion() {
    let barrel = format!("{WP}MagnusPrimeBarrel");
    let none = completion::sets(&graph(), &holdings(&[]));
    let ak = none.sets.iter().find(|s| s.path == AKMAGNUS).unwrap();
    assert_eq!(ak.progress, 0.0);

    let h = holdings(&[(&barrel, row(Category::PrimePart, 2, None))]);
    let report = completion::sets(&graph(), &h);
    let ak = report.sets.iter().find(|s| s.path == AKMAGNUS).unwrap();
    assert!(!ak.started);
    assert_eq!(ak.parts_held, 0);
    assert!(ak.missing_leaves.iter().all(|leaf| leaf.held == 0));
    // Each Magnus is a barrel and a blueprint: half held, so half of the two Magnus count.
    assert_eq!(ak.progress, 1.0);
}

/// An ingredient weapon's blueprint is not the weapon (Akvasto Prime on the DB copy): holding
/// a Magnus Prime blueprint leaves both Magnus Prime missing for Akmagnus.
#[test]
fn ingredient_weapon_blueprint_is_not_the_weapon() {
    let bp = "/Lotus/Types/Recipes/Weapons/MagnusPrimeBlueprint";
    let h = holdings(&[(bp, row(Category::PrimePart, 1, None))]);
    let report = completion::sets(&graph(), &h);
    let ak = report.sets.iter().find(|s| s.path == AKMAGNUS).unwrap();
    let magnus = ak.missing_parts.iter().find(|p| p.path == MAGNUS).unwrap();
    assert_eq!(
        (magnus.held, magnus.needed, magnus.held_as.as_slice()),
        (0, 2, [MAGNUS.to_owned()].as_slice())
    );
    assert_eq!(ak.state, State::NotStarted);
}

/// F10: a part met only by a Foundry build holds the set back; one already covered by held
/// copies doesn't, even with a copy building.
#[test]
fn awaiting_lists_parts_only_foundry_builds_meet() {
    let systems_bp = format!("{WF}TestPrimeSystemsBlueprint");
    let chassis_bp = format!("{WF}TestPrimeChassisBlueprint");
    let h = holdings(&[
        (
            &format!("{WF}TestPrimeBlueprint"),
            row(Category::PrimePart, 1, Some(0)),
        ),
        (&systems_bp, row(Category::PrimePart, 0, Some(1))),
        (&chassis_bp, row(Category::PrimePart, 1, Some(1))),
        (
            &format!("{WF}TestPrimeHelmetComponent"),
            row(Category::PrimePart, 1, None),
        ),
    ]);
    let report = completion::sets(&graph(), &h);
    let set = frame(&report);
    assert_eq!(set.state, State::AllParts);
    assert_eq!(set.awaiting, [systems_bp]);

    let none = completion::sets(&graph(), &Holdings::default());
    assert!(frame(&none).awaiting.is_empty());
}

/// plan.py's AllocateTest: built copies first, then Foundry builds, then blueprints; a
/// Foundry build is never reserved as a held copy.
#[test]
fn allocation_order_built_then_foundry_then_blueprints() {
    let chassis = format!("{WF}TestPrimeChassisComponent");
    let chassis_bp = format!("{WF}TestPrimeChassisBlueprint");
    let h = holdings(&[
        (&chassis, row(Category::PrimePart, 1, None)),
        (&chassis_bp, row(Category::PrimePart, 3, Some(0))),
    ]);
    let reserved = completion::sets(&graph(), &h).reserved();
    assert_eq!(reserved.get(&chassis), Some(&1));
    assert_eq!(reserved.get(&chassis_bp), None);

    let h = holdings(&[(&chassis_bp, row(Category::PrimePart, 1, Some(1)))]);
    let report = completion::sets(&graph(), &h);
    assert_eq!(report.reserved().get(&chassis_bp), None);
    assert!(report.needs().iter().all(|n| n.path != chassis));
}

/// plan.py's ResourceShortfallTest, over goals with every part held: needs summed, stock
/// subtracted once.
#[test]
fn resource_shortfall_sums_needs_and_subtracts_stock_once() {
    let rows = [
        (
            format!("{WF}TestPrimeBlueprint"),
            row(Category::PrimePart, 1, Some(0)),
        ),
        (
            format!("{WF}TestPrimeChassisComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            format!("{WF}TestPrimeHelmetComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (
            format!("{WF}TestPrimeSystemsComponent"),
            row(Category::PrimePart, 1, None),
        ),
        (CELL.to_owned(), row(Category::Resource, 3, None)),
    ];
    let rows: Vec<(&str, Holding)> = rows.iter().map(|(p, h)| (p.as_str(), *h)).collect();
    let short = completion::sets(&graph(), &holdings(&rows)).resource_shortfall();
    assert_eq!(short.len(), 1);
    assert_eq!(
        (
            short[0].path.as_str(),
            short[0].needed,
            short[0].held,
            short[0].short
        ),
        (CELL, 5, 3, 2)
    );
    assert_eq!(short[0].for_items, [FRAME]);
}

/// Matching is by path only: a row whose display name matches a part but whose path doesn't
/// holds nothing (plan.py's name fallback, test_plan.py:58, is dropped on purpose).
#[test]
fn display_names_never_match() {
    let mut h = Holdings::default();
    h.add(
        "/Lotus/Types/Recipes/Other/TestPrimeChassisLookalike",
        row(Category::PrimePart, 1, None),
    );
    let report = completion::sets(&graph(), &h);
    assert_eq!(frame(&report).parts_held, 0);
}
