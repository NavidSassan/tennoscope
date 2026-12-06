//! Rivens are fork-only: outside the account allowlist proposed upstream (review note 5).

use serde_json::{Value, json};
use warframe_acquisition::InventoryJsonDecoder;
use warframe_domain::{AccountProgress, Riven};

const FRAME: &str = "/Lotus/Powersuits/Excalibur/Excalibur";
const UNVEILED: &str = "/Lotus/Upgrades/Mods/Randomized/LotusRifleRandomModRare";
const VEILED: &str = "/Lotus/Upgrades/Mods/Randomized/RawRifleRandomMod";
const SERRATION: &str = "/Lotus/Upgrades/Mods/Rifle/WeaponDamageAmountMod";

fn decode(upgrades: Option<Value>) -> AccountProgress {
    let mut payload = json!({"LastInventorySync": 1, "Suits": [{"ItemType": FRAME}]});
    if let Some(upgrades) = upgrades {
        payload["Upgrades"] = upgrades;
    }
    let (_, _, account) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .expect("the item decoder accepts the response");
    account
}

/// An `Upgrades` row as the game writes it: the fingerprint is JSON inside a JSON string.
fn row(path: &str, id: &str, fingerprint: Value) -> Value {
    json!({
        "ItemType": path,
        "ItemId": {"$oid": id},
        "UpgradeFingerprint": fingerprint.to_string()
    })
}

fn unveiled() -> Value {
    json!({
        "compat": "/Lotus/Weapons/Tenno/Rifle/Soma",
        "lim": 0, "lvl": 8, "lvlReq": 12, "rerolls": 3, "pol": "AP_ATTACK",
        "buffs": [{"Tag": "WeaponCritChanceMod", "Value": 412345678}, {"Tag": "WeaponCritChanceMod", "Value": 7}],
        "curses": [{"Tag": "WeaponZoomFovMod", "Value": 9}]
    })
}

#[test]
fn rivens_keep_the_parsed_stats_and_nothing_else() {
    let account = decode(Some(json!([
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0001", unveiled()),
        row(
            VEILED,
            "aaaaaaaaaaaaaaaaaaaa0002",
            json!({"challenge": {"Type": "/Lotus/Types/Challenges/Riven/KillEnemies", "Progress": 3, "Required": 10}})
        ),
        row(SERRATION, "aaaaaaaaaaaaaaaaaaaa0003", json!({"lvl": 10})),
    ])));
    assert_eq!(
        account.rivens,
        Some(vec![
            Riven {
                path: UNVEILED.to_owned(),
                compat: Some("/Lotus/Weapons/Tenno/Rifle/Soma".to_owned()),
                level: Some(8),
                rerolls: Some(3),
                // In the order the game lists them, a repeated tag included.
                buffs: vec![
                    ("WeaponCritChanceMod".to_owned(), 412_345_678),
                    ("WeaponCritChanceMod".to_owned(), 7),
                ],
                curses: vec![("WeaponZoomFovMod".to_owned(), 9)],
            },
            Riven {
                path: VEILED.to_owned(),
                compat: None,
                level: None,
                rerolls: None,
                buffs: Vec::new(),
                curses: Vec::new(),
            },
        ])
    );
    // No instance id, no challenge and no raw fingerprint leave the response.
    let wire = serde_json::to_string(&account).unwrap();
    for leaked in [
        "aaaaaaaaaaaaaaaaaaaa",
        "challenge",
        "KillEnemies",
        "AP_ATTACK",
        "lvlReq",
    ] {
        assert!(!wire.contains(leaked), "{leaked} in {wire}");
    }
}

/// A riven never rerolled carries no `rerolls`; one without curses carries no `curses`.
#[test]
fn an_unveiled_riven_without_rerolls_or_curses_has_none() {
    let mut fingerprint = unveiled();
    let object = fingerprint.as_object_mut().unwrap();
    object.remove("rerolls");
    object.remove("curses");
    let rivens = decode(Some(json!([row(
        UNVEILED,
        "aaaaaaaaaaaaaaaaaaaa0001",
        fingerprint
    )])))
    .rivens
    .unwrap();
    assert_eq!(rivens[0].rerolls, Some(0));
    assert_eq!(rivens[0].curses, Vec::new());
}

/// Absent, null or another shape is unknown; a list without rivens is known to hold none.
#[test]
fn rivens_are_unknown_unless_the_section_reads() {
    assert_eq!(decode(None).rivens, None);
    assert_eq!(decode(Some(Value::Null)).rivens, None);
    assert_eq!(decode(Some(json!("drift"))).rivens, None);
    assert_eq!(decode(Some(json!([]))).rivens, Some(Vec::new()));
    assert_eq!(
        decode(Some(json!([row(
            SERRATION,
            "aaaaaaaaaaaaaaaaaaaa0003",
            json!({"lvl": 3})
        )])))
        .rivens,
        Some(Vec::new())
    );
}

/// One riven that cannot be read means the list cannot vouch for the others being all of them.
#[test]
fn one_unreadable_riven_makes_the_list_unknown() {
    let good = row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0001", unveiled());
    let mut bad_stat = unveiled();
    bad_stat["buffs"] = json!([{"Tag": "WeaponCritChanceMod", "Value": "high"}]);
    let mut bad_tag = unveiled();
    bad_tag["buffs"] = json!([{"Tag": "Test Tenno", "Value": 1}]);
    // Name- and id-shaped strings that pass any identifier syntax still are not stats.
    let mut name_tag = unveiled();
    name_tag["buffs"] = json!([{"Tag": "TestTenno", "Value": 1}]);
    let mut id_curse = unveiled();
    id_curse["curses"] = json!([{"Tag": "aaaaaaaaaaaaaaaaaaaa0001", "Value": 1}]);
    let mut bad_compat = unveiled();
    bad_compat["compat"] = json!("TestTenno");
    let mut no_level = unveiled();
    no_level.as_object_mut().unwrap().remove("lvl");
    for broken in [
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", bad_stat),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", bad_tag),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", name_tag),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", id_curse),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", bad_compat),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", no_level),
        row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0002", json!({"neither": 1})),
        json!({"ItemType": UNVEILED, "UpgradeFingerprint": "{not json"}),
        json!({"ItemType": UNVEILED}),
        json!({"UpgradeFingerprint": "{}"}),
    ] {
        let account = decode(Some(json!([good, broken])));
        assert_eq!(account.rivens, None, "{broken}");
        let wire = serde_json::to_string(&account).unwrap();
        assert!(
            !wire.contains("TestTenno") && !wire.contains("aaaaaaaa"),
            "{wire}"
        );
    }
}

/// The holdings read `Upgrades` exactly as before.
#[test]
fn reading_rivens_leaves_the_mod_rows_alone() {
    let payload = json!({
        "LastInventorySync": 1,
        "Upgrades": [
            row(UNVEILED, "aaaaaaaaaaaaaaaaaaaa0001", unveiled()),
            row(SERRATION, "aaaaaaaaaaaaaaaaaaaa0003", json!({"lvl": 10}))
        ]
    });
    let (snapshot, _, _) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .unwrap();
    let ids: Vec<_> = snapshot
        .entries()
        .iter()
        .map(|entry| (entry.item.id.as_str().to_owned(), entry.quantity))
        .collect();
    assert_eq!(
        ids,
        vec![(format!("{UNVEILED}#8"), 1), (format!("{SERRATION}#10"), 1),]
    );
}
