use app_core::AppCore;
use local_store::SnapshotMeta;
use serde_json::Value;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

/// The payload the Planner tab is built and tested against. Keeping the backend's JSON to its
/// shape is what lets the tab ship before the engines behind each section do.
const FIXTURE: &str = include_str!("../../../app/src/planner.fixture.json");

fn view_json(core: &AppCore) -> Value {
    serde_json::to_value(core.planner_view().expect("planner view")).expect("serialises")
}

fn source<'a>(view: &'a Value, id: &str) -> &'a Value {
    view["freshness"]
        .as_array()
        .expect("freshness rows")
        .iter()
        .find(|row| row["source"] == id)
        .unwrap_or_else(|| panic!("{id} has a freshness row"))
}

#[test]
fn a_fresh_core_plans_for_completion_and_marks_every_engine_unavailable() {
    let core = AppCore::in_memory().expect("in-memory core");
    let view = view_json(&core);

    assert_eq!(
        view["goals"],
        serde_json::json!([{ "id": 1, "goal": { "kind": "completion" }, "target_name": null }])
    );
    assert_eq!(
        view["settings"],
        serde_json::json!({ "sources": "everything", "scoring": "chance" })
    );
    for (section, list) in [
        ("sets", "sets"),
        ("relics", "relics"),
        ("relics", "farm"),
        ("refining", "relics"),
        ("routes", "items"),
        ("routes", "no_source"),
    ] {
        assert_eq!(view[section]["available"], false, "{section}");
        assert_eq!(
            view[section][list],
            serde_json::json!([]),
            "{section}.{list}"
        );
    }
    // Without F3's file nothing can write goals or settings, so the tab must not offer to.
    assert_eq!(view["goals_available"], false);
    // No trace count is known until the plan that reads it exists; zero would be a claim.
    assert_eq!(view["refining"]["traces_held"], Value::Null);
}

#[test]
fn freshness_lists_every_source_once_in_a_fixed_order() {
    let core = AppCore::in_memory().expect("in-memory core");
    let view = view_json(&core);
    let ids: Vec<&str> = view["freshness"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["source"].as_str().expect("source id"))
        .collect();
    assert_eq!(
        ids,
        [
            "inventory",
            "catalog",
            "public_export",
            "drop_tables",
            "prices",
            "market",
            "worldstate",
            "wiki"
        ]
    );
    // Without a sync the inventory row must not borrow a time from anywhere else.
    let inventory = source(&view, "inventory");
    assert_eq!(inventory["state"], "idle");
    assert_eq!(inventory["last_success"], Value::Null);
}

#[test]
fn inventory_freshness_is_the_time_the_saved_snapshot_was_observed() {
    let mut core = AppCore::in_memory().expect("in-memory core");
    let entry = InventoryEntry::new(
        CatalogItem::new(
            ItemId::new("/Lotus/Powersuits/Excalibur/Excalibur").expect("valid id"),
            "Excalibur",
            Category::Frame,
        )
        .expect("valid item"),
        1,
    );
    let meta = SnapshotMeta::fake("synced").expect("meta");
    let observed = meta.observed_at().unix_seconds().to_string();
    core.apply_inventory_snapshot(
        InventorySnapshot::coherent(vec![entry]).expect("coherent"),
        meta,
    )
    .expect("snapshot applies");

    let view = view_json(&core);
    let inventory = source(&view, "inventory");
    assert_eq!(inventory["state"], "ready");
    assert_eq!(inventory["last_success"], observed.as_str());
    // The catalog row is the one the Diagnostics page shows, not a second opinion.
    assert_eq!(
        source(&view, "catalog")["message"],
        "Item catalog has not loaded yet"
    );
}

/// Every object the backend emits has exactly the keys the fixture's object at the same place
/// has. Arrays are checked element by element against the fixture's first element, and tagged
/// unions against the fixture element with the same `kind`.
fn assert_same_shape(actual: &Value, expected: &Value, at: &str) {
    match (actual, expected) {
        (Value::Object(a), Value::Object(e)) => {
            let mut ak: Vec<_> = a.keys().collect();
            let mut ek: Vec<_> = e.keys().collect();
            ak.sort();
            ek.sort();
            assert_eq!(ak, ek, "keys at {at}");
            for (key, value) in a {
                let expected = &e[key];
                if !value.is_null() && !expected.is_null() {
                    assert_same_shape(value, expected, &format!("{at}.{key}"));
                }
            }
        }
        (Value::Array(a), Value::Array(e)) => {
            for (index, item) in a.iter().enumerate() {
                let model = e
                    .iter()
                    .find(|candidate| candidate.get("kind") == item.get("kind"))
                    .or_else(|| e.first())
                    .unwrap_or_else(|| panic!("fixture has no element at {at}"));
                assert_same_shape(item, model, &format!("{at}[{index}]"));
            }
        }
        (a, e) => assert_eq!(
            std::mem::discriminant(a),
            std::mem::discriminant(e),
            "type at {at}"
        ),
    }
}

#[test]
fn the_backend_payload_has_the_fixture_shape_the_tab_is_tested_against() {
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture parses");
    let core = AppCore::in_memory().expect("in-memory core");
    assert_same_shape(&view_json(&core), &fixture, "view");
}
