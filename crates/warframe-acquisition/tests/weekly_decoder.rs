//! F14's weekly-progress keys are fork-only: outside the account allowlist proposed upstream.
//! Their shapes follow OpenWF SpaceNinjaServer's `inventoryTypes.ts` (`IInventoryClient`).

use serde_json::{Value, json};
use warframe_acquisition::InventoryJsonDecoder;
use warframe_domain::{
    CircuitProgress, DescendiaProgress, NetracellProgress, Tier, WeeklyProgress,
};

const FRAME: &str = "/Lotus/Powersuits/Excalibur/Excalibur";
const SORTIE: &str = "aaaaaaaaaaaaaaaaaaaa0001";
const HUNT: &str = "aaaaaaaaaaaaaaaaaaaa0009";

fn decode(mut payload: Value) -> WeeklyProgress {
    payload["LastInventorySync"] = json!(1);
    payload["Suits"] = json!([{"ItemType": FRAME}]);
    let (_, _, account) = InventoryJsonDecoder::default()
        .decode_with_account(&serde_json::to_vec(&payload).unwrap())
        .expect("the item decoder accepts the response");
    account.weekly
}

fn date(ms: i64) -> Value {
    json!({"$date": {"$numberLong": ms.to_string()}})
}

#[test]
fn every_weekly_section_is_read() {
    let weekly = decode(json!({
        "LastSortieReward": [{"SortieId": {"$oid": SORTIE}, "StoreItem": "kept out", "Manifest": "kept out"}],
        "LastLiteSortieReward": [{"SortieId": {"$oid": HUNT}, "StoreItem": "kept out", "Manifest": "kept out"}],
        "EntratiVaultCountLastPeriod": 3,
        "EntratiVaultCountResetDate": date(1_797_206_400_000),
        "EntratiLabConquestUnlocked": 1,
        "EchoesHexConquestUnlocked": 0,
        "EndlessXP": [
            {
                "Category": "EXC_NORMAL", "Earn": 3000, "Claim": 1200,
                "Expiry": date(1_797_206_400_000),
                "Choices": ["kept out"],
                "PendingRewards": [{"RequiredTotalXp": 1900, "Rewards": []}, {"RequiredTotalXp": 2990, "Rewards": []}]
            },
            {"Category": "EXC_HARD", "Earn": 0, "Claim": 0, "Choices": [], "PendingRewards": []}
        ],
        "DescentRewards": [{
            "Category": "DM_COH_NORMAL", "Expiry": date(1_797_206_400_000), "FloorClaimed": 12,
            "PendingRewards": [{"FloorCheckpoint": 14, "Rewards": []}, {"FloorCheckpoint": 21, "Rewards": []}],
            "Seed": 7, "SelectedUpgrades": ["kept out"]
        }]
    }));
    assert_eq!(
        weekly,
        WeeklyProgress {
            last_sortie: Some(SORTIE.to_owned()),
            last_archon_hunt: Some(HUNT.to_owned()),
            netracells: Some(NetracellProgress {
                used: 3,
                resets_at_ms: 1_797_206_400_000,
                deep_archimedea_unlocked: Some(true),
                temporal_archimedea_unlocked: Some(false),
            }),
            circuit: Some(vec![
                CircuitProgress {
                    tier: Tier::Normal,
                    earned: 3000,
                    claimed: 1200,
                    top_xp: Some(2990),
                    expires_at_ms: Some(1_797_206_400_000),
                },
                // A tier with nothing pending and no expiry: both stay unknown on the row.
                CircuitProgress {
                    tier: Tier::SteelPath,
                    earned: 0,
                    claimed: 0,
                    top_xp: None,
                    expires_at_ms: None,
                },
            ]),
            descendia: Some(vec![DescendiaProgress {
                tier: Tier::Normal,
                floor_claimed: 12,
                top_floor: Some(21),
                expires_at_ms: 1_797_206_400_000,
            }]),
        }
    );
    // Nothing but the model above leaves the response.
    assert!(!serde_json::to_string(&weekly).unwrap().contains("kept out"));
}

/// The checklist shows unknown, never "not done", for anything the response did not carry.
#[test]
fn an_absent_section_is_unknown() {
    assert_eq!(decode(json!({})), WeeklyProgress::default());
}

/// One unreadable part costs its own section and nothing else.
#[test]
fn a_malformed_section_is_unknown_on_its_own() {
    let good_circuit =
        json!([{"Category": "EXC_NORMAL", "Earn": 5, "Claim": 5, "PendingRewards": []}]);
    for (key, bad) in [
        ("LastSortieReward", json!("nope")),
        (
            "LastSortieReward",
            json!([{"SortieId": {"$oid": "not an object id"}}]),
        ),
        ("LastSortieReward", json!([{"SortieId": SORTIE}])),
        ("LastSortieReward", json!([])),
        ("EntratiVaultCountLastPeriod", json!(-1)),
        ("EntratiVaultCountResetDate", json!("soon")),
        (
            "DescentRewards",
            json!([{"Category": "DM_COH_NORMAL", "FloorClaimed": 3, "PendingRewards": []}]),
        ),
        (
            "DescentRewards",
            json!([{"Category": "DM_SOMETHING", "Expiry": date(1), "FloorClaimed": 3, "PendingRewards": []}]),
        ),
        ("DescentRewards", json!({})),
    ] {
        let mut payload = json!({
            "LastSortieReward": [{"SortieId": {"$oid": SORTIE}}],
            "LastLiteSortieReward": [{"SortieId": {"$oid": HUNT}}],
            "EntratiVaultCountLastPeriod": 2,
            "EntratiVaultCountResetDate": date(9),
            "EndlessXP": good_circuit,
            "DescentRewards": [],
        });
        payload[key] = bad.clone();
        let weekly = decode(payload);
        let unknown = match key {
            "LastSortieReward" => weekly.last_sortie.is_none(),
            "DescentRewards" => weekly.descendia.is_none(),
            _ => weekly.netracells.is_none(),
        };
        assert!(unknown, "{key} = {bad}: {weekly:?}");
        assert_eq!(
            weekly.last_archon_hunt.as_deref(),
            Some(HUNT),
            "{key} = {bad}"
        );
        assert_eq!(
            weekly.circuit.as_ref().map(Vec::len),
            Some(1),
            "{key} = {bad}"
        );
    }
}

#[test]
fn a_bad_circuit_row_or_a_repeated_tier_makes_the_circuit_unknown() {
    let row =
        |category: &str| json!({"Category": category, "Earn": 1, "Claim": 1, "PendingRewards": []});
    for bad in [
        json!([row("EXC_NORMAL"), row("EXC_NORMAL")]),
        json!([row("EXC_EASY")]),
        json!([{"Category": "EXC_NORMAL", "Earn": "lots", "Claim": 1, "PendingRewards": []}]),
        json!([{"Category": "EXC_NORMAL", "Earn": 1, "Claim": 1, "PendingRewards": [{"RequiredTotalXp": "x"}]}]),
        json!([{"Category": "EXC_NORMAL", "Earn": 1, "Claim": 1, "Expiry": 5, "PendingRewards": []}]),
    ] {
        assert_eq!(decode(json!({"EndlessXP": bad})).circuit, None, "{bad}");
    }
    // A known list that is empty is known: no tier picked.
    assert_eq!(decode(json!({"EndlessXP": []})).circuit, Some(vec![]));
}

/// The Archimedea flags ride on the pulse count; one that is absent or unreadable is unknown and
/// the count stays.
#[test]
fn an_archimedea_flag_is_its_value_or_unknown() {
    let weekly = decode(json!({
        "EntratiVaultCountLastPeriod": 0,
        "EntratiVaultCountResetDate": date(9),
        "EchoesHexConquestUnlocked": "yes",
    }));
    assert_eq!(
        weekly.netracells,
        Some(NetracellProgress {
            used: 0,
            resets_at_ms: 9,
            deep_archimedea_unlocked: None,
            temporal_archimedea_unlocked: None,
        })
    );
}
