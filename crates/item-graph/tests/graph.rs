//! The item graph's own contract on the cut fixtures: the merge rule, recipe trees, sources, and
//! the traps the Python planner already solved.

mod common;

use std::collections::BTreeSet;

use item_graph::{
    EXPAND_DEPTH, Exports, ItemGraph, Origin, Refinement, RelicSource, Source, VaultStatus,
    drop_quantity, parse_drop_location, part_name,
};

const DETRON: &str = "/Lotus/Weapons/Corpus/Pistols/CorpusHandShotgun/CorpusHandCannon";
const SHEEV: &str = "/Lotus/Weapons/Grineer/Melee/GrineerCombatKnife/GrineerCombatKnife";
const GARUDA_PRIME: &str = "/Lotus/Powersuits/Garuda/GarudaPrime";
const GARUDA_PRIME_CHASSIS: &str =
    "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisComponent";
const AKVASTO_PRIME: &str =
    "/Lotus/Weapons/Tenno/Pistols/PrimeVasto/AkPrimeVasto/AkPrimeVastoPistol";
const VASTO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistols/PrimeVasto/PrimeVastoPistol";
const AKBRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Akimbo/PrimeAkimboShotGun";
const BRONCO_PRIME: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";
const YARELI_PRIME_SYSTEMS_BP: &str =
    "/Lotus/Types/Recipes/WarframeRecipes/YareliPrimeSystemsBlueprint";
const ORIGINAL_GRIMOIRE: &str = "/Lotus/Weapons/Tenno/Grimoire/TnGrimoire";
const DOPPELGANGER_GRIMOIRE: &str = "/Lotus/Weapons/Tenno/Grimoire/TnDoppelgangerGrimoire";

// ---- merge rule -------------------------------------------------------------------------------

/// The real conflict between the two sources: WFCD gives Detron one recipe (the 15,000-credit
/// DetronBlueprint built from a barrel and a receiver), DE's export lists a second blueprint for
/// the same result (CorpusHandcannonBlueprint, 25,000 credits, 24 h, built from resources).
/// Joined by result, the two disagree on credits and time; keyed by blueprint path they agree.
#[test]
fn a_result_keeps_every_recipe_des_export_lists() {
    let graph = common::graph();
    let recipes = graph.recipes_for(DETRON);
    let summary: Vec<_> = recipes
        .iter()
        .map(|recipe| {
            (
                recipe.path.as_str(),
                recipe.credits,
                recipe.build_secs,
                recipe.origin,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "/Lotus/Types/Recipes/Weapons/CorpusHandcannonBlueprint",
                Some(25_000),
                Some(86_400),
                Origin::De
            ),
            (
                "/Lotus/Types/Recipes/Weapons/DetronBlueprint",
                Some(15_000),
                Some(43_200),
                Origin::De
            ),
        ]
    );
    assert_eq!(graph.recipes_for(SHEEV).len(), 2);

    let wfcd = common::wfcd_only_graph();
    let summary: Vec<_> = wfcd
        .recipes_for(DETRON)
        .iter()
        .map(|recipe| (recipe.path.as_str(), recipe.credits, recipe.origin))
        .collect();
    assert_eq!(
        summary,
        [(
            "/Lotus/Types/Recipes/Weapons/DetronBlueprint",
            Some(15_000),
            Origin::Wfcd
        )]
    );
}

#[test]
fn des_export_supplies_component_recipes_wfcd_lacks() {
    let graph = common::graph();
    let chassis = graph.recipes_for(GARUDA_PRIME_CHASSIS);
    assert_eq!(chassis.len(), 1);
    assert_eq!(
        chassis[0].path,
        "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint"
    );
    assert_eq!(
        (chassis[0].credits, chassis[0].build_secs),
        (Some(15_000), Some(43_200))
    );
    let ingredients: Vec<_> = chassis[0]
        .ingredients
        .iter()
        .map(|ingredient| (ingredient.path.as_str(), ingredient.count))
        .collect();
    assert!(ingredients.contains(&("/Lotus/Types/Items/MiscItems/AlloyPlate", 5_500)));
    assert!(
        common::wfcd_only_graph()
            .recipes_for(GARUDA_PRIME_CHASSIS)
            .is_empty()
    );
}

#[test]
fn an_ingredient_listed_twice_is_one_ingredient_counted_twice() {
    // WFCD and DE both repeat Vasto Prime in Akvasto Prime's recipe instead of counting it.
    for graph in [common::graph(), common::wfcd_only_graph()] {
        let recipes = graph.recipes_for(AKVASTO_PRIME);
        let vasto: Vec<_> = recipes[0]
            .ingredients
            .iter()
            .filter(|ingredient| ingredient.path == VASTO_PRIME)
            .map(|ingredient| ingredient.count)
            .collect();
        assert_eq!(vasto, [2]);
        assert_eq!(
            recipes[0].path,
            "/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint"
        );
        assert_eq!(
            (recipes[0].credits, recipes[0].build_secs),
            (Some(15_000), Some(43_200))
        );
    }
}

// ---- recipe tree ------------------------------------------------------------------------------

#[test]
fn the_recipe_tree_goes_down_to_resources() {
    let graph = common::graph();
    let tree = graph.recipe_tree(GARUDA_PRIME).unwrap();
    assert_eq!(tree.name.as_deref(), Some("Garuda Prime"));
    assert_eq!(tree.recipes.len(), 1);
    let branch = &tree.recipes[0];
    assert_eq!(
        branch.recipe.path,
        "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeBlueprint"
    );
    let chassis = branch
        .ingredients
        .iter()
        .find(|node| node.path == GARUDA_PRIME_CHASSIS)
        .unwrap();
    assert_eq!(chassis.name.as_deref(), Some("Garuda Prime Chassis"));
    // The chassis is held as its built component or as the blueprint a relic drops.
    assert_eq!(
        chassis.held_as,
        [
            GARUDA_PRIME_CHASSIS,
            "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint"
        ]
    );
    let resources: Vec<_> = chassis.recipes[0]
        .ingredients
        .iter()
        .map(|node| (node.path.as_str(), node.count, node.recipes.is_empty()))
        .collect();
    assert!(resources.contains(&("/Lotus/Types/Items/MiscItems/Plastids", 450, true)));
    let orokin_cell = branch
        .ingredients
        .iter()
        .find(|node| node.path == "/Lotus/Types/Items/MiscItems/OrokinCell")
        .unwrap();
    assert_eq!(orokin_cell.count, 5);
}

#[test]
fn a_nested_masterable_expands_with_its_count() {
    // Akbronco Prime consumes two Bronco Primes, each built from its own recipe.
    let graph = common::graph();
    let tree = graph.recipe_tree(AKBRONCO_PRIME).unwrap();
    let bronco = tree.recipes[0]
        .ingredients
        .iter()
        .find(|node| node.path == BRONCO_PRIME)
        .unwrap();
    assert_eq!(bronco.count, 2);
    assert_eq!(bronco.recipes.len(), 1);
    let bronco_cells = bronco.recipes[0]
        .ingredients
        .iter()
        .find(|node| node.path == "/Lotus/Types/Items/MiscItems/OrokinCell")
        .map(|node| node.count);
    assert!(bronco_cells.is_some());
}

#[test]
fn every_node_lists_its_sources() {
    let graph = common::graph();
    let tree = graph.recipe_tree(AKVASTO_PRIME).unwrap();
    let link = tree.recipes[0]
        .ingredients
        .iter()
        .find(|node| node.path.ends_with("AkvastoPrimeLink"))
        .unwrap();
    let relics: Vec<_> = link
        .sources
        .iter()
        .filter_map(|source| match source {
            Source::Relic {
                name,
                chances,
                vaulted,
                ..
            } => Some((name.as_str(), *chances, *vaulted)),
            _ => None,
        })
        .collect();
    assert_eq!(relics, [("Axi A5", [11.0, 13.0, 17.0, 20.0], true)]);
}

// ---- sources ----------------------------------------------------------------------------------

#[test]
fn a_catalog_only_relic_is_a_source_like_any_other() {
    // Neo Y2 is newer than relic-generation.json: only the item catalog has it.
    let graph = common::graph();
    let relic = graph
        .relics()
        .iter()
        .find(|relic| relic.base == "Neo Y2")
        .unwrap();
    assert_eq!(relic.source, RelicSource::Catalog);
    assert!(!relic.vaulted);
    let reward = relic
        .rewards
        .iter()
        .find(|reward| reward.path.as_deref() == Some(YARELI_PRIME_SYSTEMS_BP))
        .unwrap();
    assert_eq!(reward.chance(Refinement::Intact), 2.0);
    assert_eq!(reward.chance(Refinement::Radiant), 10.0);
    assert_eq!(
        graph.vault_status(YARELI_PRIME_SYSTEMS_BP),
        VaultStatus::InRelics
    );
}

#[test]
fn relic_rewards_are_keyed_by_the_part_path_not_the_relic_path() {
    // relic-generation.json gives every reward the relic's own path as its uniqueName; the path
    // must come from the catalog's entry for the same relic.
    let graph = common::graph();
    for relic in graph.relics().iter() {
        for reward in &relic.rewards {
            let path = reward
                .path
                .as_deref()
                .unwrap_or_else(|| panic!("{}", reward.name));
            assert!(!path.contains("/Projections/"), "{} {path}", relic.base);
        }
    }
}

#[test]
fn vault_status_follows_every_relic_that_drops_the_part() {
    let graph = common::graph();
    // Only Axi A5, a vaulted relic, drops the Akvasto Prime Link.
    assert_eq!(
        graph.vault_status("/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink"),
        VaultStatus::Vaulted
    );
    assert_eq!(
        graph.vault_status("/Lotus/Nothing"),
        VaultStatus::NotInRelics
    );
}

#[test]
fn market_offers_carry_their_price() {
    let graph = common::graph();
    let market: Vec<_> = graph
        .sources("/Lotus/Weapons/Tenno/Archwing/Primary/ArchwingHeavyPistols/ArchHeavyPistols")
        .into_iter()
        .filter(|source| matches!(source, Source::Market { .. }))
        .collect();
    assert_eq!(
        market,
        [Source::Market {
            platinum: Some(225),
            blueprint_credits: Some(35_000)
        }]
    );
}

#[test]
fn drop_locations_parse_into_typed_sources() {
    let enemy = |name: &str| name == "Kuva Lancer";
    let parse = |location: &str, chance: f64| parse_drop_location(location, chance, 1, &enemy);
    assert_eq!(
        parse_drop_location("Lua/Apollo (Disruption), Rotation A", 14.29, 3, &enemy),
        Source::Mission {
            node: "Lua/Apollo".into(),
            mission_type: "Disruption".into(),
            rotation: Some('A'),
            chance: 14.29,
            quantity: 3
        }
    );
    assert_eq!(
        parse("Void/Oxomoco (Exterminate)", 6.25),
        Source::Mission {
            node: "Void/Oxomoco".into(),
            mission_type: "Exterminate".into(),
            rotation: None,
            chance: 6.25,
            quantity: 1
        }
    );
    assert_eq!(
        parse("Earth/Cetus (Level 30 - 50 Cetus Bounty), Rotation C", 5.0),
        Source::Bounty {
            place: "Earth/Cetus".into(),
            bounty: "Level 30 - 50 Cetus Bounty".into(),
            rotation: Some('C'),
            stage: None,
            chance: 5.0,
            quantity: 1
        }
    );
    assert_eq!(
        parse("Solaris United (Smokefinger), Cove", 100.0),
        Source::Syndicate {
            syndicate: "Solaris United".into(),
            vendor: Some("Smokefinger".into()),
            rank: "Cove".into(),
            standing: None
        }
    );
    assert_eq!(
        parse("New Loka, Bountiful", 100.0),
        Source::Syndicate {
            syndicate: "New Loka".into(),
            vendor: None,
            rank: "Bountiful".into(),
            standing: None
        }
    );
    // A quest with a rotation is not a syndicate rank, however it is spelled.
    assert_eq!(
        parse("Table For Two, Rotation C", 2.01),
        Source::Activity {
            name: "Table For Two".into(),
            rotation: Some('C'),
            chance: 2.01,
            quantity: 1
        }
    );
    assert_eq!(
        parse("Kuva Lancer", 0.5),
        Source::Enemy {
            enemy: "Kuva Lancer".into(),
            chance: 0.5,
            quantity: 1
        }
    );
    assert_eq!(
        parse("Sorties", 2.5),
        Source::Activity {
            name: "Sorties".into(),
            rotation: None,
            chance: 2.5,
            quantity: 1
        }
    );
}

#[test]
fn a_drop_carries_its_stack() {
    assert_eq!(drop_quantity("500X Nano Spores"), 500);
    assert_eq!(drop_quantity("2,000X Credits"), 2_000);
    assert_eq!(drop_quantity("2,000 Credits Cache"), 1);
    assert_eq!(drop_quantity("Vasto Prime Barrel"), 1);
}

#[test]
fn item_facts_are_looked_up_by_path() {
    let graph = common::graph();
    let item = graph.item(AKVASTO_PRIME).unwrap();
    assert_eq!(
        (item.name.as_str(), item.category.as_str()),
        ("Akvasto Prime", "Secondary")
    );
    assert!(item.is_prime && item.masterable);
    assert_eq!(graph.tradable(AKVASTO_PRIME), Some(false));
    // A component answers from its parent's list.
    assert_eq!(
        graph.tradable("/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink"),
        Some(true)
    );
    assert_eq!(graph.tradable("/Lotus/Nothing"), None);
    let recipe = graph
        .recipe("/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint")
        .unwrap();
    assert_eq!(recipe.result, AKVASTO_PRIME);
    assert!(
        graph
            .recipe("/Lotus/StoreItems/Types/Recipes/Weapons/AkvastoPrimeBlueprint")
            .is_some()
    );
    // A component, or the blueprint a relic drops for it, names its parent.
    for part in [
        GARUDA_PRIME_CHASSIS,
        "/Lotus/StoreItems/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint",
    ] {
        assert_eq!(
            graph.parent_of(part).map(|item| item.path.as_str()),
            Some(GARUDA_PRIME)
        );
    }
    assert_eq!(
        graph.name_of(GARUDA_PRIME_CHASSIS).as_deref(),
        Some("Garuda Prime Chassis")
    );
    assert!(graph.items().any(|item| item.category == "Relics"));
}

#[test]
fn rank_ceilings_are_believable_or_unknown() {
    let catalog = br#"[
        {"name":"Serration","uniqueName":"/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod","category":"Mods","fusionLimit":10,"rarity":"Uncommon"},
        {"name":"Rifle Riven Mod","uniqueName":"/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare","category":"Mods","fusionLimit":515},
        {"name":"Arcane Energize","uniqueName":"/Lotus/Upgrades/CosmeticEnhancers/Utility/EnergyOnHeal","category":"Arcanes","levelStats":[{},{},{},{},{},{}]},
        {"name":"Arcane Unknown","uniqueName":"/Lotus/Upgrades/CosmeticEnhancers/Unknown","category":"Arcanes"}
    ]"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog,
        relics: b"[]",
        recipes: None,
    })
    .unwrap();
    let ranks: Vec<_> = graph.items().map(|item| item.max_rank).collect();
    assert_eq!(ranks, [Some(10), None, Some(5), None]);
    assert_eq!(
        graph.items().next().unwrap().rarity.as_deref(),
        Some("Uncommon")
    );
}

#[test]
fn a_relic_names_its_path_at_every_refinement() {
    let graph = common::graph();
    let relic = graph.relics().by_base("Neo Y2").unwrap();
    assert_eq!(
        relic.path(Refinement::Radiant),
        "/Lotus/Types/Game/Projections/T3VoidProjectionCitrinePrimeEPlatinum"
    );
    let decoded = graph
        .decode_relic(&relic.path(Refinement::Flawless))
        .unwrap();
    assert_eq!(
        (decoded.base.as_deref(), decoded.refinement),
        (Some("Neo Y2"), Some(Refinement::Flawless))
    );
}

// ---- traps ------------------------------------------------------------------------------------

#[test]
fn a_built_component_and_its_blueprint_are_one_part() {
    let graph = common::graph();
    assert_eq!(
        graph.part_ids(GARUDA_PRIME_CHASSIS),
        [
            GARUDA_PRIME_CHASSIS,
            "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint"
        ]
    );
    // A weapon part is held under its own path only.
    assert_eq!(
        graph.part_ids("/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink"),
        ["/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink"]
    );
}

#[test]
fn a_short_masterable_part_expands_by_the_shortfall() {
    // The planner's Akvasto world: one Vasto Prime held, so the second is expanded once.
    let graph = common::graph();
    let held = |ids: &[String]| u32::from(ids.first().is_some_and(|id| id == VASTO_PRIME));
    let (parts, resources) = graph.parts(AKVASTO_PRIME, EXPAND_DEPTH, &held).unwrap();
    let labels: Vec<_> = parts.iter().map(|part| part.label.as_str()).collect();
    assert_eq!(labels, ["Blueprint", "Link", "Vasto Prime"]);
    let vasto = &parts[2];
    assert_eq!((vasto.need, vasto.sub.as_deref()), (2, Some("Vasto Prime")));
    let barrel = vasto
        .subparts
        .iter()
        .find(|part| part.label == "for Vasto Prime: Barrel")
        .unwrap();
    assert_eq!(
        (barrel.short.as_str(), barrel.need),
        ("Vasto Prime Barrel", 1)
    );
    assert!(resources.iter().any(|need| need.name == "Orokin Cell"));

    assert_eq!(vasto.sub_path.as_deref(), Some(VASTO_PRIME));
    assert_eq!(parts[1].sub_path, None);

    let all_held = |_: &[String]| 2;
    let (parts, _) = graph.parts(AKVASTO_PRIME, EXPAND_DEPTH, &all_held).unwrap();
    assert!(parts[2].subparts.is_empty());
    // Not expanded, but still known to be a masterable item.
    assert_eq!(parts[2].sub_path.as_deref(), Some(VASTO_PRIME));
}

/// X needs Y, Y needs Z, Z needs W, all masterable and nothing held: Y and Z expand, W stays a
/// plain part. No chain in the cut is that deep, so it is built here, as the planner's test is.
#[test]
fn expansion_stops_at_the_depth_limit() {
    let item = |name: &str, sub: Option<&str>| {
        let component = match sub {
            Some(sub) => format!(r#"{{"name":"{sub}","uniqueName":"/Lotus/{sub}"}}"#),
            None => format!(
                r#"{{"name":"Blueprint","uniqueName":"/Lotus/Types/Recipes/{name}Blueprint"}}"#
            ),
        };
        format!(
            r#"{{"name":"{name}","uniqueName":"/Lotus/{name}","category":"Primary","masterable":true,"components":[{component}]}}"#
        )
    };
    let catalog = format!(
        "[{},{},{},{}]",
        item("X", Some("Y")),
        item("Y", Some("Z")),
        item("Z", Some("W")),
        item("W", None)
    );
    let graph = ItemGraph::from_exports(Exports {
        catalog: catalog.as_bytes(),
        relics: b"[]",
        recipes: None,
    })
    .unwrap();
    let (parts, _) = graph.parts("/Lotus/X", EXPAND_DEPTH, &|_| 0).unwrap();
    let y = &parts[0];
    let z = &y.subparts[0];
    let w = &z.subparts[0];
    assert_eq!(
        (y.sub.as_deref(), z.sub.as_deref(), w.sub.as_deref()),
        (Some("Y"), Some("Z"), None)
    );
    assert_eq!(w.label, "for Z: W");
    assert!(w.subparts.is_empty());
}

#[test]
fn duplicate_names_keep_the_owned_entry() {
    let graph = common::graph();
    let pick = |held: &BTreeSet<String>| {
        graph
            .masterable_groups(held)
            .into_iter()
            .find(|group| {
                group
                    .members
                    .iter()
                    .any(|member| member == ORIGINAL_GRIMOIRE)
            })
            .unwrap()
    };
    let nothing_held = pick(&BTreeSet::new());
    assert_eq!(nothing_held.pick, ORIGINAL_GRIMOIRE); // the one with components
    assert_eq!(
        nothing_held.members,
        [DOPPELGANGER_GRIMOIRE, ORIGINAL_GRIMOIRE]
    );
    let held = BTreeSet::from([DOPPELGANGER_GRIMOIRE.to_owned()]);
    assert_eq!(pick(&held).pick, DOPPELGANGER_GRIMOIRE);
    assert_eq!(graph.paths_named("Grimoire").len(), 2);
}

#[test]
fn founders_and_modular_parts_are_not_masterable_goals() {
    let graph = common::graph();
    let picks: BTreeSet<_> = graph
        .masterable_groups(&BTreeSet::new())
        .into_iter()
        .map(|group| group.pick)
        .collect();
    assert!(!picks.contains("/Lotus/Powersuits/Excalibur/ExcaliburPrime"));
    assert!(!picks.contains("/Lotus/Types/Friendly/Pets/MoaPets/MoaPetParts/MoaPetHeadPara"));
    assert!(picks.contains(AKVASTO_PRIME));
}

#[test]
fn part_names_merge_overlapping_words() {
    assert_eq!(part_name("Broken War", "War Blade"), "Broken War Blade");
    assert_eq!(
        part_name("Dual Decurion", "Decurion Barrel"),
        "Dual Decurion Barrel"
    );
    assert_eq!(part_name("Dual Cestra", "Cestra"), "Cestra");
    assert_eq!(part_name("Garuda Prime", "Systems"), "Garuda Prime Systems");
    assert_eq!(
        part_name(
            "Kavasa Prime Kubrow Collar",
            "Kavasa Prime Kubrow Collar Blueprint"
        ),
        "Kavasa Prime Kubrow Collar Blueprint"
    );
}

#[test]
fn every_refinement_has_its_own_chance() {
    let graph = common::graph();
    let relic = graph
        .relics()
        .iter()
        .find(|relic| relic.base == "Axi A1")
        .unwrap();
    let barrel = relic
        .rewards
        .iter()
        .find(|reward| reward.name == "Akstiletto Prime Barrel")
        .unwrap();
    let chances: Vec<_> = Refinement::ALL
        .iter()
        .map(|refinement| barrel.chance(*refinement))
        .collect();
    assert_eq!(chances, [11.0, 13.0, 17.0, 20.0]);
}
