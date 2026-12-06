//! F11's progression sections are fork-only: outside the account allowlist proposed upstream
//! (review note 5).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use warframe_acquisition::InventoryJsonDecoder;
use warframe_domain::{AccountProgress, InstalledShard, NemesisWeapon};

const FRAME: &str = "/Lotus/Powersuits/Excalibur/Excalibur";
const KUVA: &str = "/Lotus/Weapons/Grineer/KuvaLich/LongGuns/Karak/KuvaKarak";
const BRATON: &str = "/Lotus/Weapons/Tenno/Rifle/Braton";
const LATO: &str = "/Lotus/Weapons/Tenno/Pistol/Lato";
const INNATE: &str = "/Lotus/Weapons/Grineer/KuvaLich/Upgrades/InnateDamageRandomMod";
const QUEST: &str = "/Lotus/Types/Keys/NewWarQuest/NewWarQuestKeyChain";
const DRAGON: &str = "/Lotus/Types/Keys/DragonQuest/DragonQuestKeyChain";
const STRENGTH: &str =
    "/Lotus/Upgrades/Invigorations/ArchonCrystalUpgrades/ArchonCrystalUpgradeWarframeStrength";

fn decode(mut payload: Value) -> AccountProgress {
    payload["LastInventorySync"] = json!(1);
    if payload.get("Suits").is_none() {
        payload["Suits"] = json!([{"ItemType": FRAME}]);
    }
    let (_, _, account) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .expect("the item decoder accepts the response");
    account
}

fn innate(tag: &str, value: i64) -> String {
    json!({"compat": KUVA, "buffs": [{"Tag": tag, "Value": value}]}).to_string()
}

fn nemesis(path: &str, element: Option<&str>, value: Option<u32>) -> NemesisWeapon {
    NemesisWeapon {
        path: path.to_owned(),
        element: element.map(str::to_owned),
        value,
    }
}

#[test]
fn every_progression_section_is_read() {
    let account = decode(json!({
        "QuestKeys": [
            {"ItemType": QUEST, "Completed": true, "Progress": [{"c": 1, "i": true}]},
            {"ItemType": DRAGON}
        ],
        "EvolutionProgress": [
            {"ItemType": "/Lotus/Weapons/Tenno/Pistols/LatoIncarnon", "Rank": 5, "Progress": 12}
        ],
        "LongGuns": [
            {"ItemType": KUVA, "ItemName": "TestTenno's gun", "UpgradeType": INNATE,
             "UpgradeFingerprint": innate("InnateHeatDamage", 536870911), "Features": 512},
            {"ItemType": BRATON, "Features": 1}
        ],
        "Pistols": [{"ItemType": LATO}],
        "Suits": [
            {"ItemType": FRAME, "ItemId": {"$oid": "aaaaaaaaaaaaaaaaaaaa0001"}, "ArchonCrystalUpgrades": [
                {"UpgradeType": STRENGTH, "Color": "ACC_RED"},
                {},
                {"Color": "ACC_BLUE"}
            ]}
        ]
    }));
    assert_eq!(
        account.quests,
        Some(BTreeMap::from([
            (QUEST.to_owned(), Some(true)),
            (DRAGON.to_owned(), Some(false)),
        ]))
    );
    assert_eq!(
        account.incarnon_evolution,
        Some(BTreeMap::from([(
            "/Lotus/Weapons/Tenno/Pistols/LatoIncarnon".to_owned(),
            Some(5)
        )]))
    );
    // Every held weapon has an entry, so "not installed" is a reading, never a gap.
    assert_eq!(
        account.incarnon_installed,
        Some(BTreeMap::from([
            (KUVA.to_owned(), Some(true)),
            (BRATON.to_owned(), Some(false)),
            (LATO.to_owned(), Some(false)),
        ]))
    );
    assert_eq!(
        account.nemesis_weapons,
        Some(vec![nemesis(
            KUVA,
            Some("InnateHeatDamage"),
            Some(536_870_911)
        )])
    );
    assert_eq!(
        account.installed_shards,
        Some(vec![
            InstalledShard {
                suit: FRAME.to_owned(),
                color: Some("ACC_RED".to_owned()),
                upgrade: Some(STRENGTH.to_owned()),
            },
            InstalledShard {
                suit: FRAME.to_owned(),
                color: Some("ACC_BLUE".to_owned()),
                upgrade: None,
            },
        ])
    );
    // Player-entered names, instance ids and raw fingerprints never leave the response.
    let wire = serde_json::to_string(&account).unwrap();
    for leaked in ["TestTenno", "aaaaaaaaaaaaaaaaaaaa", "compat", "\"c\""] {
        assert!(!wire.contains(leaked), "{leaked} in {wire}");
    }
}

/// Quests and Incarnon evolution are their own sections: absent, null or another shape is
/// unknown, and only a well-formed empty one is known-empty.
#[test]
fn a_progression_section_is_unknown_unless_it_reads() {
    for value in [None, Some(Value::Null), Some(json!("drift"))] {
        let mut payload = json!({});
        if let Some(value) = value {
            payload["QuestKeys"] = value.clone();
            payload["EvolutionProgress"] = value;
        }
        let account = decode(payload);
        assert_eq!(account.quests, None);
        assert_eq!(account.incarnon_evolution, None);
    }
    let empty = decode(json!({"QuestKeys": [], "EvolutionProgress": []}));
    assert_eq!(empty.quests, Some(BTreeMap::new()));
    assert_eq!(empty.incarnon_evolution, Some(BTreeMap::new()));
    // Gear sections are holdings: absent is none owned, as the item rows read it.
    let none = decode(json!({}));
    assert_eq!(none.nemesis_weapons, Some(Vec::new()));
    assert_eq!(none.incarnon_installed, Some(BTreeMap::new()));
    assert_eq!(none.installed_shards, Some(Vec::new()));
}

/// A gear section that is null, not a list, or holds a row that is not an object cannot vouch
/// for the facts read from it; a well-formed empty one is known-empty.
#[test]
fn an_unreadable_gear_section_makes_its_facts_unknown() {
    for broken in [
        Value::Null,
        json!("drift"),
        json!({"0": {"ItemType": BRATON}}),
        json!([{"ItemType": BRATON}, "x"]),
        json!([7]),
    ] {
        let weapons = decode(json!({"LongGuns": broken.clone()}));
        assert_eq!(weapons.nemesis_weapons, None, "LongGuns {broken}");
        assert_eq!(weapons.incarnon_installed, None, "LongGuns {broken}");
        assert_eq!(weapons.installed_shards, Some(Vec::new()));

        let archguns = decode(json!({"SpaceGuns": broken.clone()}));
        assert_eq!(archguns.nemesis_weapons, None, "SpaceGuns {broken}");
        assert_eq!(archguns.incarnon_installed, Some(BTreeMap::new()));

        let suits = decode(json!({"Suits": broken.clone(), "Pistols": [{"ItemType": LATO}]}));
        assert_eq!(suits.installed_shards, None, "Suits {broken}");
        assert_eq!(suits.nemesis_weapons, Some(Vec::new()));
    }
    let empty = decode(json!({
        "Suits": [], "LongGuns": [], "Melee": [], "SpaceGuns": [],
        "Pistols": [{"ItemType": LATO}]
    }));
    assert_eq!(empty.nemesis_weapons, Some(Vec::new()));
    assert_eq!(
        empty.incarnon_installed,
        Some(BTreeMap::from([(LATO.to_owned(), Some(false))]))
    );
    assert_eq!(empty.installed_shards, Some(Vec::new()));
}

/// An unreadable value stays on its row as unknown, so the row is never mistaken for one that
/// is absent, not completed or not installed.
#[test]
fn an_unreadable_value_is_unknown_on_its_own_row() {
    let quests = decode(json!({"QuestKeys": [
        {"ItemType": QUEST, "Completed": "yes"},
        {"ItemType": DRAGON, "Completed": false}
    ]}))
    .quests;
    assert_eq!(
        quests,
        Some(BTreeMap::from([
            (QUEST.to_owned(), None),
            (DRAGON.to_owned(), Some(false)),
        ]))
    );

    let evolution = decode(json!({"EvolutionProgress": [
        {"ItemType": BRATON, "Rank": 1},
        {"ItemType": KUVA, "Rank": -1},
        {"ItemType": LATO}
    ]}))
    .incarnon_evolution;
    assert_eq!(
        evolution,
        Some(BTreeMap::from([
            (BRATON.to_owned(), Some(1)),
            (KUVA.to_owned(), None),
            (LATO.to_owned(), None),
        ]))
    );

    let installed = |features: Value| {
        decode(json!({"Melee": [{"ItemType": BRATON, "Features": features}]}))
            .incarnon_installed
            .unwrap()[BRATON]
    };
    assert_eq!(installed(json!("512")), None);
    assert_eq!(installed(json!(-1)), None);
    assert_eq!(installed(json!(0)), Some(false));
    assert_eq!(installed(json!(513)), Some(true));

    let progenitor = |fingerprint: Value| {
        decode(json!({"LongGuns": [{"ItemType": KUVA, "UpgradeType": INNATE, "UpgradeFingerprint": fingerprint}]}))
            .nemesis_weapons
            .unwrap()
    };
    assert_eq!(
        progenitor(json!("{not json")),
        vec![nemesis(KUVA, None, None)]
    );
    assert_eq!(progenitor(Value::Null), vec![nemesis(KUVA, None, None)]);
    assert_eq!(
        progenitor(json!(json!({"buffs": []}).to_string())),
        vec![nemesis(KUVA, None, None)]
    );
    // An element the game does not define is never kept as text, however tag-like it looks.
    for tag in [
        "Innate Heat",
        "TestTenno",
        "aaaaaaaaaaaaaaaaaaaa0001",
        "InnateColdDamage",
    ] {
        let found = progenitor(json!(innate(tag, 1)));
        assert_eq!(found, vec![nemesis(KUVA, None, Some(1))]);
        let wire = serde_json::to_string(&found).unwrap();
        assert!(!wire.contains(tag), "{tag} in {wire}");
    }
    assert_eq!(
        progenitor(json!(innate("InnateHeatDamage", -1))),
        vec![nemesis(KUVA, Some("InnateHeatDamage"), None)]
    );

    let shards = |slot: Value| {
        decode(json!({"Suits": [{"ItemType": FRAME, "ArchonCrystalUpgrades": [slot]}]}))
            .installed_shards
    };
    let shard = |color: Option<&str>, upgrade: Option<&str>| {
        Some(vec![InstalledShard {
            suit: FRAME.to_owned(),
            color: color.map(str::to_owned),
            upgrade: upgrade.map(str::to_owned),
        }])
    };
    assert_eq!(
        shards(json!({"UpgradeType": STRENGTH})),
        shard(None, Some(STRENGTH))
    );
    for colour in [
        "TestTenno red",
        "TestTenno",
        "aaaaaaaaaaaaaaaaaaaa0001",
        "ACC_PINK",
    ] {
        let found = shards(json!({"Color": colour}));
        assert_eq!(found, shard(None, None));
        let wire = serde_json::to_string(&found).unwrap();
        assert!(!wire.contains(colour), "{colour} in {wire}");
    }
    assert_eq!(
        shards(json!({"Color": "ACC_PURPLE_MYTHIC"})),
        shard(Some("ACC_PURPLE_MYTHIC"), None)
    );
    assert_eq!(
        shards(json!({"Color": "ACC_RED", "UpgradeType": "not a path"})),
        shard(Some("ACC_RED"), None)
    );
    assert_eq!(shards(json!({})), Some(Vec::new()));
}

/// A row with no usable path cannot be keyed, and a repeated key is two answers for one quest;
/// either way the section cannot vouch for itself and is unknown.
#[test]
fn an_unkeyable_row_or_a_repeated_key_makes_its_section_unknown() {
    let quests = |broken: Value| decode(json!({"QuestKeys": [{"ItemType": QUEST}, broken]})).quests;
    assert_eq!(quests(json!({"ItemType": "not a path"})), None);
    assert_eq!(quests(json!({"Completed": true})), None);
    assert_eq!(quests(json!("x")), None);
    assert_eq!(quests(json!({"ItemType": QUEST, "Completed": true})), None);

    let evolution = |broken: Value| {
        decode(json!({"EvolutionProgress": [{"ItemType": BRATON, "Rank": 1}, broken]}))
            .incarnon_evolution
    };
    assert_eq!(evolution(json!({"Rank": 2})), None);
    assert_eq!(evolution(json!({"ItemType": BRATON, "Rank": 2})), None);

    assert_eq!(
        decode(json!({"Suits": [{"ItemType": FRAME, "ArchonCrystalUpgrades": ["ACC_RED"]}]}))
            .installed_shards,
        None
    );
}

/// Copies of one weapon share a path: installed if any copy is, unknown if any copy cannot say.
#[test]
fn copies_of_one_weapon_combine_their_incarnon_state() {
    let installed = |features: [Value; 2]| {
        decode(json!({"LongGuns": [
            {"ItemType": BRATON, "Features": features[0]},
            {"ItemType": BRATON, "Features": features[1]}
        ]}))
        .incarnon_installed
        .unwrap()[BRATON]
    };
    assert_eq!(installed([json!(0), json!(512)]), Some(true));
    assert_eq!(installed([json!("x"), json!(512)]), Some(true));
    assert_eq!(installed([json!(0), json!("x")]), None);
    assert_eq!(installed([json!(0), json!(0)]), Some(false));
}

/// Only the innate-damage upgrade is a progenitor bonus, one entry per copy.
#[test]
fn only_the_innate_upgrade_is_a_progenitor_bonus() {
    let account = decode(json!({
        "Pistols": [{"ItemType": BRATON, "UpgradeType": "/Lotus/Upgrades/Other", "UpgradeFingerprint": "{}"}],
        "SpaceGuns": [
            {"ItemType": KUVA, "UpgradeType": INNATE, "UpgradeFingerprint": innate("InnateFreezeDamage", 9)},
            {"ItemType": KUVA, "UpgradeType": INNATE, "UpgradeFingerprint": innate("InnateHeatDamage", 3)}
        ]
    }));
    assert_eq!(
        account.nemesis_weapons,
        Some(vec![
            nemesis(KUVA, Some("InnateFreezeDamage"), Some(9)),
            nemesis(KUVA, Some("InnateHeatDamage"), Some(3)),
        ])
    );
}
