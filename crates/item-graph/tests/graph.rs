//! The item graph's own contract on the cut fixtures: the merge rule, recipe trees, sources, and
//! the traps the Python planner already solved.

mod common;

use std::collections::BTreeSet;

use item_graph::{
    Adversary, Chances, EXPAND_DEPTH, Exports, ItemGraph, Origin, Refinement, RelicSource, Source,
    VaultAuthority, VaultStatus, drop_quantity, parse_drop_location, part_name,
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
    assert_eq!(
        relics,
        [(
            "Axi A5",
            Chances::Refinements([11.0, 13.0, 17.0, 20.0]),
            true
        )]
    );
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
    assert_eq!(reward.chance(Refinement::Intact), Some(2.0));
    assert_eq!(reward.chance(Refinement::Radiant), Some(10.0));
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
            rank: Some("Cove".into()),
            standing: None
        }
    );
    assert_eq!(
        parse("New Loka, Bountiful", 100.0),
        Source::Syndicate {
            syndicate: "New Loka".into(),
            vendor: None,
            rank: Some("Bountiful".into()),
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
        drop_tables: None,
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
        relic.path(Refinement::Radiant).as_deref(),
        Some("/Lotus/Types/Game/Projections/T3VoidProjectionCitrinePrimeEPlatinum")
    );
    let decoded = graph
        .decode_relic(&relic.path(Refinement::Flawless).unwrap())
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
        drop_tables: None,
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
        .map(|refinement| barrel.chance(*refinement).unwrap())
        .collect();
    assert_eq!(chances, [11.0, 13.0, 17.0, 20.0]);
}

// ---- review round 1: displayed rarity, relic and blueprint paths, drop tables -------------------

#[test]
fn displayed_rarity_follows_the_intact_chance() {
    // WFCD labels Trinity Prime Systems Blueprint in Axi A1 "Uncommon" at 25.33%; the planner
    // shows Common (summary.json), because it derives the label from the chance.
    let graph = common::graph();
    let reward = graph
        .relics()
        .by_base("Axi A1")
        .unwrap()
        .rewards
        .iter()
        .find(|reward| reward.name == "Trinity Prime Systems Blueprint")
        .unwrap();
    assert_eq!(reward.table_rarity.as_deref(), Some("Uncommon"));
    assert_eq!((reward.rarity, reward.base_chance()), ("Common", 25.33));
}

#[test]
fn a_relic_that_cannot_be_refined_has_one_chance_per_reward() {
    let graph = common::graph();
    let relic = graph.relics().by_base("Requiem Eterna Relic").unwrap();
    assert!(!relic.refinable);
    assert_eq!(relic.rewards.len(), 8);
    assert_eq!(relic.path(Refinement::Radiant), None);
    assert_eq!(
        relic.drop_path(),
        "/Lotus/Types/Game/Projections/T5VoidProjectionImmortalOmniA"
    );
    let lohk = &relic.rewards[0];
    assert_eq!(
        (
            lohk.name.as_str(),
            lohk.chances,
            lohk.chance(Refinement::Intact)
        ),
        ("Lohk", Chances::Unrefinable(9.5), None)
    );
    let decoded = graph.decode_relic(&relic.drop_path()).unwrap();
    assert_eq!(decoded.base.as_deref(), Some("Requiem Eterna Relic"));
}

#[test]
fn a_relic_path_lists_only_its_current_official_routes() {
    let graph = common::graph();
    // Axi S20 is in no mission or bounty table: WFCD's 87 old locations are not farm routes.
    let s20 = graph.relics().by_base("Axi S20").unwrap();
    assert!(!s20.locations.is_empty());
    assert!(graph.sources(&s20.drop_path()).is_empty());
    // A refined relic is made, not dropped.
    assert_eq!(
        graph.sources(&s20.path(Refinement::Radiant).unwrap()),
        [Source::Refine {
            from: s20.drop_path(),
            void_traces: 100
        }]
    );

    // Lith C15 drops now: the tables' own route, node and odds.
    let c15 = graph.relics().by_base("Lith C15").unwrap();
    let intact = graph.sources(&c15.drop_path());
    assert!(intact.contains(&Source::Mission {
        node: "Ceres/Casta".into(),
        mission_type: "Defense".into(),
        rotation: Some('A'),
        chance: 9.09,
        quantity: 1,
    }));
    assert!(intact.iter().all(|source| matches!(
        source,
        Source::Mission { .. } | Source::Activity { .. } | Source::Bounty { .. }
    )));
    // Radiant Lith C15 also drops as is, from Void Storms, besides being refined.
    let radiant = graph.sources(&c15.path(Refinement::Radiant).unwrap());
    assert_eq!(
        radiant[0],
        Source::Refine {
            from: c15.drop_path(),
            void_traces: 100
        }
    );
    assert!(radiant.contains(&Source::Activity {
        name: "Void Storm (Earth)".into(),
        rotation: None,
        chance: 2.5,
        quantity: 1,
    }));
    // Requiem Eterna, which cannot be refined, drops from Kuva Siphons.
    let eterna = graph.relics().by_base("Requiem Eterna Relic").unwrap();
    assert!(
        graph
            .sources(&eterna.drop_path())
            .contains(&Source::Activity {
                name: "Kuva Siphon".into(),
                rotation: None,
                chance: 50.0,
                quantity: 1,
            })
    );
}

#[test]
fn without_the_drop_tables_wfcd_locations_stand_in_as_relic_routes() {
    let graph = common::wfcd_only_graph();
    let s20 = graph.relics().by_base("Axi S20").unwrap();
    let sources = graph.sources(&s20.drop_path());
    assert_eq!(sources.len(), s20.locations.len());
    assert!(
        sources
            .iter()
            .all(|source| !matches!(source, Source::Other { .. }))
    );
}

#[test]
fn a_relic_item_reports_its_decided_vaulted_flag() {
    // Both WFCD files flag Axi C13 and Requiem Eterna vaulted; missions and Kuva Siphons drop them.
    let graph = common::graph();
    for base in ["Axi C13", "Requiem Eterna Relic", "Axi S20"] {
        let relic = graph.relics().by_base(base).unwrap();
        let item = graph.item(&relic.drop_path()).unwrap();
        assert_eq!(item.vaulted, Some(relic.vaulted), "{base}");
    }
    assert_eq!(
        graph
            .item(&graph.relics().by_base("Axi C13").unwrap().drop_path())
            .unwrap()
            .vaulted,
        Some(false)
    );
}

#[test]
fn adversary_weapons_are_classified_by_path_and_glast_exclusives_are_not_sister_weapons() {
    let weapon = |path: &str, name: &str, category: &str| {
        format!(
            r#"{{"uniqueName":"{path}","name":"{name}","category":"{category}","type":"Rifle"}}"#
        )
    };
    let catalog = format!(
        "[{}]",
        [
            weapon("/Lotus/Weapons/Corpus/BoardExec/Primary/CrpBEFerrox/CrpBEFerrox", "Tenet Ferrox", "Primary"),
            weapon("/Lotus/Weapons/Corpus/Melee/CrpBriefcase2HKatana/CrpBriefcase2HKatana", "Tenet Livia", "Melee"),
            weapon("/Lotus/Weapons/Corpus/Melee/ShieldAndSword/CrpHammerShield/CrpHammerShield", "Tenet Agendus", "Melee"),
            weapon("/Lotus/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash", "Tenet Exec", "Melee"),
            weapon("/Lotus/Weapons/Corpus/Melee/CrpBriefcaseScythe/CrpBriefcaseScythe", "Tenet Grigori", "Melee"),
            weapon("/Lotus/Weapons/Corpus/BoardExec/Primary/CrpBETetra/CrpBETetra", "Tenet Tetra", "Primary"),
            weapon("/Lotus/Weapons/Corpus/LongGuns/CrpBriefcaseLauncher/CrpBriefcaseLauncher", "Tenet Envoy", "Primary"),
            weapon("/Lotus/Weapons/Grineer/HeavyWeapons/GrnHeavyGrenadeLauncher", "Kuva Ayanga", "Arch-Gun"),
            weapon("/Lotus/Weapons/Infested/InfestedLich/Pistols/1999InfSporePistol/1999InfSporePistolWeapon", "Dual Coda Torxica", "Secondary"),
            // A name alone decides nothing.
            weapon("/Lotus/Weapons/Tenno/LongGuns/SomeRifle", "Tenet Lookalike", "Primary"),
        ]
        .join(",")
    );
    let graph = ItemGraph::from_exports(Exports {
        catalog: catalog.as_bytes(),
        relics: b"[]",
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let kind = |path: &str| {
        graph.sources(path).iter().find_map(|source| match source {
            Source::Adversary { kind } => Some(*kind),
            _ => None,
        })
    };
    for path in [
        "/Lotus/Weapons/Corpus/BoardExec/Primary/CrpBEFerrox/CrpBEFerrox",
        "/Lotus/Weapons/Corpus/Melee/CrpBriefcase2HKatana/CrpBriefcase2HKatana",
        "/Lotus/Weapons/Corpus/Melee/ShieldAndSword/CrpHammerShield/CrpHammerShield",
        "/Lotus/Weapons/Tenno/Melee/Swords/CrpBigSlash/CrpBigSlash",
        "/Lotus/Weapons/Corpus/Melee/CrpBriefcaseScythe/CrpBriefcaseScythe",
        "/Lotus/Weapons/Tenno/LongGuns/SomeRifle",
    ] {
        assert_eq!(kind(path), None, "{path}");
    }
    assert_eq!(
        kind("/Lotus/Weapons/Corpus/BoardExec/Primary/CrpBETetra/CrpBETetra"),
        Some(Adversary::SisterOfParvos)
    );
    assert_eq!(
        kind("/Lotus/Weapons/Corpus/LongGuns/CrpBriefcaseLauncher/CrpBriefcaseLauncher"),
        Some(Adversary::SisterOfParvos)
    );
    assert_eq!(
        kind("/Lotus/Weapons/Grineer/HeavyWeapons/GrnHeavyGrenadeLauncher"),
        Some(Adversary::KuvaLich)
    );
    assert_eq!(
        kind(
            "/Lotus/Weapons/Infested/InfestedLich/Pistols/1999InfSporePistol/1999InfSporePistolWeapon"
        ),
        Some(Adversary::TechnocyteCoda)
    );
}

#[test]
fn a_blueprint_path_answers_with_its_recipe_and_sources() {
    // DE's component blueprints are not top-level catalog entries.
    let graph = common::graph();
    let blueprint = "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint";
    let tree = graph.recipe_tree(blueprint).unwrap();
    assert_eq!(tree.name.as_deref(), Some("Garuda Prime Chassis Blueprint"));
    assert_eq!(tree.recipes.len(), 1);
    assert_eq!(tree.recipes[0].recipe.result, GARUDA_PRIME_CHASSIS);
    // The blueprint and the built component are one part, with one set of sources.
    assert_eq!(tree.sources, graph.sources(GARUDA_PRIME_CHASSIS));
    // Store and ranked spellings of the same path are the same part.
    let store = "/Lotus/StoreItems/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint";
    assert_eq!(graph.part_ids(store), graph.part_ids(blueprint));
    assert_eq!(graph.vault_status(store), graph.vault_status(blueprint));
    assert_eq!(graph.sources(store), graph.sources(blueprint));
}

#[test]
fn bounty_rewards_carry_their_stage_from_the_drop_tables() {
    // From the real all.json: Gara Chassis Blueprint, Level 5 - 15 Cetus Bounty, rotation A,
    // "Final Stage" at 30.56%, and "Stage 4 of 5" at 7.37%.
    let graph = common::graph();
    let chassis = graph
        .item("/Lotus/Powersuits/Glass/Glass")
        .unwrap()
        .components
        .iter()
        .find(|component| component.name == "Chassis")
        .unwrap()
        .path
        .clone();
    let blueprint = chassis.replace("Component", "Blueprint");
    let sources = graph.sources(&blueprint);
    let staged: Vec<_> = sources
        .iter()
        .filter_map(|source| match source {
            Source::Bounty {
                place,
                bounty,
                rotation: Some('A'),
                stage,
                chance,
                ..
            } if bounty == "Level 5 - 15 Cetus Bounty" => {
                Some((place.as_str(), stage.as_deref(), *chance))
            }
            _ => None,
        })
        .collect();
    assert!(
        staged.contains(&("Earth/Cetus", Some("Final Stage"), 30.56)),
        "{staged:?}"
    );
    assert!(staged.contains(&("Earth/Cetus", Some("Stage 4 of 5"), 7.37)));
    assert!(staged.iter().all(|(_, stage, _)| stage.is_some()));
    // The built component's path is the same part.
    assert_eq!(graph.sources(&chassis), sources);
}

#[test]
fn syndicate_offerings_carry_their_standing_from_the_drop_tables() {
    let graph = common::graph();
    let offer = |path: &str| {
        graph
            .sources(path)
            .into_iter()
            .filter(|source| matches!(source, Source::Syndicate { .. }))
            .collect::<Vec<_>>()
    };
    let marelok = offer("/Lotus/Weapons/Syndicates/SteelMeridian/Pistols/SMMarelok");
    assert_eq!(
        marelok,
        [Source::Syndicate {
            syndicate: "Steel Meridian".into(),
            vendor: None,
            rank: Some("General".into()),
            standing: Some(100_000)
        }]
    );
    let ruhang =
        graph.part_ids("/Lotus/Weapons/Ostron/Melee/ModularMelee01/Balance/BalanceDamageI");
    let ruhang_bp = graph
        .recipes_for(&ruhang[0])
        .first()
        .map(|recipe| recipe.path.clone())
        .unwrap();
    assert!(offer(&ruhang_bp).contains(&Source::Syndicate {
        syndicate: "Ostron".into(),
        vendor: Some("Hok".into()),
        rank: Some("Neutral".into()),
        standing: Some(1_000)
    }));
    assert!(graph.drop_table_join().joined > 0);
}

#[test]
fn a_drop_table_name_that_means_two_items_is_not_joined() {
    // Two catalog entries are named Grimoire; a record naming it must not pick one.
    let tables = br#"{"syndicates":{"Cephalon Simaris":[{"item":"Grimoire","place":"Cephalon Simaris","standing":5000},{"item":"No Such Thing","place":"Cephalon Simaris","standing":1}]}}"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog: &common::fixture("fixture-catalog.json"),
        relics: &common::fixture("fixture-relics.json"),
        recipes: None,
        drop_tables: Some(tables),
    })
    .unwrap();
    let report = graph.drop_table_join();
    assert_eq!((report.joined, report.ambiguous, report.unknown), (0, 1, 1));
    for path in graph.paths_named("Grimoire") {
        assert!(
            !graph
                .sources(path)
                .iter()
                .any(|source| matches!(source, Source::Syndicate { .. }))
        );
    }
}

#[test]
fn des_export_wins_over_a_stale_wfcd_recipe() {
    // A deliberately stale DE-overlapping WFCD value: WFCD says 15,000 credits for Akvasto
    // Prime's blueprint; this DE export says 20,000 and one Link more. DE's must win.
    let recipes = br#"{"ExportRecipes":[{"uniqueName":"/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint","resultType":"/Lotus/Weapons/Tenno/Pistols/PrimeVasto/AkPrimeVasto/AkPrimeVastoPistol","buildPrice":20000,"buildTime":86400,"num":1,"ingredients":[{"ItemType":"/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink","ItemCount":2}]}]}"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog: &common::fixture("fixture-catalog.json"),
        relics: &common::fixture("fixture-relics.json"),
        recipes: Some(recipes),
        drop_tables: None,
    })
    .unwrap();
    let recipe = graph
        .recipe("/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint")
        .unwrap();
    assert_eq!(
        (recipe.credits, recipe.build_secs, recipe.origin),
        (Some(20_000), Some(86_400), Origin::De)
    );
    assert_eq!(recipe.ingredients.len(), 1);
    assert_eq!(recipe.ingredients[0].count, 2);
    assert_eq!(graph.recipes_for(AKVASTO_PRIME).len(), 1);
}

#[test]
fn lich_weapons_are_typed_by_path() {
    let graph = common::graph();
    assert!(
        graph
            .sources("/Lotus/Weapons/Grineer/Bows/GrnBow/GrnBowWeapon")
            .contains(&Source::Adversary {
                kind: Adversary::KuvaLich
            })
    );
    assert!(
        !graph
            .sources(AKVASTO_PRIME)
            .iter()
            .any(|source| matches!(source, Source::Adversary { .. }))
    );
}

#[test]
fn other_features_add_offers_by_path() {
    let mut graph = common::graph();
    let offer = Source::Vendor {
        vendor: "Teshin".into(),
        currency: Some("/Lotus/Types/Items/MiscItems/SteelEssence".into()),
        cost: None,
        availability: item_graph::Availability::Rotating,
    };
    graph.add_offer(
        "/Lotus/StoreItems/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint",
        offer.clone(),
    );
    assert!(graph.sources(GARUDA_PRIME_CHASSIS).contains(&offer));
}

// ---- vaulting ---------------------------------------------------------------------------------

/// Axi S20, Lith K12 and Lith Q3: relic-generation.json says unvaulted, the newer item catalog
/// says vaulted, and the official drop tables list no mission or bounty for any of them.
const CONFLICTS: [&str; 3] = ["Axi S20", "Lith K12", "Lith Q3"];

fn relic<'a>(graph: &'a ItemGraph, base: &str) -> &'a item_graph::Relic {
    graph
        .relics()
        .by_base(base)
        .unwrap_or_else(|| panic!("{base}"))
}

/// The Xaku Prime Systems Blueprint: in the cut, only Axi S20 drops it.
fn xaku_systems(graph: &ItemGraph) -> String {
    relic(graph, "Axi S20")
        .rewards
        .iter()
        .find(|reward| reward.name == "Xaku Prime Systems Blueprint")
        .and_then(|reward| reward.path.clone())
        .unwrap()
}

fn with_tables(tables: &[u8]) -> ItemGraph {
    ItemGraph::from_exports(Exports {
        catalog: &common::fixture("fixture-catalog.json"),
        relics: &common::fixture("fixture-relics.json"),
        recipes: None,
        drop_tables: Some(tables),
    })
    .unwrap()
}

#[test]
fn the_drop_tables_decide_vaulting_where_the_wfcd_files_disagree() {
    let graph = common::graph();
    for base in CONFLICTS {
        let relic = relic(&graph, base);
        assert!(relic.vaulted, "{base}");
        assert_eq!(relic.vaulted_by, VaultAuthority::DropTables, "{base}");
    }
    // In the tables: a mission (Lith C15), a Void Storm or Conclave reward only (Axi C13, which
    // the item catalog flags vaulted), a Kuva Siphon (Requiem Eterna, no refinements).
    for base in ["Lith C15", "Neo Y2", "Axi C13", "Requiem Eterna Relic"] {
        assert!(!relic(&graph, base).vaulted, "{base}");
    }
    let xaku = xaku_systems(&graph);
    assert_eq!(graph.vault_status(&xaku), VaultStatus::Vaulted);
    assert!(graph.sources(&xaku).iter().any(|source| matches!(
        source,
        Source::Relic { name, vaulted: true, .. } if name == "Axi S20"
    )));
    let decoded = graph
        .decode_relic(&relic(&graph, "Axi S20").drop_path())
        .unwrap();
    assert_eq!(decoded.vaulted, Some(true));
}

#[test]
fn a_mission_or_bounty_drop_in_the_tables_unvaults_a_relic() {
    let mission = br#"{"missionRewards":{"Sedna":{"Hydron":{"gameMode":"Defense","rewards":{"A":[{"itemName":"Axi S20 Relic","chance":10}]}}}}}"#;
    let bounty = br#"{"missionRewards":{},"cetusBountyRewards":[{"bountyLevel":"Level 5 - 15 Cetus Bounty","rewards":{"A":[{"itemName":"Lith K12 Relic (Radiant)","chance":5,"stage":"Stage 1"}]}}]}"#;
    let graph = with_tables(mission);
    assert!(!relic(&graph, "Axi S20").vaulted);
    assert_eq!(
        relic(&graph, "Axi S20").vaulted_by,
        VaultAuthority::DropTables
    );
    assert!(relic(&graph, "Lith K12").vaulted);
    assert_eq!(
        graph.vault_status(&xaku_systems(&graph)),
        VaultStatus::InRelics
    );
    let graph = with_tables(bounty);
    assert!(!relic(&graph, "Lith K12").vaulted);
    assert!(relic(&graph, "Axi S20").vaulted);
    // A relic flagged unvaulted by both WFCD files is still vaulted when the tables omit it.
    assert!(relic(&graph, "Axi A1").vaulted);
}

#[test]
fn varzia_stock_and_syndicate_offers_do_not_unvault_a_relic() {
    let offers = br#"{"missionRewards":{},"syndicates":{"Cephalon Simaris":[{"item":"Axi S20 Relic","place":"Cephalon Simaris","standing":1}]}}"#;
    let mut graph = with_tables(offers);
    let path = relic(&graph, "Axi S20").drop_path();
    graph.add_offer(
        &path,
        Source::Varzia {
            cost: None,
            currency: None,
            availability: item_graph::Availability::LiveNow,
        },
    );
    assert!(relic(&graph, "Axi S20").vaulted);
    assert_eq!(
        graph.vault_status(&xaku_systems(&graph)),
        VaultStatus::Vaulted
    );
}

/// The cut's catalog and relic files with their `fetched_unix` swapped, so relic-generation.json
/// is the newer one.
fn relic_generation_newer() -> (Vec<u8>, Vec<u8>) {
    let mut catalog: serde_json::Value =
        serde_json::from_slice(&common::fixture("fixture-catalog.json")).unwrap();
    let mut relics: serde_json::Value =
        serde_json::from_slice(&common::fixture("fixture-relics.json")).unwrap();
    let (old, new) = (
        catalog["fetched_unix"].clone(),
        relics["fetched_unix"].clone(),
    );
    assert!(
        old.as_u64() > new.as_u64(),
        "the cut's catalog is the newer file"
    );
    catalog["fetched_unix"] = new;
    relics["fetched_unix"] = old;
    (
        serde_json::to_vec(&catalog).unwrap(),
        serde_json::to_vec(&relics).unwrap(),
    )
}

#[test]
fn without_the_drop_tables_the_newer_wfcd_file_decides() {
    // The real cut: the item catalog is newer, and flags the three vaulted.
    let graph = common::wfcd_only_graph();
    for base in CONFLICTS {
        assert!(relic(&graph, base).vaulted, "{base}");
        assert_eq!(relic(&graph, base).vaulted_by, VaultAuthority::Catalog);
    }
    assert_eq!(
        graph.vault_status(&xaku_systems(&graph)),
        VaultStatus::Vaulted
    );

    let (catalog, relics) = relic_generation_newer();
    let graph = ItemGraph::from_exports(Exports {
        catalog: &catalog,
        relics: &relics,
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    for base in CONFLICTS {
        assert!(!relic(&graph, base).vaulted, "{base}");
        assert_eq!(
            relic(&graph, base).vaulted_by,
            VaultAuthority::RelicGeneration
        );
    }
    assert_eq!(
        graph.vault_status(&xaku_systems(&graph)),
        VaultStatus::InRelics
    );
    // Axi C13 is in the catalog only: its flag stands whichever file is newer.
    assert!(relic(&graph, "Axi C13").vaulted);
    assert_eq!(relic(&graph, "Axi C13").vaulted_by, VaultAuthority::Catalog);
}

#[test]
fn drop_tables_without_mission_rewards_are_not_a_vaulting_authority() {
    // A file with only syndicate offers says nothing about relics: fall back, don't vault all.
    let graph = with_tables(br#"{"syndicates":{}}"#);
    assert_eq!(relic(&graph, "Axi S20").vaulted_by, VaultAuthority::Catalog);
    assert!(!relic(&graph, "Lith C15").vaulted);
}

#[test]
fn a_resource_keeps_its_location_line_and_nothing_else_of_its_description() {
    let catalog = br#"[
        {"uniqueName":"/Lotus/R/Ore","name":"Ore","category":"Resources","description":"Shiny.\nLocation:   \n Cambion Drift (Deimos) from Mining.  \nMore text"},
        {"uniqueName":"/Lotus/R/Empty","name":"Empty","category":"Misc","description":"Location:   "},
        {"uniqueName":"/Lotus/R/None","name":"None","category":"Resources"},
        {"uniqueName":"/Lotus/W/Gun","name":"Gun","category":"Primary","description":"Location: Somewhere"}
    ]"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog,
        relics: b"[]",
        recipes: None,
        drop_tables: None,
    })
    .unwrap();
    let location = |path: &str| graph.item(path).unwrap().location.clone();
    assert_eq!(
        location("/Lotus/R/Ore").as_deref(),
        Some("Cambion Drift (Deimos) from Mining.")
    );
    assert_eq!(location("/Lotus/R/Empty"), None);
    assert_eq!(location("/Lotus/R/None"), None);
    // The planner reads it for resources only.
    assert_eq!(location("/Lotus/W/Gun"), None);
}

#[test]
fn a_de_recipe_says_whether_building_consumes_its_blueprint() {
    // From the real export: the Eidolon alloy blueprint builds 20 and is kept.
    let recipes = br#"{"ExportRecipes":[{"uniqueName":"/Lotus/Types/Recipes/EidolonRecipes/Prospecting/CommonOreAAlloyABlueprint","resultType":"/Lotus/Types/Items/Gems/Eidolon/CommonOreAAlloyAItem","buildPrice":500,"buildTime":60,"num":20,"consumeOnUse":false,"ingredients":[]},{"uniqueName":"/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint","resultType":"/Lotus/Weapons/Tenno/Pistols/PrimeVasto/AkPrimeVasto/AkPrimeVastoPistol","buildPrice":15000,"buildTime":43200,"num":1,"consumeOnUse":true,"ingredients":[]}]}"#;
    let graph = ItemGraph::from_exports(Exports {
        catalog: &common::fixture("fixture-catalog.json"),
        relics: &common::fixture("fixture-relics.json"),
        recipes: Some(recipes),
        drop_tables: None,
    })
    .unwrap();
    let alloy = graph
        .recipe("/Lotus/Types/Recipes/EidolonRecipes/Prospecting/CommonOreAAlloyABlueprint")
        .unwrap();
    assert_eq!(
        (alloy.quantity, alloy.consume_on_use),
        (Some(20), Some(false))
    );
    let akvasto = graph
        .recipe("/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint")
        .unwrap();
    assert_eq!(akvasto.consume_on_use, Some(true));
    // WFCD does not say.
    let wfcd = common::wfcd_only_graph();
    let recipe = wfcd
        .recipe("/Lotus/Types/Recipes/Weapons/AkvastoPrimeBlueprint")
        .unwrap();
    assert_eq!(recipe.consume_on_use, None);
}

#[test]
fn canonical_paths_named_covers_components_and_their_blueprints() {
    let graph = common::graph();
    // A component's blueprint name, which no top-level item has, means one canonical path.
    assert_eq!(
        graph.canonical_paths_named("Garuda Prime Chassis Blueprint"),
        [GARUDA_PRIME_CHASSIS]
    );
    assert!(
        graph
            .paths_named("Garuda Prime Chassis Blueprint")
            .is_empty()
    );
    // Two top-level Grimoires: both paths.
    assert_eq!(graph.canonical_paths_named("Grimoire").len(), 2);
    assert!(graph.canonical_paths_named("No Such Thing").is_empty());
}

/// WFCD lists a Warframe part as its `…Component`; relics and the inventory hold the
/// `…Blueprint`. Before DE's recipes are fetched the graph must still name the blueprint, or
/// every list that checks a wanted path against the graph drops it.
#[test]
fn a_part_blueprint_is_named_after_its_component_without_des_recipes() {
    const BLUEPRINT: &str = "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeChassisBlueprint";
    for graph in [common::wfcd_only_graph(), common::graph()] {
        assert_eq!(
            graph.name_of(BLUEPRINT).as_deref(),
            Some("Garuda Prime Chassis Blueprint")
        );
    }
    assert_eq!(
        common::wfcd_only_graph().name_of("/Lotus/Types/Recipes/WarframeRecipes/NoSuchBlueprint"),
        None
    );
}

/// The official tables file a node's caches as "Sabmir Cloud (Caches)" with the mode "Caches".
/// The route is the node and the mode once, as WFCD spells it: "Sabmir Cloud (Caches)".
#[test]
fn a_cache_route_names_its_node_without_the_mode() {
    let graph = common::graph();
    let relic = graph
        .relics()
        .iter()
        .find(|relic| relic.base == "Neo Y2")
        .expect("Neo Y2");
    let caches: Vec<String> = graph
        .sources(&relic.drop_path())
        .into_iter()
        .filter_map(|source| match source {
            Source::Mission {
                node, mission_type, ..
            } if mission_type == "Caches" => Some(node),
            _ => None,
        })
        .collect();
    assert!(
        caches.contains(&"Veil Proxima/Sabmir Cloud".to_owned()),
        "{caches:?}"
    );
    // Only a suffix that repeats the mode goes: Conclave's "Annihilation (Extra)" stays.
    assert!(caches.iter().all(|node| !node.ends_with(')')), "{caches:?}");
}
