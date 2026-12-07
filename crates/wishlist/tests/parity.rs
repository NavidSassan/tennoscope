//! G4 parity with Dominik's plan.py: the expected plat per run (`ev` in relic_score, plan.py:720)
//! at Intact and Radiant, on a sample of real relics, prices and ducats from the eyes bundle.
//! The fixture is cut by tests/fixtures/cut_fixture.py; plan.py keys prices by name, this crate by
//! path, so a match also shows the name-to-path join loses nothing.

use std::collections::HashMap;

use serde::Deserialize;
use wishlist::{Economy, Relic, Reward, Values, run_value};

#[derive(Deserialize)]
struct Fixture {
    relics: Vec<FixtureRelic>,
    prices: HashMap<String, f64>,
    ducats: HashMap<String, u32>,
}

#[derive(Deserialize)]
struct FixtureRelic {
    path: String,
    name: String,
    vaulted: bool,
    rewards: Vec<FixtureReward>,
    ev_intact: f64,
    ev_radiant: f64,
}

#[derive(Deserialize)]
struct FixtureReward {
    name: String,
    path: Option<String>,
    intact: f64,
    radiant: f64,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("fixtures/relic-values.json")).unwrap()
}

fn relic(r: &FixtureRelic) -> Relic {
    Relic {
        path: r.path.clone(),
        name: r.name.clone(),
        vaulted: r.vaulted,
        locations: Vec::new(),
        rewards: r
            .rewards
            .iter()
            .map(|w| Reward {
                path: w.path.clone(),
                name: w.name.clone(),
                // plan.py only reads Intact and Radiant; the middle two don't enter the parity.
                chances: [w.intact, 0.0, 0.0, w.radiant],
            })
            .collect(),
    }
}

#[test]
fn expected_plat_matches_plan_py() {
    let fx = fixture();
    assert!(
        fx.relics.len() >= 30,
        "the sample shrank to {}",
        fx.relics.len()
    );
    let values = Values {
        prices: &fx.prices,
        ducats: &fx.ducats,
        economy: Economy::Platinum,
    };
    let mut priced = 0;
    for r in &fx.relics {
        let rv = run_value(&relic(r), &values);
        assert!(
            (rv.plat[0] - r.ev_intact).abs() < 1e-9,
            "{} Intact: {} vs plan.py {}",
            r.name,
            rv.plat[0],
            r.ev_intact
        );
        assert!(
            (rv.plat[3] - r.ev_radiant).abs() < 1e-9,
            "{} Radiant: {} vs plan.py {}",
            r.name,
            rv.plat[3],
            r.ev_radiant
        );
        assert_eq!(rv.value, rv.plat);
        priced += usize::from(r.ev_intact > 0.0);
    }
    // Guards against a fixture where every price failed to join and 0 == 0 everywhere.
    assert!(priced >= 30, "only {priced} relics carry a price");
}

#[test]
fn ducat_mode_values_every_real_prime_part() {
    // Every resolved Prime part in the sample has ducats; Baro mode must never value a run at 0.
    let fx = fixture();
    let values = Values {
        prices: &fx.prices,
        ducats: &fx.ducats,
        economy: Economy::Ducats,
    };
    for r in &fx.relics {
        let rv = run_value(&relic(r), &values);
        assert!(rv.ducats[0] > 0.0, "{} pays no ducats", r.name);
        assert_eq!(rv.value, rv.ducats);
    }
}
