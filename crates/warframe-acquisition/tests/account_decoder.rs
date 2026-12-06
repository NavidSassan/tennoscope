use std::collections::BTreeMap;

use serde_json::{Value, json};
use warframe_acquisition::{AcquisitionError, InventoryJsonDecoder};
use warframe_domain::{
    AccountProgress, Currencies, FoundryBuild, Helminth, NodeProgress, SyndicateStanding,
};

const FRAME: &str = "/Lotus/Powersuits/Excalibur/Excalibur";
const LEX: &str = "/Lotus/Types/Recipes/Weapons/LexPrimeBlueprint";

/// The account as the one decode of a response reads it. Every payload holds a frame, because
/// the item decoder refuses a response that holds nothing.
fn decode(mut payload: Value) -> AccountProgress {
    payload["LastInventorySync"] = json!(1);
    payload["Suits"] = json!([{"ItemType": FRAME}]);
    let (_, _, account) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .expect("the item decoder accepts the response");
    account
}

fn node(tag: &str, completes: u32, steel_path: Option<bool>) -> NodeProgress {
    NodeProgress {
        tag: tag.to_owned(),
        completes,
        steel_path,
    }
}

/// Field names and shapes as the game's own client reads them; see docs/companion/STATUS.md F2.
#[test]
fn every_allowlisted_section_is_read() {
    let account = decode(json!({
        "PlayerLevel": 31,
        "Affiliations": [
            {"Tag": "CetusSyndicate", "Standing": 44000, "Title": 5, "FreeFavorsEarned": [1]},
            {"Tag": "RedVeilSyndicate", "Standing": -3000, "Title": -1},
            {"Tag": "ZarimanSyndicate", "Standing": 120}
        ],
        "DailyAffiliation": 29500,
        "DailyAffiliationCetus": 0,
        "DailyAffiliationZariman": 12000,
        "Missions": [
            {"Tag": "SolNode27", "Completes": 4, "Tier": 1},
            {"Tag": "SolNode12", "Completes": 1},
            {"Tag": "EarthToMarsJunction", "Completes": 1, "Tier": 1},
            {"Tag": "CetusHub4", "Completes": 2, "Tier": 0}
        ],
        "PlayerSkills": {"LPP_SPACE": 3, "LPS_PILOTING": 10, "LPS_GUNNERY": 7, "LPP_DRIFTER": 0, "LPS_DRIFT_COMBAT": 2},
        "InfestedFoundry": {
            "Name": "kept out",
            "XP": 1530000,
            "ConsumedSuits": [{"s": "/Lotus/Powersuits/Trinity/Trinity", "c": {"t0": 1}}, {"s": "/Lotus/Powersuits/Ember/Ember"}],
            "Resources": [
                {"ItemType": "/Lotus/Types/Items/InfestedFoundry/HelminthBile", "Count": 4500},
                {"ItemType": "/Lotus/Types/Items/InfestedFoundry/HelminthCalx", "Count": 0}
            ]
        },
        "PendingRecipes": [
            {"ItemType": "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeBlueprint", "CompletionDate": {"$date": {"$numberLong": "1796600000000"}}},
            {"ItemType": LEX, "CompletionDate": {"sec": 1796500000, "usec": 250000}}
        ],
        "XPInfo": [
            {"ItemType": FRAME, "XP": 900000},
            {"ItemType": "/Lotus/Weapons/Tenno/Rifle/Braton", "XP": 0}
        ],
        "RegularCredits": 4200000,
        "PremiumCredits": 310,
        "PremiumCreditsFree": 50,
        "FusionPoints": 91000,
        "PrimeTokens": 7
    }));
    // The upstream-candidate fields only; the fork-only ones have their own tests.
    let account = AccountProgress {
        rivens: None,
        quests: None,
        nemesis_weapons: None,
        incarnon_evolution: None,
        incarnon_installed: None,
        installed_shards: None,
        ..account
    };

    assert_eq!(
        account,
        AccountProgress {
            mastery_rank: Some(31),
            syndicates: Some(vec![
                SyndicateStanding {
                    tag: "CetusSyndicate".to_owned(),
                    standing: 44_000,
                    title: Some(5),
                },
                SyndicateStanding {
                    tag: "RedVeilSyndicate".to_owned(),
                    standing: -3_000,
                    title: Some(-1),
                },
                // The game leaves `Title` out at rank 0.
                SyndicateStanding {
                    tag: "ZarimanSyndicate".to_owned(),
                    standing: 120,
                    title: Some(0),
                },
            ]),
            daily_standing_left: Some(BTreeMap::from([
                ("DailyAffiliation".to_owned(), 29_500),
                ("DailyAffiliationCetus".to_owned(), 0),
                ("DailyAffiliationZariman".to_owned(), 12_000),
            ])),
            nodes: Some(vec![
                node("SolNode27", 4, Some(true)),
                node("SolNode12", 1, Some(false)),
                node("CetusHub4", 2, Some(false)),
            ]),
            junctions: Some(vec![node("EarthToMarsJunction", 1, Some(true))]),
            intrinsics: Some(BTreeMap::from([
                ("LPP_DRIFTER".to_owned(), 0),
                ("LPP_SPACE".to_owned(), 3),
                ("LPS_DRIFT_COMBAT".to_owned(), 2),
                ("LPS_GUNNERY".to_owned(), 7),
                ("LPS_PILOTING".to_owned(), 10),
            ])),
            helminth: Some(Helminth {
                subsumed: Some(vec![
                    "/Lotus/Powersuits/Trinity/Trinity".to_owned(),
                    "/Lotus/Powersuits/Ember/Ember".to_owned(),
                ]),
                resources: Some(BTreeMap::from([
                    (
                        "/Lotus/Types/Items/InfestedFoundry/HelminthBile".to_owned(),
                        4_500
                    ),
                    (
                        "/Lotus/Types/Items/InfestedFoundry/HelminthCalx".to_owned(),
                        0
                    ),
                ])),
                xp: Some(1_530_000),
            }),
            foundry_builds: Some(vec![
                FoundryBuild {
                    recipe: "/Lotus/Types/Recipes/WarframeRecipes/AshPrimeBlueprint".to_owned(),
                    completes_at_ms: Some(1_796_600_000_000),
                },
                FoundryBuild {
                    recipe: LEX.to_owned(),
                    completes_at_ms: Some(1_796_500_000_250),
                },
            ]),
            affinity: Some(BTreeMap::from([
                (FRAME.to_owned(), 900_000),
                ("/Lotus/Weapons/Tenno/Rifle/Braton".to_owned(), 0),
            ])),
            currencies: Currencies {
                credits: Some(4_200_000),
                platinum: Some(310),
                platinum_free: Some(50),
                endo: Some(91_000),
                regal_aya: Some(7),
            },
            ..AccountProgress::default()
        }
    );
}

/// The account read of one section in isolation, with every other section absent.
fn only(key: &str, value: Value) -> AccountProgress {
    let mut payload = json!({});
    payload[key] = value;
    decode(payload)
}

/// What each collection section reads as, given the section's raw value.
fn collections(key: &str, value: Value) -> Value {
    let account = only(key, value);
    let wire = serde_json::to_value(&account).unwrap();
    let field = match key {
        "Affiliations" => "syndicates",
        "Missions" => "nodes",
        "PlayerSkills" => "intrinsics",
        "InfestedFoundry" => "helminth",
        "PendingRecipes" => "foundry_builds",
        "XPInfo" => "affinity",
        other => panic!("{other} is not a collection section"),
    };
    wire.get(field).cloned().unwrap_or(Value::Null)
}

/// Absent, null and a shape this does not read are all unknown. Only a well-formed empty section
/// is known to be empty.
#[test]
fn only_a_well_formed_empty_section_is_known_empty() {
    for (key, empty, empty_reads) in [
        ("Affiliations", json!([]), json!([])),
        ("Missions", json!([]), json!([])),
        ("PlayerSkills", json!({}), json!({})),
        ("InfestedFoundry", json!({}), json!({})),
        ("PendingRecipes", json!([]), json!([])),
        ("XPInfo", json!([]), json!({})),
    ] {
        assert_eq!(collections(key, Value::Null), Value::Null, "{key} null");
        assert_eq!(
            collections(key, json!("drift")),
            Value::Null,
            "{key} string"
        );
        assert_eq!(collections(key, json!(7)), Value::Null, "{key} number");
        assert_eq!(collections(key, empty), empty_reads, "{key} empty");
    }
    let absent = decode(json!({}));
    assert_eq!(absent.mastery_rank, None);
    assert_eq!(absent.syndicates, None);
    assert_eq!(absent.nodes, None);
    assert_eq!(absent.junctions, None);
    assert_eq!(absent.foundry_builds, None);
    assert_eq!(absent.affinity, None);
    assert_eq!(absent.daily_standing_left, None);
    assert_eq!(absent.currencies, Currencies::default());
}

/// The item rows keep #36's reading of an unreadable Foundry section, nothing building, while the
/// account does not take it as proof that nothing is.
#[test]
fn an_unreadable_foundry_section_leaves_the_item_counts_alone() {
    let payload = json!({
        "LastInventorySync": 1,
        "Recipes": [{"ItemType": LEX, "ItemCount": 1}],
        "PendingRecipes": "drift"
    });
    let (snapshot, _, account) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .unwrap();
    let lex = snapshot
        .entries()
        .iter()
        .find(|entry| entry.item.id.as_str() == LEX)
        .unwrap();
    assert_eq!((lex.quantity, lex.pending), (1, Some(0)));
    assert_eq!(account.foundry_builds, None);
}

/// One malformed row means the section cannot vouch for being complete, so all of it is unknown.
#[test]
fn one_malformed_row_makes_its_section_unknown() {
    let cetus = json!({"Tag": "CetusSyndicate", "Standing": 10});
    for broken in [
        json!({"Tag": "SolarisSyndicate"}),
        json!({"Standing": 5}),
        json!({"Tag": "SolarisSyndicate", "Standing": "5"}),
        json!("SolarisSyndicate"),
    ] {
        assert_eq!(
            collections("Affiliations", json!([cetus, broken])),
            Value::Null
        );
    }
    let sol1 = json!({"Tag": "SolNode1", "Completes": 1});
    for broken in [
        json!({"Tag": "SolNode2"}),
        json!({"Tag": "SolNode2", "Completes": -1}),
        json!({"Completes": 1}),
    ] {
        assert_eq!(collections("Missions", json!([sol1, broken])), Value::Null);
    }
    let build = json!({"ItemType": LEX});
    for broken in [
        json!({"CompletionDate": {"$date": {"$numberLong": "1"}}}),
        json!({"ItemType": "not a path"}),
        json!(null),
    ] {
        assert_eq!(
            collections("PendingRecipes", json!([build, broken])),
            Value::Null
        );
    }
    let xp = json!({"ItemType": FRAME, "XP": 1});
    for broken in [
        json!({"ItemType": FRAME}),
        json!({"ItemType": FRAME, "XP": "1"}),
        json!({"XP": 1}),
    ] {
        assert_eq!(collections("XPInfo", json!([xp, broken])), Value::Null);
    }
    assert_eq!(
        collections(
            "PlayerSkills",
            json!({"LPS_PILOTING": 2, "LPS_GUNNERY": "x"})
        ),
        Value::Null
    );
}

/// A tag twice is two answers for one syndicate or node; neither can be picked.
#[test]
fn a_repeated_tag_makes_its_section_unknown() {
    assert_eq!(
        collections(
            "Affiliations",
            json!([
                {"Tag": "CetusSyndicate", "Standing": 1},
                {"Tag": "CetusSyndicate", "Standing": 2}
            ])
        ),
        Value::Null
    );
    assert_eq!(
        collections(
            "Missions",
            json!([
                {"Tag": "SolNode1", "Completes": 1},
                {"Tag": "SolNode1", "Completes": 2}
            ])
        ),
        Value::Null
    );
    let helminth = only(
        "InfestedFoundry",
        json!({"Resources": [
            {"ItemType": "/Lotus/Types/Items/InfestedFoundry/HelminthBile", "Count": 1},
            {"ItemType": "/Lotus/Types/Items/InfestedFoundry/HelminthBile", "Count": 2}
        ]}),
    )
    .helminth
    .unwrap();
    assert_eq!(helminth.resources, None);
}

/// A Warframe subsumed twice makes only the subsumed list unknown; the rest of the Helminth and
/// of the account still reads.
#[test]
fn a_repeated_subsumed_warframe_makes_only_that_list_unknown() {
    let account = decode(json!({
        "PlayerLevel": 3,
        "InfestedFoundry": {
            "XP": 9,
            "ConsumedSuits": [{"s": "/Lotus/Powersuits/Nyx/Nyx"}, {"s": "/Lotus/Powersuits/Nyx/Nyx"}],
            "Resources": []
        }
    }));
    assert_eq!(account.mastery_rank, Some(3));
    assert_eq!(
        account.helminth,
        Some(Helminth {
            subsumed: None,
            resources: Some(BTreeMap::new()),
            xp: Some(9),
        })
    );
}

/// XPInfo repeating a path keeps the larger reading, as the mastery facts already do.
#[test]
fn a_repeated_affinity_path_keeps_the_larger_reading() {
    let account = only(
        "XPInfo",
        json!([
            {"ItemType": FRAME, "XP": 5},
            {"ItemType": FRAME, "XP": 9},
            {"ItemType": FRAME, "XP": 7}
        ]),
    );
    assert_eq!(
        account.affinity,
        Some(BTreeMap::from([(FRAME.to_owned(), 9)]))
    );
}

/// A Helminth carrying only its XP says nothing about what it subsumed or stores.
#[test]
fn helminth_members_are_unknown_on_their_own() {
    let xp_only = only("InfestedFoundry", json!({"XP": 3})).helminth;
    assert_eq!(
        xp_only,
        Some(Helminth {
            subsumed: None,
            resources: None,
            xp: Some(3),
        })
    );
    let broken = only(
        "InfestedFoundry",
        json!({
            "XP": "lots",
            "ConsumedSuits": [{"s": "/Lotus/Powersuits/Nyx/Nyx"}, {"s": "not a path"}],
            "Resources": []
        }),
    )
    .helminth;
    assert_eq!(
        broken,
        Some(Helminth {
            subsumed: None,
            resources: Some(BTreeMap::new()),
            xp: None,
        })
    );
    let empty = only(
        "InfestedFoundry",
        json!({"ConsumedSuits": [], "Resources": null}),
    )
    .helminth;
    assert_eq!(
        empty,
        Some(Helminth {
            subsumed: Some(Vec::new()),
            resources: None,
            xp: None,
        })
    );
}

/// Only tags and keys the game defines leave the response. A string that is not one, such as a
/// player's name where a tag belongs, is dropped and never reaches the serialized account.
#[test]
fn only_game_defined_tags_and_skills_are_kept() {
    let account = decode(json!({
        "PlayerSkills": {"LPS_PILOTING": 2, "LPS_TestTenno": 7, "TestTenno": 1},
        "Affiliations": [
            {"Tag": "TestTenno", "Standing": 4},
            {"Tag": "TestTennoSyndicate", "Standing": 4},
            {"Tag": "CetusSyndicate", "Standing": 1}
        ],
        "Missions": [
            {"Tag": "TestTenno", "Completes": 1},
            {"Tag": "TestTennoNode1", "Completes": 1},
            {"Tag": "SolNode1", "Completes": 1},
            {"Tag": "SettlementNode15", "Completes": 1},
            {"Tag": "TestTennoJunction", "Completes": 1}
        ]
    }));
    assert_eq!(
        account.intrinsics,
        Some(BTreeMap::from([("LPS_PILOTING".to_owned(), 2)]))
    );
    assert_eq!(
        account.syndicates,
        Some(vec![SyndicateStanding {
            tag: "CetusSyndicate".to_owned(),
            standing: 1,
            title: Some(0),
        }])
    );
    assert_eq!(
        account.nodes,
        Some(vec![
            node("SolNode1", 1, Some(false)),
            node("SettlementNode15", 1, Some(false)),
        ])
    );
    assert_eq!(account.junctions, Some(Vec::new()));
    let wire = serde_json::to_string(&account).unwrap();
    assert!(!wire.contains("TestTenno"), "{wire}");
}

/// Every limit bin the response carries must read, or none of them is believed: a bin left out of
/// a known map would read as never carried, which a caller could take for uncapped.
#[test]
fn an_unreadable_limit_bin_makes_every_bin_unknown() {
    let bins = |extra: Value| {
        let mut payload = json!({"DailyAffiliationCetus": 0});
        payload["DailyAffiliationVox"] = extra;
        decode(payload).daily_standing_left
    };
    assert_eq!(bins(Value::Null), None);
    assert_eq!(bins(json!("lots")), None);
    assert_eq!(bins(json!(1.5)), None);
    assert_eq!(
        bins(json!(250)),
        Some(BTreeMap::from([
            ("DailyAffiliationCetus".to_owned(), 0),
            ("DailyAffiliationVox".to_owned(), 250),
        ]))
    );
    assert_eq!(
        decode(json!({"DailyAffiliationCetus": 0})).daily_standing_left,
        Some(BTreeMap::from([("DailyAffiliationCetus".to_owned(), 0)]))
    );
}

/// Steel Path is `Tier` 1 exactly. A row without `Tier`, or with 0, is a node not yet done there.
#[test]
fn steel_path_is_tier_one_and_anything_else_unread_is_unknown() {
    let steel = |tier: Option<Value>| {
        let mut row = json!({"Tag": "SolNode1", "Completes": 1});
        if let Some(tier) = tier {
            row["Tier"] = tier;
        }
        only("Missions", json!([row])).nodes.unwrap()[0].steel_path
    };
    assert_eq!(steel(None), Some(false));
    assert_eq!(steel(Some(json!(0))), Some(false));
    assert_eq!(steel(Some(json!(1))), Some(true));
    assert_eq!(steel(Some(json!(2))), None);
    assert_eq!(steel(Some(Value::Null)), None);
    assert_eq!(steel(Some(json!("1"))), None);
}

/// A date that cannot be read exactly is unknown; no precision is invented for it.
#[test]
fn a_completion_date_is_exact_or_unknown() {
    let date = |completion: Value| {
        only(
            "PendingRecipes",
            json!([{"ItemType": LEX, "CompletionDate": completion}]),
        )
        .foundry_builds
        .unwrap()[0]
            .completes_at_ms
    };
    assert_eq!(date(json!({"$date": {"$numberLong": "17"}})), Some(17));
    assert_eq!(date(json!({"$date": {"$numberLong": 17}})), Some(17));
    assert_eq!(date(json!({"sec": 2, "usec": 999_999})), Some(2_999));
    assert_eq!(date(json!({"sec": 2, "usec": "x"})), None);
    assert_eq!(date(json!({"sec": 2, "usec": 1_000_000})), None);
    assert_eq!(date(json!({"sec": 2, "usec": -1})), None);
    assert_eq!(date(json!({"sec": 2})), None);
    assert_eq!(date(json!("soon")), None);
    assert_eq!(date(Value::Null), None);
}

/// Scalars: absent, null or not a whole number in range are unknown; zero is zero.
#[test]
fn a_scalar_is_its_value_or_unknown() {
    assert_eq!(only("PlayerLevel", json!(0)).mastery_rank, Some(0));
    assert_eq!(only("PlayerLevel", Value::Null).mastery_rank, None);
    assert_eq!(only("PlayerLevel", json!("twenty")).mastery_rank, None);
    assert_eq!(only("PlayerLevel", json!(-1)).mastery_rank, None);
    assert_eq!(only("PlayerLevel", json!(1u64 << 33)).mastery_rank, None);
    assert_eq!(only("RegularCredits", json!(0)).currencies.credits, Some(0));
    assert_eq!(only("RegularCredits", json!(-5)).currencies.credits, None);
    assert_eq!(only("PrimeTokens", json!(2.5)).currencies.regal_aya, None);
}

/// The holdings decide whether a read counts; a response they refuse yields no account either.
#[test]
fn a_response_the_item_decoder_refuses_yields_no_account() {
    let decoder = InventoryJsonDecoder::default();
    for payload in [
        &b"not json"[..],
        br#"{"PlayerLevel": 12}"#,
        br#"{"LastInventorySync": 1, "PlayerLevel": 12}"#,
    ] {
        assert_eq!(
            decoder.decode_with_account(payload).unwrap_err(),
            AcquisitionError::SnapshotInvalid
        );
    }
}
