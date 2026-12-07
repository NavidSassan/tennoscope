use std::collections::{BTreeMap, HashMap};

use economy::{EconomyMode, Holding, SellList, Verdict, sell_list};
use serde::Deserialize;

#[derive(Deserialize)]
struct Fixture {
    holdings: Vec<FixtureHolding>,
    reserved: BTreeMap<String, u32>,
    ducats: HashMap<String, u32>,
    prices: HashMap<String, u32>,
    expected: Vec<Expected>,
}

#[derive(Deserialize)]
struct FixtureHolding {
    path: String,
    name: String,
    quantity: u32,
}

#[derive(Debug, Deserialize, PartialEq)]
struct Expected {
    name: String,
    spare: u32,
    plat: Option<u32>,
    ducats: Option<u32>,
    verdict: String,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("fixtures/sell_plan_py.json")).expect("fixture parses")
}

fn run(fixture: &Fixture, mode: EconomyMode) -> SellList {
    let holdings: Vec<Holding> = fixture
        .holdings
        .iter()
        .map(|h| Holding {
            path: h.path.clone(),
            name: h.name.clone(),
            quantity: h.quantity,
        })
        .collect();
    sell_list(
        &holdings,
        &fixture.reserved,
        &|path| fixture.ducats.get(path).copied(),
        &|holding| fixture.prices.get(&holding.name).copied(),
        mode,
    )
}

fn verdict_name(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Sell => "sell",
        Verdict::Ducats => "ducats",
    }
}

/// plan.py's sell list on the eyes database copy, row for row: 144 parts, 1,637p.
///
/// Ties on plat × spare are compared as a set, because plan.py breaks them by SQLite row order and
/// this crate by name; every other row must keep plan.py's place.
#[test]
fn both_mode_matches_plan_py_on_the_eyes_database() {
    let fixture = fixture();
    let list = run(&fixture, EconomyMode::Both);

    let actual: Vec<Expected> = list
        .rows
        .iter()
        .map(|row| Expected {
            name: row.name.clone(),
            spare: row.spare,
            plat: row.platinum,
            ducats: row.ducats,
            verdict: verdict_name(row.verdict).to_owned(),
        })
        .collect();
    assert_eq!(actual.len(), 144);
    assert_eq!(list.total_platinum, 1_637);

    let key = |row: &Expected| row.plat.unwrap_or(0) * row.spare;
    let group = |rows: &[Expected]| {
        let mut groups: BTreeMap<std::cmp::Reverse<u32>, Vec<String>> = BTreeMap::new();
        for row in rows {
            groups
                .entry(std::cmp::Reverse(key(row)))
                .or_default()
                .push(format!("{row:?}"));
        }
        for names in groups.values_mut() {
            names.sort();
        }
        groups
    };
    assert_eq!(group(&actual), group(&fixture.expected));
    assert!(actual.windows(2).all(|pair| key(&pair[0]) >= key(&pair[1])));
}

#[test]
fn ducats_at_exactly_ten_per_plat_go_to_baro_and_just_under_do_not() {
    let holdings = [
        holding("/Lotus/A", "A Prime Barrel", 1),
        holding("/Lotus/B", "B Prime Barrel", 1),
    ];
    let ducats = |path: &str| match path {
        "/Lotus/A" => Some(100),
        "/Lotus/B" => Some(99),
        _ => None,
    };
    let list = sell_list(
        &holdings,
        &BTreeMap::new(),
        &ducats,
        &|_| Some(10),
        EconomyMode::Both,
    );
    let verdicts: BTreeMap<_, _> = list
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.verdict))
        .collect();
    assert_eq!(verdicts["A Prime Barrel"], Verdict::Ducats);
    assert_eq!(verdicts["B Prime Barrel"], Verdict::Sell);
}

#[test]
fn reserved_copies_are_kept_and_only_the_rest_is_listed() {
    let holdings = [
        holding("/Lotus/Kept", "Kept Prime Blade", 2),
        holding("/Lotus/Spare", "Spare Prime Blade", 3),
        holding("/Lotus/Over", "Over Prime Blade", 1),
    ];
    let reserved = BTreeMap::from([
        ("/Lotus/Kept".to_owned(), 2),
        ("/Lotus/Spare".to_owned(), 1),
        // More reserved than held must not wrap around into a huge spare count.
        ("/Lotus/Over".to_owned(), 4),
    ]);
    let list = sell_list(
        &holdings,
        &reserved,
        &|_| Some(15),
        &|_| Some(5),
        EconomyMode::Both,
    );
    assert_eq!(list.rows.len(), 1);
    assert_eq!(list.rows[0].path, "/Lotus/Spare");
    assert_eq!(list.rows[0].spare, 2);
}

/// A held prime blueprint publishes no ducats under its own path in WFCD; plan.py reads them off
/// the built component's entry (`plan.py:774`). The component's own entry wins when both exist.
#[test]
fn a_blueprint_reads_its_ducats_from_the_component_it_builds() {
    let holdings = [
        holding(
            "/Lotus/Types/Recipes/WarframeRecipes/MagPrimeChassisBlueprint",
            "Mag Prime Chassis Blueprint",
            1,
        ),
        holding(
            "/Lotus/Types/Recipes/WarframeRecipes/OwnBlueprint",
            "Own Prime Blueprint",
            1,
        ),
    ];
    let ducats = |path: &str| match path {
        "/Lotus/Types/Recipes/WarframeRecipes/MagPrimeChassisComponent" => Some(45),
        "/Lotus/Types/Recipes/WarframeRecipes/OwnBlueprint" => Some(100),
        "/Lotus/Types/Recipes/WarframeRecipes/OwnComponent" => Some(15),
        _ => None,
    };
    let list = sell_list(
        &holdings,
        &BTreeMap::new(),
        &ducats,
        &|_| Some(8),
        EconomyMode::Both,
    );
    let ducats: BTreeMap<_, _> = list
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.ducats))
        .collect();
    assert_eq!(ducats["Mag Prime Chassis Blueprint"], Some(45));
    assert_eq!(ducats["Own Prime Blueprint"], Some(100));
}

/// G4 selectable: platinum mode sells whatever has a price, ducats mode sends whatever has ducats
/// to Baro and orders by ducats. An unpriced part still goes to the kiosk in platinum mode, and a
/// part with no ducat value still sells in ducats mode, because each is the only way to cash it.
#[test]
fn the_selected_currency_decides_each_verdict_and_the_order() {
    let holdings = [
        holding("/Lotus/Rich", "Rich Prime Barrel", 1),
        holding("/Lotus/Cheap", "Cheap Prime Barrel", 3),
        holding("/Lotus/Unpriced", "Unpriced Prime Barrel", 1),
        holding("/Lotus/NoDucats", "NoDucats Prime Barrel", 1),
    ];
    let ducats = |path: &str| match path {
        "/Lotus/Rich" => Some(15),
        "/Lotus/Cheap" => Some(100),
        "/Lotus/Unpriced" => Some(45),
        _ => None,
    };
    let price = |holding: &Holding| match holding.path.as_str() {
        "/Lotus/Rich" => Some(40),
        "/Lotus/Cheap" => Some(2),
        "/Lotus/NoDucats" => Some(7),
        _ => None,
    };

    let platinum = sell_list(
        &holdings,
        &BTreeMap::new(),
        &ducats,
        &price,
        EconomyMode::Platinum,
    );
    assert_eq!(
        summary(&platinum),
        [
            ("/Lotus/Rich", Verdict::Sell),
            ("/Lotus/NoDucats", Verdict::Sell),
            ("/Lotus/Cheap", Verdict::Sell),
            ("/Lotus/Unpriced", Verdict::Ducats),
        ]
    );

    let ducat_list = sell_list(
        &holdings,
        &BTreeMap::new(),
        &ducats,
        &price,
        EconomyMode::Ducats,
    );
    assert_eq!(
        summary(&ducat_list),
        [
            ("/Lotus/Cheap", Verdict::Ducats),
            ("/Lotus/Unpriced", Verdict::Ducats),
            ("/Lotus/Rich", Verdict::Ducats),
            ("/Lotus/NoDucats", Verdict::Sell),
        ]
    );
    // The totals say what following the list yields: plat from the sells, ducats from the rest.
    assert_eq!(ducat_list.yield_platinum, 7);
    assert_eq!(ducat_list.yield_ducats, 300 + 45 + 15);

    let both = sell_list(
        &holdings,
        &BTreeMap::new(),
        &ducats,
        &price,
        EconomyMode::Both,
    );
    assert_eq!(
        summary(&both),
        [
            ("/Lotus/Rich", Verdict::Sell),
            ("/Lotus/NoDucats", Verdict::Sell),
            ("/Lotus/Cheap", Verdict::Ducats),
            ("/Lotus/Unpriced", Verdict::Ducats),
        ]
    );
    assert_eq!(both.yield_platinum, 47);
    assert_eq!(both.yield_ducats, 345);
    assert_eq!(both.total_platinum, 40 + 6 + 7);
    assert_eq!(both.total_ducats, 15 + 300 + 45);
}

#[test]
fn the_list_serializes_in_snake_case_with_lowercase_verdicts() {
    let list = sell_list(
        &[holding("/Lotus/A", "A Prime Barrel", 2)],
        &BTreeMap::new(),
        &|_| Some(100),
        &|_| Some(5),
        EconomyMode::Both,
    );
    let json = serde_json::to_value(&list).unwrap();
    assert_eq!(json["mode"], "both");
    assert_eq!(json["rows"][0]["verdict"], "ducats");
    assert_eq!(json["rows"][0]["ducats_per_plat"], 20.0);
    assert_eq!(json["total_platinum"], 10);
}

fn holding(path: &str, name: &str, quantity: u32) -> Holding {
    Holding {
        path: path.to_owned(),
        name: name.to_owned(),
        quantity,
    }
}

fn summary(list: &SellList) -> Vec<(&str, Verdict)> {
    list.rows
        .iter()
        .map(|row| (row.path.as_str(), row.verdict))
        .collect()
}
