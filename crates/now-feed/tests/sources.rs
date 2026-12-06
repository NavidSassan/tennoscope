//! The worldstate's half of F1's source records: what can be had right now, keyed by path.
mod common;

use common::*;
use now_feed::{
    Catalog, Currency, Freshness, LiveSource, Vendor, WorldState, live_sources, next_weekly_reset,
    nightwave_source,
};
use serde_json::json;

fn sources_at(
    world: &serde_json::Value,
    freshness: &Freshness,
    now: i64,
) -> Vec<(String, LiveSource)> {
    let world = WorldState::parse(world.to_string().as_bytes()).unwrap();
    live_sources(&world, freshness, &catalog(), now)
}

fn for_path<'a>(sources: &'a [(String, LiveSource)], path: &str) -> Vec<&'a LiveSource> {
    sources
        .iter()
        .filter(|(p, _)| p == path)
        .map(|(_, s)| s)
        .collect()
}

#[test]
fn vendors_invasions_and_the_circuit_become_sources_by_path() {
    let sources = sources_at(&world(), &fresh(), NOW);

    assert_eq!(
        for_path(&sources, PRISMA),
        [&LiveSource::Vendor {
            vendor: Vendor::Baro,
            currency: Currency::Ducats,
            cost: 500,
            credits: Some(100_000),
            until: Some(NOW + 86_400),
        }]
    );
    // Varzia relics by their base path, priced in Aya.
    let relic = for_path(&sources, &format!("{P}T2VoidProjectionTestVaultA"));
    assert!(
        matches!(
            relic[..],
            [LiveSource::Vendor {
                vendor: Vendor::Varzia,
                currency: Currency::Aya,
                cost: 1,
                ..
            }]
        ),
        "{relic:?}"
    );

    // Invasions by the part's catalog path; finished ones are gone.
    assert_eq!(
        for_path(&sources, &format!("{R}TwinVipersWraithBarrel")),
        [&LiveSource::Invasion {
            node: "Tamu (Kuva Fortress)".to_owned(),
            faction: Some("Grineer".to_owned()),
            completion: Some(40.0),
        }]
    );
    assert!(for_path(&sources, &format!("{R}TwinVipersWraithLink")).is_empty());
    // Resources are sources too: they are not the feed's business, but F1 lists every route.
    assert_eq!(
        for_path(&sources, "/Lotus/Types/Items/Research/EnergyComponent").len(),
        1
    );

    // The Circuit, by the catalog path its display name resolves to, until the weekly reset.
    let until = next_weekly_reset(NOW - 60);
    assert_eq!(
        for_path(&sources, EXCALIBUR.0),
        [&LiveSource::Circuit {
            steel_path: false,
            until
        }]
    );
    assert_eq!(
        for_path(&sources, TOXOCYST_GENESIS),
        [&LiveSource::Circuit {
            steel_path: true,
            until
        }]
    );
}

#[test]
fn nothing_from_traders_that_have_left_or_from_stale_invasions() {
    let later = NOW + 2 * 86_400;
    let stale = Freshness {
        fetched_at: Some(NOW),
        data_at: Some(NOW - 60),
        offline: true,
    };
    let sources = sources_at(&world(), &stale, later);
    assert!(for_path(&sources, PRISMA).is_empty(), "Baro left");
    assert!(
        sources
            .iter()
            .all(|(_, s)| !matches!(s, LiveSource::Invasion { .. }))
    );
    // The Circuit's week ended at the reset after the data was read.
    assert!(
        sources
            .iter()
            .all(|(_, s)| !matches!(s, LiveSource::Circuit { .. }))
    );
    // Varzia is still there for 30 days.
    assert!(sources.iter().any(|(_, s)| matches!(
        s,
        LiveSource::Vendor {
            vendor: Vendor::Varzia,
            ..
        }
    )));
}

#[test]
fn a_running_nightwave_season_is_a_source_without_items() {
    // The worldstate lists Nightwave's challenges, not Nora's offerings, so the season is a
    // source the catalog side attaches to items it knows Nora sells.
    let parsed = |w: &serde_json::Value| WorldState::parse(w.to_string().as_bytes()).unwrap();
    assert_eq!(
        nightwave_source(&parsed(&world()), NOW),
        Some(LiveSource::Nightwave {
            season: Some(18),
            until: Some(NOW + 86_400)
        })
    );
    let sources = sources_at(&world(), &fresh(), NOW);
    assert!(
        sources
            .iter()
            .all(|(_, s)| !matches!(s, LiveSource::Nightwave { .. }))
    );

    let mut w = world();
    w["nightwave"]["expiry"] = json!(iso(NOW - 1));
    assert_eq!(nightwave_source(&parsed(&w), NOW), None);
}

#[test]
fn ambiguous_circuit_names_give_no_source() {
    let mut w = world();
    w["duviriCycle"]["choices"][0]["choices"] = json!(["Trinity", "Excalibur"]);
    let sources = sources_at(&w, &fresh(), NOW);
    assert_eq!(catalog().paths_named("Trinity").len(), 2);
    assert!(for_path(&sources, TRINITY).is_empty());
    assert!(sources.iter().all(|(p, _)| !p.contains("TrinityDuplicate")));
    assert_eq!(for_path(&sources, EXCALIBUR.0).len(), 1);
}
