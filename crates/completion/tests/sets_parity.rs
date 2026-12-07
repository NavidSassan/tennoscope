//! Parity with Navid's sets.py on the recorded DB copy (`expected-sets.json`, cut by
//! `fixtures/cut_fixtures.py`). Where the spec and sets.py disagree the spec wins, and each such
//! row is named here and in docs/companion/STATUS.md.

mod common;

use completion::{Filter, Gear, State};
use serde_json::Value;

/// Items whose blueprint lives outside `/Lotus/Types/Recipes/` (Dojo research, Entrati, Solaris,
/// Necraloid…). sets.py doesn't count such a blueprint as a part, so it never lists the item;
/// F4 counts every blueprint, which the spec needs for "parts count as owned". All are 1/1
/// except Twin Krohkur, whose other part is Krohkur. Ekwana Jai and Vargeet Ii Jai are K-Drive
/// and Moa parts the catalog files under Pets.
const EXTRA_DEFAULT: [&str; 6] = [
    "Caustacyst",
    "Ekwana Jai",
    "Kesheg",
    "Mios",
    "Twin Krohkur",
    "Vargeet Ii Jai",
];
const EXTRA_FINISHED: [&str; 2] = ["Dera", "Stubba"];

fn expected(file: &str) -> Vec<Value> {
    let doc: Value =
        serde_json::from_slice(&std::fs::read(common::fixture("expected-sets.json")).unwrap())
            .unwrap();
    doc[file].as_array().unwrap().clone()
}

fn without(rows: Vec<Value>, names: &[&str]) -> Vec<Value> {
    rows.into_iter()
        .filter(|row| !names.contains(&row["name"].as_str().unwrap()))
        .collect()
}

#[test]
fn default_listing_matches_sets_txt() {
    let report = completion::sets(&common::graph(), &common::holdings());
    let ours: Vec<Value> = report
        .listed(&Filter::default())
        .map(common::sets_py_row)
        .collect();
    common::assert_rows(&without(ours, &EXTRA_DEFAULT), &expected("sets.txt"));
}

#[test]
fn finished_listing_matches_sets_all_txt() {
    let report = completion::sets(&common::graph(), &common::holdings());
    let filter = Filter {
        finished: true,
        ..Filter::default()
    };
    let ours: Vec<Value> = report.listed(&filter).map(common::sets_py_row).collect();
    let extra: Vec<&str> = EXTRA_DEFAULT.into_iter().chain(EXTRA_FINISHED).collect();
    common::assert_rows(&without(ours, &extra), &expected("sets-all.txt"));
}

#[test]
fn dojo_blueprints_count_as_parts() {
    let report = completion::sets(&common::graph(), &common::holdings());
    let rows: Vec<Value> = report
        .listed(&Filter::default())
        .map(common::sets_py_row)
        .filter(|row| EXTRA_DEFAULT.contains(&row["name"].as_str().unwrap()))
        .collect();
    let names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "Caustacyst",
            "Ekwana Jai",
            "Kesheg",
            "Mios",
            "Vargeet Ii Jai",
            "Twin Krohkur"
        ]
    );
    let mios = &rows[3];
    assert_eq!(mios["parts"], "1/1");
    assert_eq!(
        mios["missing_ingredients"],
        serde_json::json!(["Mutagen Mass x1"])
    );
    let krohkur = &rows[5];
    assert_eq!(krohkur["parts"], "2/3");
    assert_eq!(krohkur["missing_parts"], serde_json::json!(["Krohkur"]));
}

/// sets.py's `--only` and `--types` on the same listing.
#[test]
fn prime_and_type_filters() {
    let report = completion::sets(&common::graph(), &common::holdings());
    let all = expected("sets.txt");
    let names = |filter: Filter| -> Vec<String> {
        without(
            report.listed(&filter).map(common::sets_py_row).collect(),
            &EXTRA_DEFAULT,
        )
        .into_iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
    };
    let want = |keep: &dyn Fn(&Value) -> bool| -> Vec<String> {
        all.iter()
            .filter(|row| keep(row))
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let prime = |row: &Value| row["name"].as_str().unwrap().ends_with(" Prime");

    let only_prime = names(Filter {
        prime: Some(true),
        ..Filter::default()
    });
    assert_eq!(only_prime, want(&prime));
    let non_prime = names(Filter {
        prime: Some(false),
        ..Filter::default()
    });
    assert_eq!(non_prime, want(&|row| !prime(row)));

    let archwing_class = names(Filter {
        gear: [Gear::Archgun, Gear::Archmelee].into(),
        ..Filter::default()
    });
    assert_eq!(
        archwing_class,
        want(&|row| matches!(row["type"].as_str(), Some("Arch-Gun" | "Arch-Melee")))
    );
    assert!(!archwing_class.is_empty());
}

/// sets.py hides `misc` unless asked; the spec lists it as a type, so it is one filter away.
#[test]
fn misc_is_opt_in() {
    let report = completion::sets(&common::graph(), &common::holdings());
    assert!(
        report
            .listed(&Filter::default())
            .all(|s| s.gear != Gear::Misc)
    );
    let misc: Vec<&str> = report
        .listed(&Filter {
            gear: [Gear::Misc].into(),
            ..Filter::default()
        })
        .map(|s| s.name.as_str())
        .collect();
    assert!(
        misc.contains(&"Kavat Incubator Upgrade Segment"),
        "{misc:?}"
    );
}

/// State follows part progress, listing follows Navid's rule: an ingredient weapon held makes
/// Akvasto Prime (Vasto Prime held) and Knux (Furax held) SomeParts, as
/// plan.py counts them started, but sets.py doesn't list them.
#[test]
fn ingredient_weapon_progress_is_some_parts_but_not_listed() {
    let report = completion::sets(&common::graph(), &common::holdings());
    for (name, held, needed) in [("Akvasto Prime", 1, 4), ("Knux", 1, 2)] {
        let set = report.sets.iter().find(|s| s.name == name).unwrap();
        assert_eq!(
            (set.state, set.started, set.parts_held, set.parts_needed),
            (State::SomeParts, false, held, needed),
            "{name}"
        );
        let finished = Filter {
            finished: true,
            ..Filter::default()
        };
        assert!(report.listed(&finished).all(|s| s.name != name), "{name}");
    }
}
