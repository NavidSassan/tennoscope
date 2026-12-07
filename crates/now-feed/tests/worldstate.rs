mod common;

use common::*;
use now_feed::{
    Currency, Offer, Vendor, WorldState, catalog_path, offers, parse_timestamp, relic_base_path,
};
use serde_json::json;

const LIVE: &[u8] = include_bytes!("fixtures/worldstate-2026-12-06.json");

#[test]
fn parses_a_real_worldstate() {
    let world = WorldState::parse(LIVE).expect("the 2026-12-06 capture parses");
    assert_eq!(world.timestamp, parse_timestamp("2026-12-06T22:27:47.000Z"));
    assert_eq!(world.fissures.len(), 39);
    assert!(world.fissures.iter().any(|f| f.is_storm));
    assert!(world.fissures.iter().any(|f| f.is_hard));
    assert!(world.fissures.iter().any(|f| f.tier == "Omnia"));
    assert!(world.fissures.iter().all(|f| f.expiry.is_some()));
    let varzia = world.vault_trader.as_ref().expect("Varzia");
    assert_eq!(varzia.inventory.len(), 21);
    assert_eq!(varzia.expiry, parse_timestamp("2027-01-07T19:20:00.000Z"));
    let baro = world.void_trader.as_ref().expect("Baro");
    assert!(baro.inventory.is_empty());
    assert!(!baro.present(parse_timestamp("2026-12-06T22:27:47Z").unwrap()));
    let steel = world.steel_path.as_ref().expect("Steel Path");
    assert_eq!(steel.current_reward.as_ref().unwrap().name, "3x Forma");
    assert_eq!(steel.rotation.len(), 8);
    assert!(!steel.evergreens.is_empty());
    let circuit = &world.duviri_cycle.as_ref().unwrap().choices;
    assert_eq!(circuit[0].choices, ["Excalibur", "Trinity", "Ember"]);
    assert_eq!(circuit[1].category, "hard");
    assert_eq!(
        world.archon_hunt.as_ref().unwrap().boss.as_deref(),
        Some("Archon Amar")
    );
    assert_eq!(
        world.archon_hunt.as_ref().unwrap().missions[0]
            .mission_type
            .as_deref(),
        Some("Extermination")
    );
    assert_eq!(
        world.sortie.as_ref().unwrap().variants[0]
            .mission_type
            .as_deref(),
        Some("Rescue")
    );
    assert_eq!(
        world.sortie.as_ref().unwrap().id.as_deref(),
        Some("6b15910ebac70c5cebd7dccf")
    );
    let nightwave = world.nightwave.as_ref().unwrap();
    assert_eq!(nightwave.season, Some(18));
    assert!(
        nightwave
            .active_challenges
            .iter()
            .any(|c| c.is_daily && c.reputation == Some(1000))
    );
    assert_eq!(world.archimedeas[0].type_key.as_deref(), Some("C T_ L A B"));
    assert!(world.descendia.as_ref().unwrap().expiry.is_some());
    let ostrons = &world.syndicate_missions[0];
    assert_eq!(ostrons.syndicate, "Ostrons");
    assert_eq!(ostrons.jobs[0].enemy_levels, [5, 15]);
    assert!(
        ostrons.jobs[0]
            .reward_pool_drops
            .iter()
            .any(|d| d.item == "Gara Chassis Blueprint")
    );
}

#[test]
fn the_arbitration_placeholder_parses_but_never_runs() {
    let world = WorldState::parse(LIVE).unwrap();
    let arbitration = world.arbitration.expect("placeholder parses");
    assert_eq!(arbitration.expiry, None, "year 275760 is no deadline");
    assert!(!arbitration.running(NOW));
}

#[test]
fn a_malformed_section_or_element_degrades_alone() {
    let body = json!({
        "timestamp": iso(NOW),
        "voidTrader": "not an object",
        "sortie": {"expiry": 12, "boss": "Raptor"},
        "fissures": [
            {"node": "Good (Mars)", "missionType": "Capture", "tier": "Lith", "expiry": iso(NOW + 60)},
            {"node": ["broken"]},
            7
        ],
        "invasions": {"not": "a list"},
        "unknownFutureSection": [1, 2, 3]
    });
    let world = WorldState::parse(body.to_string().as_bytes()).expect("still a worldstate");
    assert_eq!(world.void_trader, None);
    assert_eq!(world.fissures.len(), 1);
    assert_eq!(world.fissures[0].node, "Good (Mars)");
    assert!(world.invasions.is_empty());
    let sortie = world.sortie.expect("sortie kept");
    assert_eq!(
        (sortie.expiry, sortie.boss.as_deref()),
        (None, Some("Raptor"))
    );
}

#[test]
fn refuses_what_is_not_a_worldstate() {
    assert!(WorldState::parse(br#"{"error": "rate limited"}"#).is_err());
    assert!(WorldState::parse(b"<html>502</html>").is_err());
    assert!(WorldState::parse(br#"[{"timestamp": "2026-12-06T00:00:00Z"}]"#).is_err());
}

#[test]
fn store_paths_become_catalog_paths() {
    assert_eq!(
        catalog_path("/Lotus/StoreItems/Powersuits/Wraith/SevagothPrime"),
        "/Lotus/Powersuits/Wraith/SevagothPrime"
    );
    assert_eq!(
        catalog_path("/Lotus/StoreItems/Types/Game/Projections/T1VoidProjectionTestVaultABronze"),
        "/Lotus/Types/Game/Projections/T1VoidProjectionTestVaultABronze"
    );
    assert_eq!(
        relic_base_path(
            "/Lotus/StoreItems/Types/Game/Projections/T1VoidProjectionTestVaultABronze"
        )
        .as_deref(),
        Some("/Lotus/Types/Game/Projections/T1VoidProjectionTestVaultA")
    );
    assert_eq!(
        relic_base_path("/Lotus/Powersuits/Wraith/SevagothPrime"),
        None
    );
}

#[test]
fn offers_lists_present_vendors_in_their_currencies() {
    let world = WorldState::parse(world().to_string().as_bytes()).unwrap();
    let offers = offers(&world, NOW);
    let baro = Offer {
        item: PRISMA.to_owned(),
        vendor: Vendor::Baro,
        currency: Currency::Ducats,
        cost: 500,
        credits: Some(100_000),
        until: Some(NOW + 86_400),
    };
    assert!(offers.contains(&baro), "{offers:?}");
    let relic = offers
        .iter()
        .find(|o| o.item == format!("{P}T1VoidProjectionTestVaultA"))
        .expect("Varzia relic by its base path");
    assert_eq!(
        (relic.vendor, relic.currency, relic.cost),
        (Vendor::Varzia, Currency::Aya, 1)
    );
    let epitaph = offers
        .iter()
        .find(|o| o.item == EPITAPH.0)
        .expect("Epitaph Prime");
    assert_eq!(
        (epitaph.currency, epitaph.cost, epitaph.credits),
        (Currency::RegalAya, 2, None)
    );
    assert!(offers.iter().all(|o| !o.item.contains("/Packages/")));
    assert_eq!(
        Currency::Aya.path(),
        Some("/Lotus/Types/Items/MiscItems/SchismKey")
    );
    assert_eq!(Currency::RegalAya.path(), None);

    // Baro gone: only Varzia remains.
    let later = offers_at(&world, NOW + 86_400);
    assert!(later.iter().all(|o| o.vendor == Vendor::Varzia));
    assert!(!later.is_empty());
}

fn offers_at(world: &WorldState, now: i64) -> Vec<Offer> {
    offers(world, now)
}

#[test]
fn bounty_minimum_mastery_rank_is_read() {
    let world = WorldState::parse(LIVE).unwrap();
    let job = world
        .syndicate_missions
        .iter()
        .flat_map(|m| &m.jobs)
        .find(|j| j.title.as_deref() == Some("Capture the Grineer Commander"))
        .expect("captured job");
    assert_eq!(job.min_mr, Some(3));
}
