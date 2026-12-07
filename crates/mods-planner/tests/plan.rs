use std::collections::BTreeMap;

use mods_planner::{
    ArcaneState, CardGroup, FusionCost, ModCatalog, ModsInput, ModsView, Rarity, arcane_copies,
    arcane_rank_from, plan,
};
use serde_json::{Value, json};
use warframe_domain::{CatalogItem, Category, InventoryEntry, ItemId};

fn wfcd_mod(path: &str, name: &str, item_type: &str, rarity: &str, fusion_limit: u32) -> Value {
    json!({
        "uniqueName": path, "name": name, "category": "Mods", "type": item_type,
        "rarity": rarity, "fusionLimit": fusion_limit, "tradable": true,
    })
}

fn wfcd_arcane(path: &str, name: &str, ranks: usize) -> Value {
    json!({
        "uniqueName": path, "name": name, "category": "Arcanes", "type": "Primary Arcane",
        "rarity": "Rare", "tradable": true, "levelStats": vec![json!({"stats": []}); ranks],
    })
}

fn catalog(items: Vec<Value>) -> ModCatalog {
    ModCatalog::from_wfcd_json(&serde_json::to_vec(&items).unwrap()).unwrap()
}

fn entry(id: &str, name: &str, category: Category, quantity: u32) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(id).unwrap(), name, category).unwrap(),
        quantity,
    )
}

fn view(catalog: &ModCatalog, holdings: &[InventoryEntry]) -> ModsView {
    view_priced(catalog, holdings, &BTreeMap::new())
}

fn view_priced(
    catalog: &ModCatalog,
    holdings: &[InventoryEntry],
    prices: &BTreeMap<String, u32>,
) -> ModsView {
    plan(&ModsInput {
        catalog,
        holdings,
        prices,
        endo: Some(5_000),
        credits: None,
    })
}

fn missing_names(view: &ModsView) -> Vec<&str> {
    view.missing.iter().map(|card| card.name.as_str()).collect()
}

const SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod";
const FLAWED_SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/Beginner/WeaponDamageAmountModBeginner";
const SERRATION_INTERMEDIATE: &str =
    "/Lotus/Upgrades/Mods/Rifle/Intermediate/WeaponDamageAmountModIntermediate";
const MAGLEV: &str = "/Lotus/Upgrades/Mods/Warframe/AvatarSlideBoostMod";
const MAGLEV_BEGINNER: &str = "/Lotus/Upgrades/Mods/Warframe/Beginner/AvatarSlideBoostModBeginner";

/// WFCD's Serration family as published: the plain card, the Flawed copy and an Intermediate
/// duplicate, all named "Serration". Maglev exists only at its Beginner path.
fn serration_and_maglev() -> ModCatalog {
    catalog(vec![
        wfcd_mod(FLAWED_SERRATION, "Serration", "Primary Mod", "Uncommon", 3),
        wfcd_mod(
            SERRATION_INTERMEDIATE,
            "Serration",
            "Primary Mod",
            "Uncommon",
            5,
        ),
        wfcd_mod(SERRATION, "Serration", "Primary Mod", "Uncommon", 10),
        wfcd_mod(MAGLEV_BEGINNER, "Maglev", "Warframe Mod", "Uncommon", 3),
    ])
}

#[test]
fn fusion_costs_match_the_games_tables() {
    // A Primed mod from rank 0 to 10, and Serration: the wiki's published totals.
    assert_eq!(
        FusionCost::rank_up(Rarity::Legendary, 0, 10),
        FusionCost {
            endo: 40_920,
            credits: 1_976_436
        }
    );
    assert_eq!(
        FusionCost::rank_up(Rarity::Uncommon, 0, 10),
        FusionCost {
            endo: 20_460,
            credits: 988_218
        }
    );
    // Part-ranked: only the ranks still to go are paid, ranks 4 and 5 of a common mod.
    assert_eq!(
        FusionCost::rank_up(Rarity::Common, 3, 5),
        FusionCost {
            endo: 240,
            credits: 11_592
        }
    );
    assert_eq!(
        FusionCost::rank_up(Rarity::Rare, 5, 5),
        FusionCost::default()
    );
}

#[test]
fn arcane_copy_counts() {
    assert_eq!([0, 1, 2, 3, 5].map(arcane_copies), [1, 3, 6, 10, 21]);
    assert_eq!(
        [1, 2, 3, 20, 21, 22].map(arcane_rank_from),
        [0, 0, 1, 4, 5, 5]
    );
}

#[test]
fn a_flawed_copy_does_not_hold_the_real_mod() {
    let catalog = serration_and_maglev();
    let holdings = [entry(FLAWED_SERRATION, "Serration", Category::Mod, 3)];
    let view = view(&catalog, &holdings);
    let serration: Vec<_> = view
        .missing
        .iter()
        .filter(|card| card.name == "Serration")
        .collect();
    assert_eq!(serration.len(), 1, "one card, not one per WFCD variant");
    assert_eq!(serration[0].path, SERRATION);
}

#[test]
fn the_plain_card_or_a_same_named_variant_holds_the_card() {
    let catalog = serration_and_maglev();
    for held in [SERRATION, SERRATION_INTERMEDIATE] {
        let holdings = [entry(&format!("{held}#5"), "Serration", Category::Mod, 1)];
        assert!(
            !missing_names(&view(&catalog, &holdings)).contains(&"Serration"),
            "{held}"
        );
    }
}

#[test]
fn a_mod_wfcd_lists_only_at_its_beginner_path_is_held_at_the_plain_path() {
    let catalog = serration_and_maglev();
    let holdings = [entry(MAGLEV, "Maglev", Category::Mod, 1)];
    assert!(!missing_names(&view(&catalog, &holdings)).contains(&"Maglev"));
    // And without a copy it is listed under the path the game holds it at.
    let missing = view(&catalog, &[]).missing;
    let maglev = missing.iter().find(|card| card.name == "Maglev").unwrap();
    assert_eq!(maglev.path, MAGLEV);
    // Holding the Flawed copy of it holds nothing.
    let flawed = [entry(MAGLEV_BEGINNER, "Maglev", Category::Mod, 1)];
    assert!(missing_names(&view(&catalog, &flawed)).contains(&"Maglev"));
}

#[test]
fn a_beginner_only_cards_ceiling_and_rarity_are_not_the_real_cards() {
    // WFCD gives Maglev only as Flawed Maglev: fusion limit 3, Uncommon. The real card ranks to 5.
    let catalog = serration_and_maglev();
    let rank_three =
        || entry(&format!("{MAGLEV}#3"), "Maglev", Category::Mod, 1).with_equipped(Some(1));
    // The row stores no ceiling, as TennoScope's do for this path: unknown, not finished.
    let mut held = rank_three();
    held.rank = Some(3);
    let view = view(&catalog, &[held]);
    assert!(view.upgrades.is_empty());
    assert_eq!(view.upgrades_unknown, 1);
    // With the ceiling on the row it is listed, at an unknown cost rather than the Flawed card's.
    let view = view_with(&catalog, rank_three().with_rank(3, Some(5)));
    let rows: Vec<_> = view
        .upgrades
        .iter()
        .map(|upgrade| (upgrade.rank, upgrade.max_rank, upgrade.cost))
        .collect();
    assert_eq!(rows, [(3, 5, None)]);
}

fn view_with(catalog: &ModCatalog, held: InventoryEntry) -> ModsView {
    view(catalog, &[held])
}

#[test]
fn same_named_cards_at_unrelated_paths_stay_apart() {
    let regular = "/Lotus/Upgrades/Mods/Warframe/HealthPickupGivesArmourMod";
    let tau = "/Lotus/Upgrades/Tau/HealthPickupGivesArmourMax";
    let catalog = catalog(vec![
        wfcd_mod(regular, "Health Conversion", "Warframe Mod", "Rare", 5),
        wfcd_mod(tau, "Health Conversion", "Warframe Mod", "Rare", 5),
    ]);
    let missing = view(
        &catalog,
        &[entry(tau, "Health Conversion", Category::Mod, 1)],
    )
    .missing;
    let paths: Vec<_> = missing.iter().map(|card| card.path.as_str()).collect();
    assert_eq!(paths, [regular]);
}

#[test]
fn a_flawed_copy_of_a_card_published_at_another_path_lists_no_phantom() {
    // Reflex Coil: Flawed at a Beginner path whose plain path does not exist; the real card is
    // published, and held, at another path.
    let real = "/Lotus/Upgrades/Mods/Melee/WeaponMeleeChargeRateMod";
    let catalog = catalog(vec![
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Melee/Beginner/WeaponMeleeChannelingEfficiencyModBeginner",
            "Reflex Coil",
            "Melee Mod",
            "Uncommon",
            3,
        ),
        wfcd_mod(real, "Reflex Coil", "Melee Mod", "Uncommon", 5),
    ]);
    assert_eq!(missing_names(&view(&catalog, &[])), ["Reflex Coil"]);
    assert!(
        view(&catalog, &[entry(real, "Reflex Coil", Category::Mod, 9)])
            .missing
            .is_empty()
    );
}

#[test]
fn a_primed_card_is_its_own_card() {
    let catalog = catalog(vec![
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Pistol/WeaponCritChanceMod",
            "Pistol Gambit",
            "Secondary Mod",
            "Common",
            5,
        ),
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Pistol/Expert/WeaponCritChanceModBeginnerExpert",
            "Primed Pistol Gambit",
            "Secondary Mod",
            "Legendary",
            10,
        ),
    ]);
    let holdings = [entry(
        "/Lotus/Upgrades/Mods/Pistol/WeaponCritChanceMod",
        "Pistol Gambit",
        Category::Mod,
        1,
    )];
    assert_eq!(
        missing_names(&view(&catalog, &holdings)),
        ["Primed Pistol Gambit"]
    );
}

#[test]
fn rivens_focus_and_codex_hidden_entries_are_not_listed() {
    let mut hidden = wfcd_mod(
        "/Lotus/Upgrades/Mods/Railjack/Engineering/BaseMaxArmor",
        "Unfused Artifact",
        "Plexus Mod",
        "Common",
        5,
    );
    hidden["excludeFromCodex"] = json!(true);
    let catalog = catalog(vec![
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod",
            "Rifle Riven Mod",
            "Rifle Riven Mod",
            "Rare",
            515,
        ),
        wfcd_mod(
            "/Lotus/Upgrades/Focus/Power/Active/DashElectricityFocusUpgrade",
            "Lightning Dash",
            "Focus Way",
            "Rare",
            3,
        ),
        hidden,
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Warframe/ElectricalParkourTwoMod",
            "Lightning Dash",
            "Warframe Mod",
            "Rare",
            10,
        ),
    ]);
    let view = view(&catalog, &[]);
    assert_eq!(missing_names(&view), ["Lightning Dash"]);
    assert_eq!(view.missing[0].group, CardGroup::Warframe);
}

#[test]
fn augments_for_held_frames_come_first() {
    let afterburn = "/Lotus/Powersuits/Dragon/DragonBreathAugmentCard";
    let surging_dash = "/Lotus/Powersuits/Excalibur/SlashDashAugmentCard";
    let catalog = catalog(vec![
        wfcd_mod(afterburn, "Afterburn", "Warframe Mod", "Rare", 3),
        wfcd_mod(surging_dash, "Surging Dash", "Warframe Mod", "Rare", 3),
        wfcd_mod(SERRATION, "Serration", "Primary Mod", "Uncommon", 10),
    ]);
    let holdings = [
        // Chroma's augments live with Chroma's folder, which also holds the Prime.
        entry(
            "/Lotus/Powersuits/Dragon/DragonPrime",
            "Chroma Prime",
            Category::Frame,
            1,
        ),
        // Mastered and sold: not a frame the account has.
        entry(
            "/Lotus/Powersuits/Excalibur/Excalibur",
            "Excalibur",
            Category::Frame,
            0,
        ),
    ];
    let prices = BTreeMap::from([
        (SERRATION.to_owned(), 40),
        (afterburn.to_owned(), 5),
        (surging_dash.to_owned(), 20),
    ]);
    let view = view_priced(&catalog, &holdings, &prices);
    assert_eq!(
        missing_names(&view),
        ["Afterburn", "Serration", "Surging Dash"]
    );
    assert_eq!(view.missing[0].augment_for, ["Chroma Prime"]);
    assert!(view.missing[2].augment_for.is_empty());
    assert_eq!(view.missing[1].platinum, Some(40));
}

#[test]
fn unpriced_cards_sort_after_priced_ones() {
    let catalog = catalog(vec![
        wfcd_mod("/Lotus/Upgrades/Mods/A", "Alpha", "Melee Mod", "Common", 5),
        wfcd_mod("/Lotus/Upgrades/Mods/B", "Beta", "Melee Mod", "Common", 5),
        wfcd_mod("/Lotus/Upgrades/Mods/C", "Gamma", "Melee Mod", "Common", 5),
    ]);
    let prices = BTreeMap::from([
        ("/Lotus/Upgrades/Mods/B".to_owned(), 3),
        ("/Lotus/Upgrades/Mods/C".to_owned(), 9),
    ]);
    assert_eq!(
        missing_names(&view_priced(&catalog, &[], &prices)),
        ["Gamma", "Beta", "Alpha"]
    );
}

const STORMBRINGER: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponElectricityDamageMod";
const HEATED_CHARGE: &str = "/Lotus/Upgrades/Mods/Pistol/WeaponFireDamageMod";

fn upgrade_catalog() -> ModCatalog {
    catalog(vec![
        wfcd_mod(STORMBRINGER, "Stormbringer", "Primary Mod", "Uncommon", 5),
        wfcd_mod(
            HEATED_CHARGE,
            "Heated Charge",
            "Secondary Mod",
            "Uncommon",
            5,
        ),
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Melee/WeaponArmorPiercingDamageMod",
            "Sundering Strike",
            "Melee Mod",
            "Rare",
            5,
        ),
        json!({"uniqueName": "/Lotus/Upgrades/Mods/Odd/NoRarity", "name": "Odd", "category": "Mods",
               "type": "Melee Mod", "fusionLimit": 3}),
        wfcd_mod(
            "/Lotus/Upgrades/Mods/Randomized/LotusPistolRandomModRare",
            "Pistol Riven Mod",
            "Pistol Riven Mod",
            "Common",
            0,
        ),
    ])
}

#[test]
fn equipped_mods_below_max_rank_with_what_finishing_them_costs() {
    let catalog = upgrade_catalog();
    let holdings = [
        // Rank 2 of 5, from the row itself.
        entry(
            &format!("{STORMBRINGER}#2"),
            "Stormbringer",
            Category::Mod,
            1,
        )
        .with_rank(2, Some(5))
        .with_equipped(Some(1)),
        // An unranked stack stores neither rank nor max rank: the catalogue gives the ceiling.
        // Two of the four copies are in builds, and each needs its own fusion.
        entry(HEATED_CHARGE, "Heated Charge", Category::Mod, 4).with_equipped(Some(2)),
        // Already finished.
        entry(
            "/Lotus/Upgrades/Mods/Melee/WeaponArmorPiercingDamageMod#5",
            "Sundering Strike",
            Category::Mod,
            1,
        )
        .with_rank(5, Some(5))
        .with_equipped(Some(1)),
        // Not installed anywhere, or not known to be.
        entry(
            "/Lotus/Upgrades/Mods/Melee/WeaponArmorPiercingDamageMod",
            "Sundering Strike",
            Category::Mod,
            3,
        )
        .with_equipped(Some(0)),
        entry(SERRATION, "Serration", Category::Mod, 1),
        // Rivens are F13's.
        entry(
            "/Lotus/Upgrades/Mods/Randomized/LotusPistolRandomModRare#3",
            "Pistol Riven Mod",
            Category::Mod,
            1,
        )
        .with_rank(3, None)
        .with_equipped(Some(1)),
        // No rarity: listed, but its cost is unknown.
        entry("/Lotus/Upgrades/Mods/Odd/NoRarity", "Odd", Category::Mod, 1).with_equipped(Some(1)),
        // Not in the catalogue and no ceiling on the row: whether it is finished is unknown.
        entry(
            "/Lotus/Weapons/Tenno/Melee/MeleeTrees/StaffCmbOneMeleeTree",
            "Stance",
            Category::Mod,
            1,
        )
        .with_equipped(Some(1)),
    ];
    let view = view(&catalog, &holdings);
    let rows: Vec<_> = view
        .upgrades
        .iter()
        .map(|upgrade| {
            (
                upgrade.name.as_str(),
                upgrade.rank,
                upgrade.max_rank,
                upgrade.copies,
                upgrade.cost,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            // 20 × (2⁵ − 2²) = 560 Endo, cheapest first.
            (
                "Stormbringer",
                2,
                5,
                1,
                Some(FusionCost {
                    endo: 560,
                    credits: 27_048
                })
            ),
            // 2 × 20 × (2⁵ − 1) = 1,240 Endo.
            (
                "Heated Charge",
                0,
                5,
                2,
                Some(FusionCost {
                    endo: 1_240,
                    credits: 59_892
                })
            ),
            ("Odd", 0, 3, 1, None),
        ]
    );
    assert_eq!(
        view.upgrade_total,
        FusionCost {
            endo: 1_800,
            credits: 86_940
        }
    );
    assert_eq!(view.upgrades_unpriced, 1);
    assert_eq!(view.upgrades_unknown, 1);
    // Serration's row never said how many copies are installed: not counted as zero.
    assert_eq!(view.equipped_unknown, 1);
    assert_eq!((view.endo, view.credits), (Some(5_000), None));
}

#[test]
fn an_unestablished_installed_count_is_not_zero() {
    let catalog = upgrade_catalog();
    let holdings = [
        entry(HEATED_CHARGE, "Heated Charge", Category::Mod, 2),
        // At max rank: nothing to finish whether it is installed or not.
        entry(
            &format!("{STORMBRINGER}#5"),
            "Stormbringer",
            Category::Mod,
            1,
        )
        .with_rank(5, Some(5)),
    ];
    let view = view(&catalog, &holdings);
    assert!(view.upgrades.is_empty());
    assert_eq!(view.equipped_unknown, 1);
}

#[test]
fn equipped_never_counts_more_copies_than_are_held() {
    let catalog = upgrade_catalog();
    let holdings = [entry(HEATED_CHARGE, "Heated Charge", Category::Mod, 1).with_equipped(Some(3))];
    assert_eq!(view(&catalog, &holdings).upgrades[0].copies, 1);
}

const MERCILESS: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/PrimaryDamageOnKill";
const MOLT: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/PowerStrengthOnKill";
const THREE: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/RankThree";
const UNKNOWN: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/NoStats";
const LOOSE: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/Loose";
const SINGLE: &str = "/Lotus/Upgrades/CosmeticEnhancers/Offensive/Single";

#[test]
fn arcanes_count_copies_toward_max_rank() {
    let catalog = catalog(vec![
        wfcd_arcane(MERCILESS, "Primary Merciless", 6),
        wfcd_arcane(MOLT, "Molt Augmented", 6),
        wfcd_arcane(THREE, "Rank Three", 4),
        wfcd_arcane(UNKNOWN, "No Stats", 0),
        wfcd_arcane(SINGLE, "Single", 6),
        wfcd_arcane(LOOSE, "Loose", 6),
    ]);
    // The inventory stores no max rank for arcanes; the catalogue's stat table gives it.
    let holdings = [
        entry(MERCILESS, "Primary Merciless", Category::Arcane, 11),
        entry(MOLT, "Molt Augmented", Category::Arcane, 1),
        entry(&format!("{MOLT}#5"), "Molt Augmented", Category::Arcane, 1).with_rank(5, None),
        entry(THREE, "Rank Three", Category::Arcane, 6),
        entry(UNKNOWN, "No Stats", Category::Arcane, 2),
        entry(&format!("{SINGLE}#5"), "Single", Category::Arcane, 1).with_rank(5, None),
        // Enough copies for rank 5, none fused yet: not the same as a rank-5 copy.
        entry(LOOSE, "Loose", Category::Arcane, 21),
    ];
    let view = view(&catalog, &holdings);
    let rows: Vec<_> = view
        .arcanes
        .iter()
        .map(|arcane| {
            (
                arcane.name.as_str(),
                arcane.copies,
                arcane.needed,
                arcane.rank,
                arcane.reachable_rank,
                arcane.state,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            // 6 of 10 is closer than 11 of 21.
            ("Rank Three", 6, Some(10), 0, 2, ArcaneState::Short),
            ("Primary Merciless", 11, Some(21), 0, 3, ArcaneState::Short),
            ("Loose", 21, Some(21), 0, 5, ArcaneState::Ready),
            // A maxed copy plus an unranked one: one copy to spare.
            ("Molt Augmented", 22, Some(21), 5, 5, ArcaneState::Spare),
            ("Single", 21, Some(21), 5, 5, ArcaneState::Maxed),
            ("No Stats", 2, None, 0, 0, ArcaneState::Unknown),
        ]
    );
}

#[test]
fn an_empty_view_is_not_computed() {
    let view = ModsView::default();
    assert!(!view.available);
    let computed = plan(&ModsInput {
        catalog: &ModCatalog::default(),
        holdings: &[],
        prices: &BTreeMap::new(),
        endo: None,
        credits: None,
    });
    assert!(computed.available);
}
