//! Shared fixtures: a hand-written warframestat-shaped worldstate (ported from Dominik's
//! `test_worldstate.py`), a tiny catalog and a goal's needs. Nothing touches the network.
#![allow(dead_code)]

use std::collections::HashMap;

use now_feed::{
    Activity, ActivityDrop, Catalog, Freshness, ItemRef, Need, Needs, RelicDrop, RelicInfo,
    RelicValue,
};
use serde_json::{Value, json};

/// Sunday 2026-12-06 23:33:20 UTC; the weekly reset is 1_796_601_600.
pub const NOW: i64 = 1_796_600_000;
pub const R: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/";
pub const P: &str = "/Lotus/Types/Game/Projections/";
pub const WF: &str = "/Lotus/Types/Recipes/WarframeRecipes/";

/// Unix seconds to warframestat's ISO form. A test helper, checked by its own test below against
/// the crate's parser and by `date` values in the crate's unit tests.
pub fn iso(t: i64) -> String {
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

pub fn part(path: &str, name: &str, item: (&str, &str), weight: f64) -> Need {
    Need {
        path: path.to_owned(),
        name: name.to_owned(),
        item: Some(ItemRef {
            path: item.0.to_owned(),
            name: item.1.to_owned(),
        }),
        weight,
        resource: false,
        activities: Vec::new(),
    }
}

pub fn whole(path: &str, name: &str, weight: f64) -> Need {
    Need {
        path: path.to_owned(),
        name: name.to_owned(),
        item: None,
        weight,
        resource: false,
        activities: Vec::new(),
    }
}

/// A build resource the goal is short of.
pub fn resource(path: &str, name: &str, weight: f64) -> Need {
    Need {
        resource: true,
        ..whole(path, name, weight)
    }
}

pub const TVW: (&str, &str) = (
    "/Lotus/Weapons/Grineer/Pistols/WraithTwinVipers/WraithTwinVipers",
    "Twin Vipers Wraith",
);
pub const EPITAPH: (&str, &str) = (
    "/Lotus/Weapons/Tenno/Pistols/PrimeEpitaph/PrimeEpitaphSidearmWeapon",
    "Epitaph Prime",
);
pub const SEVAGOTH: (&str, &str) = ("/Lotus/Powersuits/Wraith/SevagothPrime", "Sevagoth Prime");
pub const EXCALIBUR: (&str, &str) = ("/Lotus/Powersuits/Excalibur/Excalibur", "Excalibur");
pub const GARA: (&str, &str) = ("/Lotus/Powersuits/Glass/Gara", "Gara");
pub const NAUTILUS: &str =
    "/Lotus/Types/Sentinels/SentinelPowersuits/NautilusPrimeSentinelPowerSuit";
pub const PRISMA: &str = "/Lotus/Weapons/Tenno/Rifle/Prisma";
pub const DARVO: &str = "/Lotus/Weapons/Tenno/Rifle/Darvo";
pub const TOXOCYST_GENESIS: &str = "/Lotus/Upgrades/CosmeticEnhancers/Evolver/DualToxocystIncarnon";
pub const EXILUS_BP: &str = "/Lotus/Types/Recipes/Components/WeaponUtilityUnlockerBlueprint";
pub const UMBRA_FORMA_BP: &str = "/Lotus/Types/Recipes/Components/UmbraFormaBlueprint";
pub const INTENSIFY: &str = "/Lotus/Upgrades/Mods/Warframe/AvatarAbilityStrengthMod";
pub const INTENSIFY_BEGINNER: &str =
    "/Lotus/Upgrades/Mods/Warframe/Beginner/AvatarAbilityStrengthModBeginner";
pub const INTENSIFY_EXPERT: &str =
    "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarAbilityStrengthModExpert";
pub const TRINITY: &str = "/Lotus/Powersuits/Priest/Priest";
pub const TRINITY_DUPLICATE: &str = "/Lotus/Powersuits/Priest/TrinityDuplicate";
pub const FORMA_BP: &str = "/Lotus/Types/Recipes/Components/FormaBlueprint";

/// Every need below has weight 1 except the Epitaph receiver (100), so a value ranking and
/// Python's count ranking disagree on the Varzia relics.
pub fn need_list() -> Vec<Need> {
    let mut exilus = whole(EXILUS_BP, "Exilus Weapon Adapter Blueprint", 1.0);
    exilus.activities = vec![
        ActivityDrop {
            activity: Activity::Sortie,
            chance: Some(4.0),
        },
        ActivityDrop {
            activity: Activity::ArchonHunt,
            chance: None,
        },
        ActivityDrop {
            activity: Activity::Arbitration,
            chance: Some(1.5),
        },
    ];
    vec![
        // the feed says 'Barrel', the catalog 'Barrels': only the path links them
        part(
            &format!("{R}TwinVipersWraithBarrel"),
            "Twin Vipers Wraith Barrels",
            TVW,
            1.0,
        ),
        part(
            &format!("{R}TwinVipersWraithLink"),
            "Twin Vipers Wraith Link",
            TVW,
            1.0,
        ),
        part(
            &format!("{R}TwinVipersWraithReceiver"),
            "Twin Vipers Wraith Receivers",
            TVW,
            1.0,
        ),
        part(
            &format!("{R}DeraVandalReceiver"),
            "Dera Vandal Receiver",
            ("/Lotus/Weapons/ClanTech/Energy/DeraVandal", "Dera Vandal"),
            1.0,
        ),
        part(
            &format!("{R}EpitaphPrimeBarrel"),
            "Epitaph Prime Barrel",
            EPITAPH,
            1.0,
        ),
        part(
            &format!("{R}EpitaphPrimeReceiver"),
            "Epitaph Prime Receiver",
            EPITAPH,
            100.0,
        ),
        part(
            &format!("{WF}SevagothPrimeChassisBlueprint"),
            "Sevagoth Prime Chassis",
            SEVAGOTH,
            1.0,
        ),
        part(
            &format!("{WF}ExcaliburChassisBlueprint"),
            "Excalibur Chassis Blueprint",
            EXCALIBUR,
            1.0,
        ),
        part(
            &format!("{WF}GaraChassisBlueprint"),
            "Gara Chassis Blueprint",
            GARA,
            1.0,
        ),
        whole(NAUTILUS, "Nautilus Prime", 1.0),
        whole(PRISMA, "Prisma Rifle", 1.0),
        whole(DARVO, "Darvo Rifle", 1.0),
        whole(TOXOCYST_GENESIS, "Dual Toxocyst Incarnon Genesis", 1.0),
        whole(UMBRA_FORMA_BP, "Umbra Forma Blueprint", 1.0),
        exilus,
    ]
}

pub fn needs() -> Needs {
    Needs::new(need_list())
}

pub struct FakeCatalog {
    pub names: HashMap<String, Vec<String>>,
    pub relics: HashMap<String, RelicInfo>,
}

impl Catalog for FakeCatalog {
    fn paths_named(&self, name: &str) -> Vec<String> {
        self.names.get(name).cloned().unwrap_or_default()
    }
    fn relic(&self, intact_path: &str) -> Option<RelicInfo> {
        self.relics.get(intact_path).cloned()
    }
}

fn relic(name: &str, rewards: &[(String, f64)]) -> RelicInfo {
    RelicInfo {
        name: name.to_owned(),
        rewards: rewards
            .iter()
            .map(|(path, chance)| RelicDrop {
                path: path.clone(),
                chance: *chance,
            })
            .collect(),
    }
}

pub fn catalog() -> FakeCatalog {
    let names = [
        ("Excalibur", vec![EXCALIBUR.0.to_owned()]),
        ("Sevagoth Prime", vec![SEVAGOTH.0.to_owned()]),
        ("Ember", vec!["/Lotus/Powersuits/Fire/Ember".to_owned()]),
        (
            "Gara Chassis Blueprint",
            vec![format!("{WF}GaraChassisBlueprint")],
        ),
        (
            "Dual Toxocyst Incarnon Genesis",
            vec![TOXOCYST_GENESIS.to_owned()],
        ),
        (
            "Torid Incarnon Genesis",
            vec!["/Lotus/Upgrades/CosmeticEnhancers/Evolver/ToridIncarnon".to_owned()],
        ),
        ("Umbra Forma Blueprint", vec![UMBRA_FORMA_BP.to_owned()]),
        (
            "Plastids",
            vec!["/Lotus/Types/Items/MiscItems/Plastids".to_owned()],
        ),
        // One display name, three items: the catalog's normal, Beginner and Expert variants.
        (
            "Intensify",
            vec![
                INTENSIFY.to_owned(),
                INTENSIFY_BEGINNER.to_owned(),
                INTENSIFY_EXPERT.to_owned(),
            ],
        ),
        (
            "Trinity",
            vec![TRINITY.to_owned(), TRINITY_DUPLICATE.to_owned()],
        ),
    ]
    .into_iter()
    .map(|(name, paths)| (name.to_owned(), paths))
    .collect();
    let forma = (FORMA_BP.to_owned(), 25.33);
    let relics = [
        (
            format!("{P}T1VoidProjectionTestVaultABronze"),
            relic(
                "Lith S20",
                &[
                    (format!("{WF}SevagothPrimeChassisBlueprint"), 2.0),
                    (format!("{R}EpitaphPrimeBarrel"), 11.0),
                    forma.clone(),
                ],
            ),
        ),
        (
            format!("{P}T2VoidProjectionTestVaultABronze"),
            relic(
                "Meso E8",
                &[(format!("{R}EpitaphPrimeReceiver"), 2.0), forma.clone()],
            ),
        ),
        (
            format!("{P}T3VoidProjectionTestVaultABronze"),
            relic("Neo Z9", &[forma]),
        ),
    ]
    .into_iter()
    .collect();
    FakeCatalog { names, relics }
}

pub fn relic_values() -> Vec<RelicValue> {
    [
        ("Axi C5", 0.64, "TwinVipersWraithLink"),
        ("Meso G5", 0.75, "EpitaphPrimeBarrel"),
        ("Neo N2", 0.27, "DeraVandalReceiver"),
    ]
    .into_iter()
    .map(|(name, chance, part)| RelicValue {
        name: name.to_owned(),
        refinement: "Intact".to_owned(),
        chance,
        value: chance,
        parts: vec![format!("{R}{part}")],
    })
    .collect()
}

pub fn fresh() -> Freshness {
    Freshness {
        fetched_at: Some(NOW - 30),
        data_at: Some(NOW - 60),
        offline: false,
    }
}

pub fn fissure(tier: &str, mission: &str, node: &str, left: i64) -> Value {
    json!({"node": node, "missionType": mission, "tier": tier, "isStorm": false, "isHard": false,
           "activation": iso(NOW - 600), "expiry": iso(NOW + left)})
}

/// Python's `world()`, plus a sortie, an arbitration, bounties and Circuit Incarnons.
pub fn world() -> Value {
    json!({
        "timestamp": iso(NOW - 60),
        "invasions": [
            {"id": "INVASION_ID_1", "node": "Tamu (Kuva Fortress)", "completed": false, "completion": 40.0,
             "rewardTypes": ["wraith", "other"],
             "attacker": {"faction": "Corpus", "reward": {"countedItems": [
                 {"uniqueName": "/Lotus/Types/Items/Research/EnergyComponent", "type": "Fieldron", "count": 3}]}},
             "defender": {"faction": "Grineer", "reward": {"countedItems": [
                 {"uniqueName": format!("{R}TwinVipersWraithBarrel"), "type": "Twin Vipers Wraith Barrel", "count": 1}]}}},
            {"id": "INVASION_ID_2", "node": "War (Mars)", "completed": false, "completion": 10.0,
             "rewardTypes": ["vandal"],
             "attacker": {"faction": "Infested"},
             "defender": {"faction": "Corpus", "reward": {"countedItems": [
                 {"uniqueName": format!("{R}DeraVandalReceiver"), "type": "Dera Vandal Receiver", "count": 1}]}}},
            {"id": "INVASION_ID_3", "node": "Done (Sedna)", "completed": true, "completion": 100.05,
             "rewardTypes": ["wraith"],
             "defender": {"faction": "Grineer", "reward": {"countedItems": [
                 {"uniqueName": format!("{R}TwinVipersWraithLink"), "type": "Twin Vipers Wraith Link"}]}}},
            {"id": "INVASION_ID_4", "node": "Over (Sedna)", "completed": false, "completion": 100.0,
             "rewardTypes": ["wraith"],
             "defender": {"faction": "Grineer", "reward": {"countedItems": [
                 {"uniqueName": format!("{R}TwinVipersWraithReceiver"), "type": "Twin Vipers Wraith Receiver"}]}}}
        ],
        "vaultTrader": {
            "activation": iso(NOW - 86_400), "expiry": iso(NOW + 30 * 86_400),
            "location": "Maroo's Bazaar (Mars)", "inventory": [
                {"uniqueName": "/Lotus/StoreItems/Weapons/Tenno/Pistols/PrimeEpitaph/PrimeEpitaphSidearmWeapon",
                 "item": "Prime Epitaph Sidearm Weapon", "ducats": 2, "credits": null},
                {"uniqueName": "/Lotus/StoreItems/Types/Sentinels/SentinelPowersuits/NautilusPrimeSentinelPowerSuit",
                 "item": "Nautilus Prime Sentinel Power Suit", "ducats": 2, "credits": null},
                {"uniqueName": "/Lotus/Types/StoreItems/Packages/MegaPrimeVault/MPVSevagothPrimeSinglePack",
                 "item": "M P V Sevagoth Prime Single Pack", "ducats": 6, "credits": null},
                {"uniqueName": "/Lotus/StoreItems/Types/Game/Projections/T3VoidProjectionTestVaultABronze",
                 "item": "T3 Void Projection Test Vault A Bronze", "ducats": null, "credits": 1},
                {"uniqueName": "/Lotus/StoreItems/Types/Game/Projections/T2VoidProjectionTestVaultABronze",
                 "item": "T2 Void Projection Test Vault A Bronze", "ducats": null, "credits": 1},
                {"uniqueName": "/Lotus/StoreItems/Types/Game/Projections/T1VoidProjectionTestVaultABronze",
                 "item": "T1 Void Projection Test Vault A Bronze", "ducats": null, "credits": 1}
            ]},
        "voidTrader": {"activation": iso(NOW - 3600), "expiry": iso(NOW + 86_400),
                       "character": "Baro Ki'Teer", "location": "Larunda Relay (Mercury)", "inventory": [
                           {"uniqueName": "/Lotus/StoreItems/Weapons/Tenno/Rifle/Prisma",
                            "item": "Some Store Name", "ducats": 500, "credits": 100_000},
                           {"uniqueName": "/Lotus/StoreItems/Upgrades/Mods/Rifle/PrimedChamber",
                            "item": "Primed Chamber", "ducats": 300, "credits": 50_000}]},
        "dailyDeals": [{"uniqueName": "/Lotus/StoreItems/Weapons/Tenno/Rifle/Darvo", "item": "Darvo Rifle",
                        "expiry": iso(NOW + 7200), "salePrice": 70, "discount": 30, "total": 100, "sold": 3}],
        "duviriCycle": {"expiry": iso(NOW + 1200), "choices": [
            {"category": "normal", "choices": ["Sevagoth Prime", "Excalibur", "Ember"]},
            {"category": "hard", "choices": ["Torid", "DualToxocyst"]}]},
        "steelPath": {"activation": iso(NOW - 6 * 86_400), "expiry": iso(NOW + 3600),
                      "currentReward": {"name": "Umbra Forma Blueprint", "cost": 150},
                      "rotation": [{"name": "Umbra Forma Blueprint", "cost": 150}, {"name": "3x Forma", "cost": 75}]},
        "archonHunt": {"id": "ARCHON_ID", "expiry": iso(NOW + 3600), "boss": "Archon Amar",
                       "missions": [{"node": "Ara (Mars)", "type": "Extermination"}, {"node": "Hellas (Mars)", "type": "Defense"}]},
        "sortie": {"id": "SORTIE_ID", "expiry": iso(NOW + 5 * 3600), "boss": "Raptor",
                   "variants": [{"node": "Paimon (Europa)", "missionType": "Rescue", "modifier": "Slash"}]},
        "arbitration": {"node": "Casta (Ceres)", "type": "Defense", "enemy": "Grineer",
                        "activation": iso(NOW - 600), "expiry": iso(NOW + 3000), "expired": false},
        "nightwave": {"season": 18, "expiry": iso(NOW + 86_400), "activeChallenges": []},
        "syndicateMissions": [
            {"syndicate": "Ostrons", "expiry": iso(NOW + 4000), "jobs": [
                {"type": "Sabotage the Enemy Supply Lines", "expiry": iso(NOW + 4000), "enemyLevels": [5, 15],
                 "rewardPoolDrops": [
                     {"item": "Plastids", "chance": 20, "count": 200},
                     {"item": "Gara Chassis Blueprint", "rarity": "Rare", "chance": 7.52},
                     {"item": "Gara Chassis Blueprint", "rarity": "Uncommon", "chance": 30.56}]},
                {"type": "Old Job", "expiry": iso(NOW - 10), "enemyLevels": [10, 30],
                 "rewardPoolDrops": [{"item": "Gara Chassis Blueprint", "chance": 90.0}]}]}
        ],
        "fissures": []
    })
}
