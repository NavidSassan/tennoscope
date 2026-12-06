//! Ported from Python's `TestFetch`: the clock is passed in, and the network is a fake source
//! that counts its calls.
mod common;

use std::cell::Cell;
use std::fs;

use common::*;
use now_feed::{FetchError, FreshnessState, REFRESH_SECS, WorldStateCache, WorldStateSource};
use serde_json::json;

struct Fake {
    reply: Result<Vec<u8>, FetchError>,
    calls: Cell<u32>,
}

impl Fake {
    fn ok(body: serde_json::Value) -> Self {
        Self {
            reply: Ok(body.to_string().into_bytes()),
            calls: Cell::new(0),
        }
    }
    fn raw(body: &[u8]) -> Self {
        Self {
            reply: Ok(body.to_vec()),
            calls: Cell::new(0),
        }
    }
    fn offline() -> Self {
        Self {
            reply: Err(FetchError::Unavailable),
            calls: Cell::new(0),
        }
    }
}

impl WorldStateSource for Fake {
    fn fetch(&self) -> Result<Vec<u8>, FetchError> {
        self.calls.set(self.calls.get() + 1);
        self.reply.clone()
    }
}

fn body(age: i64, node: &str) -> serde_json::Value {
    json!({"timestamp": iso(NOW - age), "fissures": [
        {"node": node, "missionType": "Capture", "tier": "Lith", "expiry": iso(NOW + 3600)}]})
}

#[test]
fn no_cache_and_offline_is_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    let snapshot = cache.refresh(&Fake::offline(), NOW);
    assert!(snapshot.freshness.offline);
    assert_eq!(snapshot.freshness.state(NOW), FreshnessState::Unavailable);
    assert!(snapshot.world.fissures.is_empty());
}

#[test]
fn a_good_fetch_is_cached_and_served_offline_with_its_real_age() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    let first = cache.refresh(&Fake::ok(body(60, "First (Mars)")), NOW);
    assert_eq!(first.freshness.state(NOW), FreshnessState::Live);
    assert_eq!(first.freshness.fetched_at, Some(NOW));

    // A new process three hours later, with the network down.
    let later = NOW + 3 * 3600;
    let mut reopened = WorldStateCache::open(dir.path());
    let snapshot = reopened.refresh(&Fake::offline(), later);
    assert_eq!(snapshot.world.fissures[0].node, "First (Mars)");
    assert!(snapshot.freshness.offline);
    assert_eq!(snapshot.freshness.data_at, Some(NOW - 60));
    assert_eq!(snapshot.freshness.state(later), FreshnessState::Offline);
}

#[test]
fn a_fresh_cache_does_not_fetch() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    cache.refresh(&Fake::ok(body(30, "A (Mars)")), NOW);
    let network = Fake::ok(body(0, "B (Mars)"));
    let snapshot = cache.refresh(&network, NOW + REFRESH_SECS - 1);
    assert_eq!(network.calls.get(), 0);
    assert_eq!(snapshot.world.fissures[0].node, "A (Mars)");
    // Also across a restart.
    let mut reopened = WorldStateCache::open(dir.path());
    reopened.refresh(&network, NOW + 10);
    assert_eq!(network.calls.get(), 0);
    // Due again after REFRESH_SECS.
    let snapshot = cache.refresh(&network, NOW + REFRESH_SECS);
    assert_eq!(network.calls.get(), 1);
    assert_eq!(snapshot.world.fissures[0].node, "B (Mars)");
}

#[test]
fn a_successful_fetch_of_old_data_is_lag_not_offline() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    let snapshot = cache.refresh(&Fake::ok(body(2 * 3600 + 60, "Old (Mars)")), NOW);
    assert!(!snapshot.freshness.offline);
    assert_eq!(snapshot.freshness.state(NOW), FreshnessState::Lagging);
}

#[test]
fn a_bad_response_keeps_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    cache.refresh(&Fake::ok(body(600, "Kept (Mars)")), NOW);
    let stored = fs::read(dir.path().join("worldstate.json")).unwrap();
    let snapshot = cache.refresh(
        &Fake::raw(br#"{"error": "rate limited"}"#),
        NOW + REFRESH_SECS,
    );
    assert!(snapshot.freshness.offline);
    assert_eq!(snapshot.world.fissures[0].node, "Kept (Mars)");
    assert_eq!(
        fs::read(dir.path().join("worldstate.json")).unwrap(),
        stored
    );
    // A failed fetch does not push the next attempt back.
    let network = Fake::ok(body(0, "New (Mars)"));
    cache.refresh(&network, NOW + REFRESH_SECS + 1);
    assert_eq!(network.calls.get(), 1);
}

#[test]
fn a_foreign_or_corrupt_cache_file_is_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("worldstate.json"),
        b"{\"schema\": 99, \"fetchedAt\": 1, \"body\": {}}",
    )
    .unwrap();
    assert_eq!(
        WorldStateCache::open(dir.path())
            .snapshot()
            .freshness
            .state(NOW),
        FreshnessState::Unavailable
    );
    fs::write(dir.path().join("worldstate.json"), b"garbage").unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    let snapshot = cache.refresh(&Fake::ok(body(0, "Fresh (Mars)")), NOW);
    assert_eq!(snapshot.world.fissures[0].node, "Fresh (Mars)");
}

#[test]
fn the_cache_holds_only_the_parsed_sections_and_round_trips() {
    // warframestat's darkSectors carry player names (deployerName, battlePaySetBy,
    // taxChangedBy), and any section or field may gain one. Only the typed model reaches disk.
    let mut raw = super_world();
    raw["darkSectors"] = json!([{"deployerName": "SquadmateB", "battlePaySetBy": "SquadmateB",
                                 "taxChangedBy": "SquadmateB"}]);
    raw["fissures"][0]["unknownField"] = json!("SquadmateB");
    raw["voidTrader"]["inventory"][0]["seller"] = json!("SquadmateB");
    let dir = tempfile::tempdir().unwrap();
    let mut cache = WorldStateCache::open(dir.path());
    let fetched = cache.refresh(&Fake::ok(raw), NOW);
    let stored = fs::read_to_string(dir.path().join("worldstate.json")).unwrap();
    assert!(!stored.contains("SquadmateB"), "{stored}");
    assert!(!stored.contains("darkSectors"), "{stored}");

    let reopened = WorldStateCache::open(dir.path()).snapshot();
    assert_eq!(*reopened.world, *fetched.world);
    assert_eq!(reopened.freshness.data_at, fetched.freshness.data_at);
    assert_eq!(reopened.freshness.fetched_at, Some(NOW));
    assert!(
        !reopened
            .world
            .void_trader
            .as_ref()
            .unwrap()
            .inventory
            .is_empty()
    );
}

fn super_world() -> serde_json::Value {
    let mut w = world();
    w["fissures"] = json!([{"node": "A (Mars)", "missionType": "Capture", "tier": "Lith",
                            "activation": iso(NOW - 60), "expiry": iso(NOW + 3600)}]);
    w
}
