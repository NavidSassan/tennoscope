use std::collections::BTreeMap;

use progression::{
    Account, Catalog, Element, Evolution, GearState, HeldRow, InstalledShard, NemesisWeapon,
    NodeProgress, Progression, Source, bundled_nodes, item_mastery_xp, mastery_rank_threshold,
    progression,
};

const FROST_PRIME: &str = "/Lotus/Powersuits/Frost/FrostPrime";
const EMBER: &str = "/Lotus/Powersuits/Ember/Ember";
const EMBER_PRIME: &str = "/Lotus/Powersuits/Ember/EmberPrime";
const RHINO: &str = "/Lotus/Powersuits/Rhino/Rhino";
const BRATON: &str = "/Lotus/Weapons/Tenno/Rifle/Rifle";
const BRATON_PRIME: &str = "/Lotus/Weapons/Tenno/Rifle/BratonPrime";
const KUVA_KOHM: &str = "/Lotus/Weapons/Grineer/KuvaLich/LongGuns/Kohm/KuvaKohm";
const GRIMOIRE_A: &str = "/Lotus/Weapons/Tenno/Grimoire/TnGrimoire";
const GRIMOIRE_B: &str = "/Lotus/Weapons/Tenno/Grimoire/TnGrimoireB";
const EXCALIBUR_PRIME: &str = "/Lotus/Powersuits/Excalibur/ExcaliburPrime";
const VOIDRIG: &str = "/Lotus/Powersuits/EntratiMech/NechroTech";
const BALLA: &str = "/Lotus/Weapons/Ostron/Melee/ModularMelee01/Tip/TipOne";
const PARA_MOA: &str = "/Lotus/Types/Friendly/Pets/MoaPets/MoaPetParts/MoaPetHeadPara";
const MOTE_PRISM: &str =
    "/Lotus/Weapons/Sentients/OperatorAmplifiers/SentTrainingAmplifier/SentAmpTrainingBarrel";
const BRATON_GENESIS: &str =
    "/Lotus/Types/Items/MiscItems/IncarnonAdapters/Primary/BratonIncarnonUnlocker";
const LATO_GENESIS: &str =
    "/Lotus/Types/Items/MiscItems/IncarnonAdapters/Secondary/LatoIncarnonUnlocker";
const LATO: &str = "/Lotus/Weapons/Tenno/Pistol/Pistol";
const DUAL_CODA: &str = "/Lotus/Weapons/Infested/Pistols/InfDualPistols/CodaDualTorxica";
const VENARI: &str = "/Lotus/Powersuits/Khora/Kavat/KhoraKavatPowerSuit";
const PLEXUS: &str = "/Lotus/Types/Game/CrewShip/RailJack/DefaultHarness";
const SIROCCO: &str = "/Lotus/Weapons/Operator/Pistols/DrifterPistol/DrifterPistolPlayerWeapon";
const CESTRA: &str = "/Lotus/Weapons/Corpus/Pistols/CorpusMinigun/CorpusMinigun";
const DUAL_CESTRA: &str = "/Lotus/Weapons/Corpus/Pistols/CorpusMinigun/DualCorpusMinigun";
const CESTRA_GENESIS: &str =
    "/Lotus/Types/Items/MiscItems/IncarnonAdapters/Secondary/CestraIncarnonUnlocker";
const LACERA: &str = "/Lotus/Weapons/Tenno/Zariman/Melee/Dagger/ZarimanDaggerWeapon";
const CRIMSON: &str = "/Lotus/Types/Gameplay/NarmerSorties/ArchonCrystalAmar";
const CRIMSON_TAU: &str = "/Lotus/Types/Gameplay/NarmerSorties/ArchonCrystalAmarMythic";
const AZURE: &str = "/Lotus/Types/Gameplay/NarmerSorties/ArchonCrystalBoreal";
const VORS_PRIZE: &str = "/Lotus/Types/Keys/VorsPrize/VorsPrizeQuestKeyChain";
const ARCHWING_QUEST: &str = "/Lotus/Types/Keys/ArchwingQuest/ArchwingQuestKeyChain";
const DOJO_KEY: &str = "/Lotus/Types/Keys/DojoKey";

/// A WFCD-shaped catalog cut to the cases each test needs.
fn catalog() -> Catalog {
    let doc = serde_json::json!({ "catalog": [
        {"uniqueName": FROST_PRIME, "name": "Frost Prime", "category": "Warframes", "type": "Warframe", "masterable": true, "isPrime": true, "components": [{}]},
        {"uniqueName": EMBER, "name": "Ember", "category": "Warframes", "type": "Warframe", "masterable": true, "components": [{}]},
        {"uniqueName": EMBER_PRIME, "name": "Ember Prime", "category": "Warframes", "type": "Warframe", "masterable": true, "isPrime": true},
        {"uniqueName": RHINO, "name": "Rhino", "category": "Warframes", "type": "Warframe", "masterable": true},
        {"uniqueName": EXCALIBUR_PRIME, "name": "Excalibur Prime", "category": "Warframes", "type": "Warframe", "masterable": true, "isPrime": true},
        {"uniqueName": VOIDRIG, "name": "Voidrig", "category": "Warframes", "type": "Necramech", "masterable": true},
        {"uniqueName": BRATON, "name": "Braton", "category": "Primary", "type": "Rifle", "masterable": true},
        {"uniqueName": BRATON_PRIME, "name": "Braton Prime", "category": "Primary", "type": "Rifle", "masterable": true, "isPrime": true},
        {"uniqueName": LATO, "name": "Lato", "category": "Secondary", "type": "Pistol", "masterable": true},
        {"uniqueName": LACERA, "name": "Lacera", "category": "Melee", "type": "Melee", "masterable": true},
        {"uniqueName": DUAL_CODA, "name": "Dual Coda Torxica", "category": "Secondary", "type": "Pistol", "masterable": true, "maxLevelCap": 40},
        // WFCD files these wrongly: Venari unmasterable, Sirocco a primary.
        {"uniqueName": VENARI, "name": "Venari", "category": "Pets", "type": "Warframe", "masterable": false},
        {"uniqueName": SIROCCO, "name": "Sirocco", "category": "Primary", "type": "Pistol", "masterable": true},
        {"uniqueName": CESTRA, "name": "Cestra", "category": "Secondary", "type": "Pistol", "masterable": true},
        {"uniqueName": DUAL_CESTRA, "name": "Dual Cestra", "category": "Secondary", "type": "Dual Pistols", "masterable": true},
        {"uniqueName": CESTRA_GENESIS, "name": "Cestra Incarnon Genesis", "category": "Misc", "type": "Equipment Adapter"},
        {"uniqueName": KUVA_KOHM, "name": "Kuva Kohm", "category": "Primary", "type": "Shotgun", "masterable": true, "maxLevelCap": 40},
        // Two catalog rows for one item: the held one is picked, and both ids count.
        {"uniqueName": GRIMOIRE_A, "name": "Grimoire", "category": "Secondary", "type": "Pistol", "masterable": true},
        {"uniqueName": GRIMOIRE_B, "name": "Grimoire", "category": "Secondary", "type": "Pistol", "masterable": true},
        {"uniqueName": BALLA, "name": "Balla", "category": "Melee", "type": "Zaw Component", "masterable": true},
        {"uniqueName": PARA_MOA, "name": "Para Moa", "category": "Pets", "type": "Pets", "masterable": true},
        // WFCD calls prisms unmasterable; the game pays mastery for them.
        {"uniqueName": MOTE_PRISM, "name": "Mote Prism", "category": "Misc", "type": "Amp", "masterable": false},
        {"uniqueName": "/Lotus/Types/Game/KubrowPet/Skin", "name": "Thing Skin", "category": "Skins", "type": "Skin", "masterable": true},
        {"uniqueName": BRATON_GENESIS, "name": "Braton Incarnon Genesis", "category": "Misc", "type": "Equipment Adapter"},
        {"uniqueName": LATO_GENESIS, "name": "Lato Incarnon Genesis", "category": "Misc", "type": "Equipment Adapter"},
        {"uniqueName": CRIMSON, "name": "Crimson Archon Shard", "category": "Misc", "type": "Misc"},
        {"uniqueName": CRIMSON_TAU, "name": "Tauforged Crimson Archon Shard", "category": "Misc", "type": "Misc"},
        {"uniqueName": AZURE, "name": "Azure Archon Shard", "category": "Misc", "type": "Misc"},
        {"uniqueName": "/Lotus/Types/Gameplay/NarmerSorties/ArchonCrystal", "name": "Archon Shard", "category": "Misc", "type": "Misc"},
        {"uniqueName": VORS_PRIZE, "name": "Vor's Prize", "category": "Quests", "type": "Quests"},
        {"uniqueName": ARCHWING_QUEST, "name": "The Archwing", "category": "Quests", "type": "Quests"},
        {"uniqueName": DOJO_KEY, "name": "Clan Key", "category": "Quests", "type": "Quests"}
    ]});
    Catalog::from_json(doc.to_string().as_bytes()).expect("fixture catalog parses")
}

fn row(path: &str, quantity: u32, mastered: bool) -> HeldRow {
    HeldRow {
        path: path.to_owned(),
        quantity,
        mastered,
    }
}

fn gear<'a>(report: &'a Progression, path: &str) -> &'a progression::GearLine {
    report
        .gear
        .iter()
        .find(|line| line.path == path)
        .unwrap_or_else(|| panic!("{path} is listed"))
}

fn source(report: &Progression, source: Source) -> &progression::SourceProgress {
    report
        .sources
        .iter()
        .find(|line| line.source == source)
        .unwrap_or_else(|| panic!("{source:?} is listed"))
}

#[test]
fn item_xp_follows_rank_cap_and_rate() {
    // plan.py's MasteryXpTest cases: weapons pay 100 per rank, frame-like gear 200.
    let cases = [
        (
            r#"{"name":"Dual Coda Torxica","category":"Secondary","type":"Pistol","maxLevelCap":40}"#,
            4000,
        ),
        (
            r#"{"name":"Braton","category":"Primary","type":"Rifle"}"#,
            3000,
        ),
        (
            r#"{"name":"Excalibur","category":"Warframes","type":"Warframe"}"#,
            6000,
        ),
        (
            r#"{"name":"Voidrig","category":"Warframes","type":"Necramech"}"#,
            8000,
        ),
        (
            r#"{"name":"Smeeta Kavat","category":"Pets","type":"Pets"}"#,
            6000,
        ),
        (
            r#"{"name":"Helios","category":"Sentinels","type":"Sentinel"}"#,
            6000,
        ),
        (
            r#"{"name":"Odonata","category":"Archwing","type":"Archwing"}"#,
            6000,
        ),
        (
            r#"{"name":"Deth Machine Rifle","category":"Primary","type":"Companion Weapon"}"#,
            3000,
        ),
        (
            r#"{"name":"Kuva Ayanga","category":"Arch-Gun","type":"Arch-Gun","maxLevelCap":40}"#,
            4000,
        ),
        (
            r#"{"name":"Bad Baby","category":"Misc","type":"K-Drive Component","uniqueName":"/Lotus/Types/Vehicles/Hoverboard/HoverboardParts/PartComponents/HoverboardSolarisA/HoverboardSolarisADeck"}"#,
            6000,
        ),
    ];
    for (item, xp) in cases {
        let item: progression::CatalogItem = serde_json::from_str(item).expect("item parses");
        assert_eq!(item_mastery_xp(&item), xp, "{}", item.name);
    }
}

#[test]
fn rank_thresholds_switch_to_legendary_after_thirty() {
    assert_eq!(mastery_rank_threshold(0), 0);
    assert_eq!(mastery_rank_threshold(5), 62_500);
    assert_eq!(mastery_rank_threshold(30), 2_250_000);
    // Legendary 1 is linear, not 2,500 × 31².
    assert_eq!(mastery_rank_threshold(31), 2_397_500);
    assert_eq!(mastery_rank_threshold(33), 2_692_500);
}

#[test]
fn bundled_star_chart_pays_the_known_total() {
    let nodes = bundled_nodes();
    let total: u64 = nodes.iter().map(|node| u64::from(node.xp)).sum();
    // warframe-public-export-plus nodes (14,569) plus 13 junctions at 1,000; the wiki's
    // "Mastery Rank" total table says the same.
    assert_eq!(total, 27_569);
    assert_eq!(nodes.iter().filter(|node| node.junction).count(), 13);
    assert!(nodes.iter().all(|node| node.xp > 0));
}

#[test]
fn bundled_table_matches_the_pinned_export_revision() {
    // F14 fetches the same package at runtime; both pin one revision. Regenerate the table
    // with scripts/gen_mastery_sources.py whenever the pin moves.
    assert_eq!(
        progression::bundled_source(),
        format!("warframe-public-export-plus {PEPLUS_VERSION} (MIT)")
    );
}

const PEPLUS_VERSION: &str = "0.6.13";

#[test]
fn nemesis_bonus_is_linear_in_the_roll() {
    assert_eq!(progression::nemesis_bonus_pct(0), 25.0);
    assert_eq!(progression::nemesis_bonus_pct(0x3FFF_FFFF), 60.0);
    // Half the roll range: 42.5%.
    assert_eq!(progression::nemesis_bonus_pct(0x2000_0000), 42.5);
}

#[test]
fn gear_states_without_affinity() {
    let rows = [
        row(FROST_PRIME, 0, true), // mastered, then sold
        row(EMBER, 1, false),      // held: level it
        row(GRIMOIRE_B, 1, false),
        row(EXCALIBUR_PRIME, 1, true),
        // A modular row is the generic weapon; it says nothing about which strike it carries.
        row("/Lotus/Weapons/Ostron/Melee/LotusModularWeapon", 1, false),
    ];
    let report = progression(&catalog(), &rows, &Account::default());

    assert_eq!(gear(&report, FROST_PRIME).state, GearState::Mastered);
    assert_eq!(gear(&report, EMBER).state, GearState::Leveling);
    assert_eq!(gear(&report, RHINO).state, GearState::Missing);
    // One line per duplicate group, named by the copy that is held.
    let grimoires: Vec<_> = report
        .gear
        .iter()
        .filter(|line| line.name == "Grimoire")
        .collect();
    assert_eq!(grimoires.len(), 1);
    assert_eq!(grimoires[0].path, GRIMOIRE_B);
    assert_eq!(grimoires[0].state, GearState::Leveling);
    // Founders gear counts only once it is mastered: nobody else can still get it.
    assert_eq!(gear(&report, EXCALIBUR_PRIME).state, GearState::Mastered);
    // Modular parts are listed by the part that earns mastery, and stay unknown without XP.
    assert_eq!(gear(&report, BALLA).source, Source::Zaw);
    assert_eq!(gear(&report, BALLA).state, GearState::Unknown);
    assert_eq!(gear(&report, PARA_MOA).source, Source::Moa);
    assert_eq!(gear(&report, MOTE_PRISM).source, Source::Amp);
    // Path-keyed exceptions to WFCD's categories and masterable flags.
    assert_eq!(gear(&report, SIROCCO).source, Source::Amp);
    assert_eq!(gear(&report, VENARI).source, Source::Companions);
    // The decoder can't flag these mastered, so without affinity nothing says either way.
    assert_eq!(gear(&report, VENARI).state, GearState::Unknown);
    assert_eq!(gear(&report, PLEXUS).state, GearState::Unknown);
    assert_eq!(
        (gear(&report, PLEXUS).source, gear(&report, PLEXUS).xp),
        (Source::Companions, 6000)
    );
    assert!(report.gear.iter().all(|line| line.name != "Thing Skin"));

    // Leveling first, then missing, unknown, mastered.
    let order: Vec<GearState> = report.gear.iter().map(|line| line.state).collect();
    let mut sorted = order.clone();
    sorted.sort();
    assert_eq!(order, sorted);
    let level: Vec<&str> = report
        .level_these()
        .map(|line| line.name.as_str())
        .collect();
    assert_eq!(level, ["Ember", "Grimoire"]);

    let warframes = source(&report, Source::Warframes);
    // Frost Prime, Ember, Ember Prime, Rhino, Excalibur Prime, Voidrig.
    assert_eq!(
        (warframes.done, warframes.unknown, warframes.total),
        (2, 0, 6)
    );
    // No affinity: a sold copy could have paid part of it, so only an upper bound.
    assert_eq!(warframes.xp_left, None);
    assert_eq!(warframes.xp_left_at_most, 6000 * 3 + 8000);
    let zaw = source(&report, Source::Zaw);
    assert_eq!((zaw.done, zaw.unknown), (0, 11));
    assert_eq!((zaw.xp_left, zaw.xp_left_at_most), (None, 11 * 3000));
}

#[test]
fn founders_gear_is_listed_only_with_evidence_of_it() {
    let report = progression(&catalog(), &[], &Account::default());
    assert!(report.gear.iter().all(|line| line.path != EXCALIBUR_PRIME));
    // A zero reading is no evidence either.
    let zero = Account {
        affinity: Some(BTreeMap::from([(EXCALIBUR_PRIME.to_owned(), 0)])),
        ..Account::default()
    };
    let report = progression(&catalog(), &[], &zero);
    assert!(report.gear.iter().all(|line| line.path != EXCALIBUR_PRIME));

    // Held and part-levelled: level it, and its remaining XP counts.
    let levelled = Account {
        affinity: Some(BTreeMap::from([(EXCALIBUR_PRIME.to_owned(), 100_000)])),
        ..Account::default()
    };
    let report = progression(&catalog(), &[row(EXCALIBUR_PRIME, 1, false)], &levelled);
    let excalibur = gear(&report, EXCALIBUR_PRIME);
    assert_eq!(
        (excalibur.state, excalibur.rank, excalibur.xp_earned),
        (GearState::Leveling, Some(10), Some(2000))
    );
    assert!(
        report
            .level_these()
            .any(|line| line.path == EXCALIBUR_PRIME)
    );
    // Held with no affinity, or levelled and since sold: still listed.
    let held = progression(
        &catalog(),
        &[row(EXCALIBUR_PRIME, 1, false)],
        &Account::default(),
    );
    assert_eq!(gear(&held, EXCALIBUR_PRIME).state, GearState::Leveling);
    let sold = progression(&catalog(), &[], &levelled);
    assert_eq!(gear(&sold, EXCALIBUR_PRIME).state, GearState::Missing);
}

#[test]
fn affinity_ranks_gear_and_modular_parts() {
    let affinity = BTreeMap::from([
        (EMBER.to_owned(), 250_000), // frame: isqrt(250) = 15 → 3,000 of 6,000
        (KUVA_KOHM.to_owned(), 800_000), // rank 40 at 500 × 40²: 4,000
        (BALLA.to_owned(), 450_000), // strike at weapon rate: rank 30
        (PARA_MOA.to_owned(), 899_999), // head at frame rate: one short of 30
        (MOTE_PRISM.to_owned(), 0),
        (DUAL_CODA.to_owned(), 450_000), // rank 30 of 40: the row's mastered flag is wrong
    ]);
    let account = Account {
        affinity: Some(affinity),
        ..Account::default()
    };
    let rows = [
        row(EMBER, 1, false),
        row(KUVA_KOHM, 1, false),
        row(DUAL_CODA, 1, true),
    ];
    let report = progression(&catalog(), &rows, &account);

    let ember = gear(&report, EMBER);
    assert_eq!(
        (ember.state, ember.rank, ember.xp_earned),
        (GearState::Leveling, Some(15), Some(3000))
    );
    let kohm = gear(&report, KUVA_KOHM);
    assert_eq!(
        (kohm.state, kohm.rank, kohm.xp_earned),
        (GearState::Mastered, Some(40), Some(4000))
    );
    assert_eq!(gear(&report, BALLA).state, GearState::Mastered);
    // Nothing proves the head is held, so no "level it"; the partial rank still shows.
    let moa = gear(&report, PARA_MOA);
    assert_eq!(
        (moa.state, moa.rank, moa.xp_earned),
        (GearState::Unmastered, Some(29), Some(5800))
    );
    let prism = gear(&report, MOTE_PRISM);
    assert_eq!((prism.state, prism.rank), (GearState::Unmastered, Some(0)));
    let coda = gear(&report, DUAL_CODA);
    assert_eq!(
        (coda.state, coda.rank, coda.xp_earned),
        (GearState::Leveling, Some(30), Some(3000))
    );
    // Every reading is known, so XP left is exact: half of Ember, and all of Frost Prime,
    // Ember Prime, Rhino and Voidrig.
    assert_eq!(
        source(&report, Source::Warframes).xp_left,
        Some(3000 + 6000 * 3 + 8000)
    );
}

fn full_account() -> Account {
    Account {
        mastery_rank: Some(2),
        affinity: Some(BTreeMap::from([
            (FROST_PRIME.to_owned(), 900_000), // 6,000
            (BRATON.to_owned(), 125_000),      // isqrt(250) = 15 → 1,500
        ])),
        nodes: Some(vec![
            NodeProgress {
                tag: "SolNode27".to_owned(), // E Prime, 24
                completes: 3,
                steel_path: Some(true),
            },
            NodeProgress {
                tag: "SolNode1".to_owned(), // Galatea, 52
                completes: 1,
                steel_path: Some(false),
            },
            NodeProgress {
                tag: "SolNode400".to_owned(), // Teshub pays nothing
                completes: 1,
                steel_path: Some(false),
            },
        ]),
        junctions: Some(vec![NodeProgress {
            tag: "EarthToVenusJunction".to_owned(),
            completes: 1,
            steel_path: Some(false),
        }]),
        intrinsics: Some(BTreeMap::from([
            ("LPS_PILOTING".to_owned(), 2),
            ("LPS_DRIFT_COMBAT".to_owned(), 1),
            ("LPP_SPACE".to_owned(), 7),
        ])),
        ..Account::default()
    }
}

#[test]
fn total_mastery_xp_sums_every_source() {
    let report = progression(&catalog(), &[], &full_account());
    let earned = 6000 + 1500 + (24 + 24) + 52 + 1000 + 3 * 1500;
    assert_eq!(report.rank.earned, Some(earned));
    assert_eq!(report.rank.earned_at_least, earned);
    assert_eq!(report.rank.rank, Some(2));
    assert_eq!(report.rank.next_rank_at, Some(22_500));
    assert_eq!(report.rank.to_next, Some(22_500 - earned));
    assert!(report.rank.missing.is_empty());
    assert!(report.rank.unpriced.is_empty());

    let chart = source(&report, Source::StarChart);
    assert_eq!((chart.done, chart.unknown, chart.total), (3, 0, 182));
    assert_eq!(chart.xp_left, Some(27_569 - (24 + 52 + 1000)));
    let steel = source(&report, Source::SteelPath);
    assert_eq!((steel.done, steel.unknown), (1, 0));
    assert_eq!(steel.xp_left, Some(27_569 - 24));
    let railjack = source(&report, Source::RailjackIntrinsics);
    assert_eq!(
        (railjack.done, railjack.total, railjack.xp_left),
        (2, 50, Some(48 * 1500))
    );
    let drifter = source(&report, Source::DrifterIntrinsics);
    assert_eq!((drifter.done, drifter.total), (1, 40));

    let e_prime = report
        .star_chart
        .iter()
        .find(|node| node.tag == "SolNode27")
        .expect("E Prime pays mastery");
    assert_eq!(
        (
            e_prime.name.as_str(),
            e_prime.xp,
            e_prime.done,
            e_prime.steel_path
        ),
        ("E Prime", 24, Some(true), Some(true))
    );
    assert!(
        report
            .star_chart
            .iter()
            .all(|node| node.tag != "SolNode400")
    );
    // Unfinished nodes first.
    assert_eq!(report.star_chart.last().map(|n| n.done), Some(Some(true)));
    assert_eq!(
        report
            .intrinsic_points
            .as_ref()
            .map(|p| (p.railjack, p.drifter)),
        Some((7, 0))
    );
}

#[test]
fn an_unreported_steel_path_state_keeps_the_total_unknown() {
    let mut account = full_account();
    account.junctions.as_mut().expect("set")[0].steel_path = None;
    let report = progression(&catalog(), &[], &account);
    assert_eq!(report.rank.earned, None);
    assert_eq!(report.rank.missing, ["steel_path"]);
    let steel = source(&report, Source::SteelPath);
    // Unknown, and still counted as left.
    assert_eq!((steel.done, steel.unknown), (1, 1));
    assert_eq!((steel.xp_left, steel.xp_left_at_most), (None, 27_569 - 24));
}

#[test]
fn a_reading_nothing_can_price_keeps_the_total_unknown() {
    let mut account = full_account();
    account
        .affinity
        .as_mut()
        .expect("set")
        .insert("/Lotus/Unknown/Thing".to_owned(), 5_000);
    let report = progression(&catalog(), &[], &account);
    assert_eq!(report.rank.unpriced, ["/Lotus/Unknown/Thing"]);
    assert_eq!((report.rank.earned, report.rank.to_next), (None, None));
    assert_eq!(
        report.rank.earned_at_least,
        6000 + 1500 + 48 + 52 + 1000 + 4500
    );
}

#[test]
fn duplicate_catalog_entries_and_catalog_exceptions_pay_once() {
    let mut account = full_account();
    let affinity = account.affinity.as_mut().expect("set");
    // Both Grimoire paths report affinity: one item, the larger reading.
    affinity.insert(GRIMOIRE_A.to_owned(), 450_000);
    affinity.insert(GRIMOIRE_B.to_owned(), 125_000);
    // Uncatalogued or misfiled sources still pay.
    affinity.insert(VENARI.to_owned(), 900_000);
    affinity.insert(PLEXUS.to_owned(), 900_000);
    affinity.insert(SIROCCO.to_owned(), 450_000);
    let report = progression(&catalog(), &[], &account);
    let base = 6000 + 1500 + 48 + 52 + 1000 + 4500;
    assert_eq!(report.rank.earned, Some(base + 3000 + 6000 + 6000 + 3000));
    assert!(report.rank.unpriced.is_empty());
    let grimoire = report
        .gear
        .iter()
        .find(|line| line.name == "Grimoire")
        .expect("listed once");
    assert_eq!(
        (grimoire.state, grimoire.xp_earned),
        (GearState::Mastered, Some(3000))
    );
}

#[test]
fn a_mastered_flag_proves_only_the_rank_the_decoder_checked() {
    // The decoder flags Dual Coda Torxica at rank 30 although it ranks to 40: mastery unknown,
    // with rank 30's XP as a floor. Kuva Kohm's flag is checked at 40, so it proves mastery.
    let rows = [row(DUAL_CODA, 1, true), row(KUVA_KOHM, 1, true)];
    let report = progression(&catalog(), &rows, &Account::default());
    let coda = gear(&report, DUAL_CODA);
    assert_eq!(
        (coda.state, coda.rank, coda.xp_earned, coda.xp_proven),
        (GearState::Unknown, None, None, 3000)
    );
    let kohm = gear(&report, KUVA_KOHM);
    assert_eq!(
        (kohm.state, kohm.rank, kohm.xp_earned, kohm.xp_proven),
        (GearState::Mastered, Some(40), Some(4000), 4000)
    );
    assert_eq!(report.rank.earned_at_least, 3000 + 4000);
    let secondary = source(&report, Source::Secondary);
    assert_eq!(
        (secondary.done, secondary.unknown, secondary.xp_left),
        (0, 1, None)
    );
    // At most Torxica's last 10 ranks are left among those two.
    assert!(secondary.xp_left_at_most >= 1000);

    // With affinity known but no row for it, rank 30 is all the total can prove.
    let report = progression(&catalog(), &[row(DUAL_CODA, 1, true)], &full_account());
    assert_eq!(report.rank.earned, None);
    assert_eq!(report.rank.missing, ["item_rank"]);

    // An explicit zero reading is a reading: never levelled, whatever the flag says.
    let mut account = full_account();
    account
        .affinity
        .as_mut()
        .expect("set")
        .insert(DUAL_CODA.to_owned(), 0);
    let report = progression(&catalog(), &[row(DUAL_CODA, 1, true)], &account);
    let coda = gear(&report, DUAL_CODA);
    assert_eq!(
        (coda.state, coda.rank, coda.xp_earned),
        (GearState::Leveling, Some(0), Some(0))
    );
    assert!(report.rank.missing.is_empty());
}

#[test]
fn total_is_unknown_when_an_input_is_missing() {
    let mut account = full_account();
    account.intrinsics = None;
    let report = progression(&catalog(), &[row(FROST_PRIME, 1, true)], &account);
    assert_eq!(report.rank.earned, None);
    assert_eq!(report.rank.to_next, None);
    assert_eq!(report.rank.missing, ["intrinsics"]);
    assert_eq!(report.rank.earned_at_least, 6000 + 1500 + 48 + 52 + 1000);
    let railjack = source(&report, Source::RailjackIntrinsics);
    assert_eq!((railjack.done, railjack.unknown), (0, 50));

    // With no affinity the floor still counts every mastered item at its full XP.
    let report = progression(
        &catalog(),
        &[row(FROST_PRIME, 1, true), row(BRATON, 0, true)],
        &Account::default(),
    );
    assert_eq!(report.rank.earned, None);
    assert_eq!(report.rank.earned_at_least, 6000 + 3000);
    assert_eq!(
        report.rank.missing,
        [
            "mastery_rank",
            "affinity",
            "nodes",
            "junctions",
            "intrinsics"
        ]
    );
    let chart = source(&report, Source::StarChart);
    assert_eq!((chart.done, chart.unknown), (0, 182));
    assert!(report.star_chart.iter().all(|node| node.done.is_none()));
}

#[test]
fn helminth_names_what_to_feed_and_what_to_keep() {
    let rows = [
        row(EMBER, 1, true),
        row(RHINO, 1, false),
        row(EMBER_PRIME, 1, true),
    ];
    let report = progression(&catalog(), &rows, &Account::default());
    assert!(report.helminth.is_none(), "unknown, not empty");

    let account = Account {
        helminth_subsumed: Some(vec![]),
        ..Account::default()
    };
    let helminth = progression(&catalog(), &rows, &account)
        .helminth
        .expect("known");
    let names = |list: &[progression::FrameRef]| {
        list.iter()
            .map(|frame| frame.name.clone())
            .collect::<Vec<_>>()
    };
    // Primes cannot be subsumed, Necramechs are not Warframes.
    assert_eq!(helminth.subsumable, 2); // Ember and Rhino
    assert_eq!(names(&helminth.feed_next), ["Ember"]);
    assert_eq!(names(&helminth.keep), ["Ember", "Rhino"]);

    let account = Account {
        helminth_subsumed: Some(vec![EMBER.to_owned()]),
        ..Account::default()
    };
    let helminth = progression(&catalog(), &rows, &account)
        .helminth
        .expect("known");
    assert_eq!(names(&helminth.subsumed), ["Ember"]);
    assert!(helminth.feed_next.is_empty());
    assert_eq!(names(&helminth.keep), ["Rhino"]);
}

#[test]
fn lich_weapons_show_element_and_bonus() {
    let rows = [row(KUVA_KOHM, 2, false)];
    let report = progression(&catalog(), &rows, &Account::default());
    let kohm = report
        .nemesis_weapons
        .iter()
        .find(|line| line.path == KUVA_KOHM)
        .expect("listed");
    assert_eq!(kohm.state, GearState::Leveling);
    assert_eq!((kohm.element, kohm.bonus_pct), (None, None));

    let account = Account {
        nemesis_weapons: Some(vec![
            NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: Some("InnateToxinDamage".to_owned()),
                value: Some(0),
            },
            NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: Some("InnateHeatDamage".to_owned()),
                value: Some(0x3FFF_FFFF),
            },
            // A partial record: no roll, so it can't be the best copy.
            NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: Some("InnateRadDamage".to_owned()),
                value: None,
            },
        ]),
        ..Account::default()
    };
    let report = progression(&catalog(), &rows, &account);
    let kohm = report
        .nemesis_weapons
        .iter()
        .find(|line| line.path == KUVA_KOHM)
        .expect("listed");
    // The best copy: 25% + full roll × 35%.
    assert_eq!(kohm.element, Some(Element::Heat));
    assert_eq!(kohm.bonus_pct, Some(60.0));
    assert_eq!(kohm.family, progression::Family::Kuva);

    let account = Account {
        nemesis_weapons: Some(vec![NemesisWeapon {
            path: KUVA_KOHM.to_owned(),
            element: Some("InnateRadDamage".to_owned()),
            value: None,
        }]),
        ..Account::default()
    };
    let partial = progression(&catalog(), &rows, &account);
    let kohm = partial
        .nemesis_weapons
        .iter()
        .find(|line| line.path == KUVA_KOHM)
        .expect("listed");
    assert_eq!(
        (kohm.element, kohm.bonus_pct),
        (Some(Element::Radiation), None)
    );

    // Two copies, each partial: the better roll wins whole, without the other's element.
    let account = Account {
        nemesis_weapons: Some(vec![
            NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: Some("InnateHeatDamage".to_owned()),
                value: Some(0),
            },
            NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: None,
                value: Some(0x3FFF_FFFF),
            },
        ]),
        ..Account::default()
    };
    let mixed = progression(&catalog(), &rows, &account);
    let kohm = mixed
        .nemesis_weapons
        .iter()
        .find(|line| line.path == KUVA_KOHM)
        .expect("listed");
    assert_eq!((kohm.element, kohm.bonus_pct), (None, Some(60.0)));

    // Progenitor elements come from the bundled table: Ember is a Heat progenitor.
    let heat = report
        .progenitors
        .iter()
        .find(|line| line.element == Element::Heat)
        .expect("heat group");
    assert!(heat.frames.iter().any(|frame| frame.name == "Ember"));
}

#[test]
fn archon_shards_count_held_and_installed() {
    let rows = [row(CRIMSON, 2, false), row(CRIMSON_TAU, 1, false)];
    let report = progression(&catalog(), &rows, &Account::default());
    let crimson = report
        .archon_shards
        .iter()
        .find(|line| line.path == CRIMSON)
        .expect("listed");
    assert_eq!(
        (crimson.held, crimson.installed, crimson.tauforged),
        (2, None, false)
    );
    assert!(
        report
            .archon_shards
            .iter()
            .all(|line| line.name != "Archon Shard")
    );

    let account = Account {
        installed_shards: Some(vec![
            InstalledShard {
                suit: EMBER.to_owned(),
                color: Some("ACC_RED".to_owned()),
                upgrade: None,
            },
            InstalledShard {
                suit: EMBER.to_owned(),
                color: Some("ACC_RED_MYTHIC".to_owned()),
                upgrade: None,
            },
            InstalledShard {
                suit: RHINO.to_owned(),
                color: Some("ACC_RED".to_owned()),
                upgrade: None,
            },
            InstalledShard {
                suit: RHINO.to_owned(),
                color: None,
                upgrade: None,
            },
        ]),
        ..Account::default()
    };
    let report = progression(&catalog(), &rows, &account);
    assert_eq!(report.archon_shards_unknown_colour, Some(1));
    let installed: BTreeMap<&str, Option<u32>> = report
        .archon_shards
        .iter()
        .map(|line| (line.path.as_str(), line.installed))
        .collect();
    assert_eq!(installed[CRIMSON], Some(2));
    assert_eq!(installed[CRIMSON_TAU], Some(1));
    assert_eq!(installed[AZURE], Some(0));
    let unknown = progression(&catalog(), &rows, &Account::default());
    assert_eq!(unknown.archon_shards_unknown_colour, None);
}

#[test]
fn incarnon_genesis_held_installed_and_evolved() {
    let rows = [
        row(BRATON_GENESIS, 1, false),
        row(BRATON_PRIME, 1, true),
        row(LACERA, 1, false),
    ];
    let report = progression(&catalog(), &rows, &Account::default());
    let braton = report
        .incarnon
        .iter()
        .find(|line| line.path == BRATON_GENESIS)
        .expect("listed");
    assert_eq!(
        (
            braton.base.as_str(),
            braton.weapon.as_str(),
            braton.genesis_held,
            braton.installed,
            braton.evolution
        ),
        (BRATON, "Braton", 1, None, Evolution::Unknown)
    );

    let account = Account {
        incarnon_installed: Some(BTreeMap::from([
            (BRATON_PRIME.to_owned(), Some(true)),
            // Dual Cestra takes no Cestra Genesis.
            (DUAL_CESTRA.to_owned(), Some(true)),
            // A held Lato whose features weren't readable.
            (LATO.to_owned(), None),
        ])),
        // Evolution is keyed by the base weapon, not the variant holding the Genesis.
        incarnon_evolution: Some(BTreeMap::from([
            (BRATON.to_owned(), Some(3)),
            (LACERA.to_owned(), Some(5)),
            (CESTRA.to_owned(), None),
        ])),
        ..Account::default()
    };
    let report = progression(&catalog(), &rows, &account);
    let line = |path: &str| {
        report
            .incarnon
            .iter()
            .find(|line| line.path == path)
            .unwrap_or_else(|| panic!("{path} listed"))
    };
    let summary = |path: &str| (line(path).installed, line(path).evolution);
    assert_eq!(
        summary(BRATON_GENESIS),
        (Some(true), Evolution::Evolved { rank: Some(3) })
    );
    // Lato: installed unknown, and known not evolved.
    assert_eq!(summary(LATO_GENESIS), (None, Evolution::None));
    assert_eq!(line(LATO_GENESIS).base, LATO);
    // Cestra: not installed, and evolved with no rank recorded.
    assert_eq!(
        summary(CESTRA_GENESIS),
        (Some(false), Evolution::Evolved { rank: None })
    );
    // A built-in Incarnon weapon appears through its evolution.
    assert_eq!(
        (line(LACERA).weapon.as_str(), line(LACERA).evolution),
        ("Lacera", Evolution::Evolved { rank: Some(5) })
    );
}

#[test]
fn quests_are_listed_from_the_catalog() {
    let report = progression(&catalog(), &[], &Account::default());
    let names: Vec<_> = report.quests.iter().map(|q| q.name.as_str()).collect();
    assert_eq!(names, ["The Archwing", "Vor's Prize"]); // no Clan Key
    assert!(report.quests.iter().all(|q| q.done.is_none()));

    let account = Account {
        quests: Some(BTreeMap::from([
            (VORS_PRIZE.to_owned(), Some(true)),
            (ARCHWING_QUEST.to_owned(), None),
        ])),
        ..Account::default()
    };
    let report = progression(&catalog(), &[], &account);
    let done: Vec<_> = report
        .quests
        .iter()
        .map(|q| (q.name.as_str(), q.done))
        .collect();
    assert_eq!(done, [("The Archwing", None), ("Vor's Prize", Some(true))]);
}

/// The planner file is F11's only input: a stored sync reads back into the same report, with
/// rank-variant rows folded and a Helminth record that doesn't list its subsumed frames kept
/// unknown rather than empty.
#[test]
fn a_stored_sync_feeds_the_report() {
    use planner_state::{
        AccountRecord, Helminth, SnapshotId, SnapshotInfo, SnapshotRow, SyncId, SyncView,
    };
    use warframe_domain::Category;

    let held = |name: &str, quantity, mastered| SnapshotRow {
        name: name.to_owned(),
        category: Category::Frame,
        quantity,
        mastered,
        rank: None,
        max_rank: None,
        equipped: None,
        pending: None,
    };
    let mut view = SyncView {
        info: SnapshotInfo {
            id: SnapshotId::from_raw(1),
            sync_id: SyncId::new("sync-1").unwrap(),
            audit_rowid: None,
            observed_at: 0,
            game_build: "test".to_owned(),
            source: "test".to_owned(),
            item_count: 3,
        },
        account: AccountRecord {
            mastery_rank: Some(3),
            helminth: Some(Helminth {
                subsumed: None,
                resources: None,
                xp: Some(10),
            }),
            nemesis_weapons: Some(vec![planner_state::NemesisWeapon {
                path: KUVA_KOHM.to_owned(),
                element: Some("InnateHeatDamage".to_owned()),
                value: Some(0x3FFF_FFFF),
            }]),
            ..AccountRecord::default()
        },
        rows: BTreeMap::from([
            (format!("{EMBER}#0"), held("Ember", 1, false)),
            (format!("{EMBER}#30"), held("Ember", 1, true)),
            (RHINO.to_owned(), held("Rhino", 1, false)),
        ]),
    };

    let report = progression::from_sync(&catalog(), &view);
    assert_eq!(report.rank.rank, Some(3));
    assert_eq!(gear(&report, EMBER).state, GearState::Mastered);
    assert_eq!(gear(&report, RHINO).state, GearState::Leveling);
    assert!(
        report.helminth.is_none(),
        "subsumed frames unknown, not none"
    );
    let kohm = report
        .nemesis_weapons
        .iter()
        .find(|line| line.path == KUVA_KOHM)
        .expect("the Kohm's roll is listed");
    assert_eq!(kohm.element, Some(Element::Heat));

    view.account.helminth = Some(Helminth {
        subsumed: Some(vec![RHINO.to_owned()]),
        resources: None,
        xp: None,
    });
    let helminth = progression::from_sync(&catalog(), &view)
        .helminth
        .expect("subsumed frames known");
    assert_eq!(
        helminth
            .subsumed
            .iter()
            .map(|frame| frame.name.as_str())
            .collect::<Vec<_>>(),
        ["Rhino"]
    );
}
