mod common;

use app_core::AppCore;
use common::{FIXTURE, assert_same_shape};
use local_store::SnapshotMeta;
use serde_json::Value;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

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
        serde_json::json!({ "sources": "everything", "scoring": "chance", "economy": "both" })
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

/// The shell owns the caches behind some rows (the worldstate, the item data) and states them
/// itself; the row keeps its place.
#[test]
fn the_shell_can_state_a_source_it_owns() {
    use app_core::{BackendHealth, SourceId};
    let core = AppCore::in_memory().expect("in-memory core");
    let mut view = core.planner_view().expect("planner view");
    let before = serde_json::to_value(&view).expect("serialises");
    assert_eq!(source(&before, "worldstate")["state"], "idle");

    view.set_source(
        SourceId::Worldstate,
        BackendHealth::ready("Live worldstate", Some("1796596127".to_owned())).expect("health"),
    );
    let after = serde_json::to_value(&view).expect("serialises");
    let row = source(&after, "worldstate");
    assert_eq!(
        (&row["state"], &row["last_success"]),
        (&Value::from("ready"), &Value::from("1796596127"))
    );
    let ids = |view: &Value| -> Vec<String> {
        view["freshness"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| row["source"].to_string())
            .collect()
    };
    assert_eq!(ids(&before), ids(&after));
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
            "planner",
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

#[test]
fn the_backend_payload_has_the_fixture_shape_the_tab_is_tested_against() {
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture parses");
    let core = AppCore::in_memory().expect("in-memory core");
    assert_same_shape(&view_json(&core), &fixture, "view");
}

fn open_planner(dir: &std::path::Path) -> AppCore {
    let mut core = AppCore::in_memory().expect("in-memory core");
    core.open_planner(dir).expect("planner file opens");
    core
}

#[test]
fn planner_item_edits_survive_restart_and_can_be_removed_independently() {
    let dir = tempfile::tempdir().unwrap();
    let path = "/Lotus/Weapons/Test/Blade";
    let mut core = open_planner(dir.path());
    let mut edit = |json| {
        core.edit_planner_item(serde_json::from_value(json).unwrap(), 100)
            .unwrap();
    };
    edit(serde_json::json!({"kind":"visibility", "path":path, "hidden":true}));
    edit(serde_json::json!({"kind":"count", "path":path, "field":"owned", "count":0}));
    edit(serde_json::json!({"kind":"count", "path":path, "field":"building", "count":2}));
    drop(core);

    let mut core = open_planner(dir.path());
    let settings =
        |core: &AppCore| serde_json::to_value(core.planner_item_settings().unwrap()).unwrap();
    assert_eq!(settings(&core)["hidden"], serde_json::json!([path]));
    assert_eq!(
        settings(&core)["corrections"],
        serde_json::json!([
            {"path":path, "field":"building", "count":2}, {"path":path, "field":"owned", "count":0}
        ])
    );
    core.edit_planner_item(
        serde_json::from_value(
            serde_json::json!({"kind":"count", "path":path, "field":"owned", "count":null}),
        )
        .unwrap(),
        101,
    )
    .unwrap();
    assert_eq!(settings(&core)["corrections"].as_array().unwrap().len(), 1);
    assert_eq!(settings(&core)["hidden"], serde_json::json!([path]));
    assert!(!dir.path().join("tennoscope.sqlite3").exists());
}

#[test]
fn a_goal_added_through_the_tab_survives_reopening_the_planner_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    {
        let mut core = open_planner(dir.path());
        assert_eq!(view_json(&core)["goals_available"], true);
        let goal = serde_json::from_value(
            serde_json::json!({ "kind": "next_of_type", "gear": "primary" }),
        )
        .expect("tab's goal shape");
        core.add_planner_goal(goal).expect("goal added");
        let target = serde_json::from_value(
            serde_json::json!({ "kind": "target", "item": "/Lotus/Weapons/Tenno/Bows/Paracesis" }),
        )
        .expect("tab's goal shape");
        let view = serde_json::to_value(core.add_planner_goal(target).expect("goal added"))
            .expect("serialises");
        let new_id = view["goals"][2]["id"].clone();
        // The tab moves a goal by id to a list index; first means it plans for it first.
        core.move_planner_goal(serde_json::from_value(new_id).expect("id"), 0)
            .expect("goal moved");
        core.set_planner_sources(
            serde_json::from_value(serde_json::json!("relics_only")).expect("sources"),
        )
        .expect("sources saved");
    }
    let view = view_json(&open_planner(dir.path()));
    let kinds: Vec<&str> = view["goals"]
        .as_array()
        .expect("goals")
        .iter()
        .map(|entry| entry["goal"]["kind"].as_str().expect("kind"))
        .collect();
    assert_eq!(kinds, ["target", "completion", "next_of_type"]);
    assert_eq!(
        view["goals"][0]["goal"]["item"],
        "/Lotus/Weapons/Tenno/Bows/Paracesis"
    );
    assert_eq!(view["settings"]["sources"], "relics_only");
}

#[test]
fn the_last_goal_is_refused_with_a_message_the_tab_can_show() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut core = open_planner(dir.path());
    let id = serde_json::from_value(view_json(&core)["goals"][0]["id"].clone()).expect("id");
    let error = core
        .remove_planner_goal(id)
        .expect_err("the plan always has a goal");
    assert_eq!(error.to_string(), "the goal list needs at least one goal");
    assert_eq!(
        view_json(&core)["goals"].as_array().expect("goals").len(),
        1
    );
}

#[test]
fn without_the_planner_file_a_goal_change_fails_instead_of_pretending() {
    let mut core = AppCore::in_memory().expect("in-memory core");
    let goal = serde_json::from_value(serde_json::json!({ "kind": "completion" })).expect("goal");
    assert!(core.add_planner_goal(goal).is_err());
}

// ---- F6: routes ------------------------------------------------------------------------------

const AXI_A5_RADIANT: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBPlatinum";
const AKVASTO_PRIME_LINK: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink";

/// F1's cut fixture tables, DE's recipes and the drop tables included.
fn fixture_graph() -> std::sync::Arc<item_graph::ItemGraph> {
    let read = |name: &str| {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../item-graph/tests/fixtures")
                .join(name),
        )
        .expect("fixture")
    };
    std::sync::Arc::new(
        item_graph::ItemGraph::from_exports(item_graph::Exports {
            catalog: &read("fixture-catalog.json"),
            relics: &read("fixture-relics.json"),
            recipes: Some(&read("fixture-recipes.json")),
            drop_tables: Some(&read("fixture-drop-tables.json")),
        })
        .expect("graph"),
    )
}

fn relics(radiant_a5: u32) -> InventorySnapshot {
    InventorySnapshot::coherent(vec![InventoryEntry::new(
        CatalogItem::new(
            ItemId::new(AXI_A5_RADIANT).expect("id"),
            "Axi A5 Radiant",
            Category::Relic,
        )
        .expect("item"),
        radiant_a5,
    )])
    .expect("coherent")
}

/// A planner file holding one sync with one Radiant Axi A5, and F1's fixture graph.
fn planned(dir: &std::path::Path) -> AppCore {
    let mut core = open_planner(dir);
    let meta = SnapshotMeta::fake("synced").expect("meta");
    record(
        &mut core,
        &meta,
        &relics(1),
        &app_core::planner_state::AccountRecord::default(),
    )
    .expect("recorded");
    core.set_item_graph(fixture_graph());
    core
}

#[test]
fn routes_cover_every_need_with_the_fixture_shape() {
    let dir = tempfile::tempdir().expect("dir");
    let core = planned(dir.path());
    let view = view_json(&core);
    let routes = &view["routes"];
    assert_eq!(routes["available"], true);
    assert_eq!(routes["hidden_by_sources"], 0);
    let listed: std::collections::BTreeSet<&str> = routes["items"]
        .as_array()
        .expect("items")
        .iter()
        .chain(routes["no_source"].as_array().expect("no_source"))
        .map(|item| item["path"].as_str().expect("path"))
        .collect();
    // Every part group F4 says is missing and every resource it is short of has a route or is
    // named as sourceless.
    let inputs = core.plan_inputs().expect("inputs");
    let needs: Vec<String> = inputs
        .sets
        .needs()
        .into_iter()
        .map(|need| need.path)
        .chain(
            inputs
                .sets
                .resource_shortfall_all()
                .into_iter()
                .map(|short| short.path),
        )
        .collect();
    assert!(!needs.is_empty());
    for path in &needs {
        assert!(
            listed.contains(path.as_str()),
            "{path} is neither routed nor sourceless"
        );
    }
    assert_eq!(listed.len(), needs.len());

    // Each route has the keys of a fixture route of its kind, wherever in the fixture that is
    // (the shape check pairs an item's routes with the fixture's first item only).
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture parses");
    let models: Vec<&Value> = fixture["routes"]["items"]
        .as_array()
        .expect("fixture items")
        .iter()
        .flat_map(|item| item["routes"].as_array().expect("fixture routes"))
        .collect();
    let mut kinds = std::collections::BTreeSet::new();
    for (index, item) in routes["items"]
        .as_array()
        .expect("items")
        .iter()
        .enumerate()
    {
        for route in item["routes"].as_array().expect("routes") {
            let model = models
                .iter()
                .find(|model| model["kind"] == route["kind"])
                .unwrap_or_else(|| panic!("the fixture has no {} route", route["kind"]));
            assert_same_shape(route, model, &format!("routes.items[{index}]"));
            kinds.insert(route["kind"].as_str().expect("kind").to_owned());
        }
        let mut item = item.clone();
        item["routes"] = Value::Array(Vec::new());
        assert_same_shape(
            &item,
            &fixture["routes"]["items"][0],
            &format!("routes.items[{index}]"),
        );
    }
    // The fixture graph gives relic, farm, standing and craft routes at least.
    for kind in ["relic", "farm", "standing", "craft"] {
        assert!(kinds.contains(kind), "no {kind} route in {kinds:?}");
    }
}

#[test]
fn routes_read_relics_held_from_the_planner_file_not_the_old_store() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = planned(dir.path());
    // TennoScope's own store says seven; the planner reads only its own file, which says one.
    core.apply_inventory_snapshot(relics(7), SnapshotMeta::fake("legacy").expect("meta"))
        .expect("applies");
    let view = view_json(&core);
    let link = view["routes"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["path"] == AKVASTO_PRIME_LINK)
        .expect("Akvasto Prime Link is routed");
    let relic = link["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .find(|route| route["kind"] == "relic" && route["relic_name"] == "Axi A5")
        .expect("an Axi A5 route");
    assert_eq!(relic["refinement"], "radiant");
    assert_eq!(relic["held"], 1);
}

fn vendor_routes(core: &AppCore, path: &str) -> Vec<Value> {
    view_json(core)["routes"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["path"] == path)
        .expect("the part is routed")["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .filter(|route| route["kind"] == "vendor")
        .cloned()
        .collect()
}

/// Found by the audit: the routes were always planned with an empty stock list, so Baro and
/// Varzia never appeared however often the worldstate named them.
#[test]
fn a_vendor_in_the_worldstate_becomes_a_route_while_in_stock() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = planned(dir.path());
    assert!(vendor_routes(&core, AKVASTO_PRIME_LINK).is_empty());

    let offer = |vendor, currency, cost, credits| now_feed::Offer {
        item: AKVASTO_PRIME_LINK.to_owned(),
        vendor,
        currency,
        cost,
        credits,
        until: Some(1_796_800_000),
    };
    core.set_vendor_stock(vec![
        offer(
            now_feed::Vendor::Baro,
            now_feed::Currency::Ducats,
            350,
            Some(110_000),
        ),
        offer(
            now_feed::Vendor::Varzia,
            now_feed::Currency::RegalAya,
            3,
            None,
        ),
    ]);
    let routes = vendor_routes(&core, AKVASTO_PRIME_LINK);
    let line = |route: &Value| {
        (
            route["vendor"].as_str().expect("vendor").to_owned(),
            route["currency_name"]
                .as_str()
                .expect("currency")
                .to_owned(),
            route["cost"].as_u64().expect("cost"),
            route["credits"].as_u64(),
            route["until"].as_i64(),
        )
    };
    let mut lines: Vec<_> = routes.iter().map(line).collect();
    lines.sort();
    assert_eq!(
        lines,
        [
            (
                "Baro Ki'Teer".to_owned(),
                "Orokin Ducats".to_owned(),
                350,
                Some(110_000),
                Some(1_796_800_000)
            ),
            (
                "Varzia".to_owned(),
                "Regal Aya".to_owned(),
                3,
                None,
                Some(1_796_800_000)
            ),
        ]
    );

    // The vendor left: the next worldstate names no offer, and the route goes with it.
    core.set_vendor_stock(Vec::new());
    assert!(vendor_routes(&core, AKVASTO_PRIME_LINK).is_empty());
}

const VASTO_PRIME_BLUEPRINT: &str = "/Lotus/Types/Recipes/Weapons/VastoPrimeBlueprint";

#[test]
fn the_economy_buy_list_uses_fresh_whole_lots() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = planned(dir.path());
    core.set_buy_plat_per_run(Some(100.0)).unwrap();
    let mut quotes = economy::MarketQuoteCache::default();
    let now = 1_796_600_000;
    quotes.insert_offers(
        VASTO_PRIME_BLUEPRINT,
        vec![economy::LotOffer {
            platinum: 14,
            per_trade: 2,
            quantity: 2,
        }],
        now,
    );
    let view = |time| {
        serde_json::to_value(core.planner_economy_view(&[], &quotes, time).unwrap()).unwrap()
    };
    let fresh = view(now);
    let rows = fresh["buy"].as_array().expect("buy list");
    let row = rows
        .iter()
        .find(|row| row["path"] == VASTO_PRIME_BLUEPRINT)
        .expect("priced need");
    assert_eq!(row["count"], 2);
    assert_eq!(row["price"], 14.0);
    assert_eq!(row["verdict"], "buy");
    assert_eq!(row["estimate"], false);
    assert!(row["farm_runs"].as_f64().unwrap() > 1.0);
    assert!(
        view(now + 3601)["buy"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["path"] != VASTO_PRIME_BLUEPRINT || row["estimate"] == true)
    );
    core.set_buy_plat_per_run(Some(0.0)).unwrap();
    let farm = serde_json::to_value(core.planner_economy_view(&[], &quotes, now).unwrap()).unwrap();
    let row = farm["buy"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["path"] == VASTO_PRIME_BLUEPRINT)
        .unwrap();
    assert_eq!(row["verdict"], "farm");
}

fn live_total(core: &AppCore, path: &str) -> Option<u64> {
    view_json(core)["routes"]["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["path"] == path)
        .expect("the part is routed")["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .find(|route| route["kind"] == "buy")
        .and_then(|route| route["total_live"].as_u64())
}

/// Found by the audit: the routes were always planned with no live orders, so "Buy" never showed
/// what warframe.market's sellers ask right now.
#[test]
fn live_sell_orders_price_the_buy_route_for_the_copies_still_needed() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = planned(dir.path());
    assert_eq!(live_total(&core, AKVASTO_PRIME_LINK), None);
    assert_eq!(live_total(&core, VASTO_PRIME_BLUEPRINT), None);

    // A lot of two for 14p, one copy for 9p and three single copies at 12p.
    let lots = vec![
        economy::LotOffer {
            platinum: 14,
            per_trade: 2,
            quantity: 2,
        },
        economy::LotOffer {
            platinum: 9,
            per_trade: 1,
            quantity: 1,
        },
        economy::LotOffer {
            platinum: 12,
            per_trade: 1,
            quantity: 3,
        },
    ];
    core.set_live_offers(
        [AKVASTO_PRIME_LINK, VASTO_PRIME_BLUEPRINT]
            .into_iter()
            .map(|path| (path.to_owned(), lots.clone()))
            .collect(),
    );
    // One link is missing: the single copy at 9p, not half the lot of two (7p nobody sells at).
    assert_eq!(live_total(&core, AKVASTO_PRIME_LINK), Some(9));
    // Two Vasto Prime blueprints are missing: the lot of two at 14p beats 9p + 12p.
    assert_eq!(live_total(&core, VASTO_PRIME_BLUEPRINT), Some(14));

    // Orders that cannot supply the count are not a price for it.
    core.set_live_offers(
        [(
            VASTO_PRIME_BLUEPRINT.to_owned(),
            vec![economy::LotOffer {
                platinum: 9,
                per_trade: 1,
                quantity: 1,
            }],
        )]
        .into_iter()
        .collect(),
    );
    assert_eq!(live_total(&core, VASTO_PRIME_BLUEPRINT), None);
    assert_eq!(live_total(&core, AKVASTO_PRIME_LINK), None);
}

/// The shell asks warframe.market about these: every missing part and short resource, once.
#[test]
fn the_paths_to_price_are_the_needs_of_the_plan() {
    let dir = tempfile::tempdir().expect("dir");
    let core = planned(dir.path());
    let paths = core.market_need_paths();
    assert!(paths.iter().any(|path| path == AKVASTO_PRIME_LINK));
    assert!(paths.iter().any(|path| path == VASTO_PRIME_BLUEPRINT));
    let unique: std::collections::BTreeSet<&String> = paths.iter().collect();
    assert_eq!(unique.len(), paths.len());
    assert!(
        AppCore::in_memory()
            .expect("core")
            .market_need_paths()
            .is_empty()
    );
}

#[test]
fn the_wiki_row_reports_the_local_cache() {
    let mut core = AppCore::in_memory().expect("core");
    assert_eq!(source(&view_json(&core), "wiki")["state"], "idle");
    let mut cache = source_planner::wiki::WikiCache::default();
    cache.insert(
        "Some Item".to_owned(),
        source_planner::wiki::WikiEntry {
            text: "Synthetic acquisition text.".to_owned(),
            url: "https://wiki.warframe.com/w/Some_Item".to_owned(),
            fetched: 1_796_000_000,
            version: 1,
        },
    );
    core.set_wiki_cache(cache);
    let view = view_json(&core);
    let wiki = source(&view, "wiki");
    assert_eq!(wiki["state"], "ready");
    assert_eq!(wiki["last_success"], "1796000000");
    assert!(
        wiki["message"]
            .as_str()
            .expect("message")
            .contains("wiki.warframe.com")
    );
}

#[test]
fn cached_wiki_acquisition_reaches_a_missing_mod_with_its_credit() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = planned(dir.path());
    core.set_item_graph(std::sync::Arc::new(item_graph::ItemGraph::from_exports(item_graph::Exports {
        catalog: br#"[
          {"uniqueName":"/Lotus/Upgrades/Mods/Rifle/TestMod","name":"Test Mod","category":"Mods","type":"Primary Mod"},
          {"uniqueName":"/Lotus/Upgrades/Mods/Rifle/TestDrop","name":"Test Drop","category":"Mods","type":"Primary Mod","drops":[{"location":"Test Enemy","chance":0.1}]},
          {"uniqueName":"/Lotus/Upgrades/Mods/Rifle/TestTwinA","name":"Test Twin","category":"Mods","type":"Primary Mod"},
          {"uniqueName":"/Lotus/Upgrades/Mods/Rifle/TestTwinB","name":"Test Twin","category":"Mods","type":"Primary Mod"}
        ]"#,
        relics: b"[]", recipes: None, drop_tables: None,
    }).unwrap()));
    assert_eq!(core.wiki_candidates(true), [("Test Mod".to_owned(), None)]);
    let mut cache = source_planner::wiki::WikiCache::default();
    cache.insert(
        "Test Mod".to_owned(),
        source_planner::wiki::WikiEntry {
            text: "Found in the synthetic test vault.".to_owned(),
            url: "https://wiki.warframe.com/w/Test_Mod".to_owned(),
            fetched: 1_796_000_000,
            version: source_planner::wiki::CLEAN_VERSION,
        },
    );
    cache.save(dir.path()).unwrap();
    core.set_wiki_cache(source_planner::wiki::WikiCache::load(dir.path()));
    let view = view_json(&core);
    let card = view["mods"]["missing"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["name"] == "Test Mod")
        .unwrap();
    assert_eq!(card["summary"], "Found in the synthetic test vault.");
    assert_eq!(card["wiki_url"], "https://wiki.warframe.com/w/Test_Mod");
}

#[test]
fn standing_comes_from_the_account_fields_in_the_planner_file() {
    let standing_held = |core: &AppCore| -> Vec<Value> {
        view_json(core)["routes"]["items"]
            .as_array()
            .expect("items")
            .iter()
            .flat_map(|item| item["routes"].as_array().expect("routes").clone())
            .filter(|route| route["kind"] == "standing")
            .map(|route| route["held_standing"].clone())
            .collect()
    };
    // A sync without the account section: standing is unknown, not zero.
    let dir = tempfile::tempdir().expect("dir");
    let core = planned(dir.path());
    let unknown = standing_held(&core);
    assert!(!unknown.is_empty());
    assert!(unknown.iter().all(Value::is_null), "{unknown:?}");

    // The same sync with F2's account fields: every syndicate at 4,321 standing.
    let dir = tempfile::tempdir().expect("dir");
    let mut core = open_planner(dir.path());
    let tags = [
        "SteelMeridianSyndicate",
        "ArbitersSyndicate",
        "CephalonSudaSyndicate",
        "PerrinSyndicate",
        "RedVeilSyndicate",
        "NewLokaSyndicate",
        "LibrarySyndicate",
        "ConclaveSyndicate",
        "CetusSyndicate",
        "QuillsSyndicate",
        "SolarisSyndicate",
        "VoxSyndicate",
        "VentKidsSyndicate",
        "EntratiSyndicate",
        "NecraloidSyndicate",
        "ZarimanSyndicate",
        "KahlSyndicate",
        "EntratiLabSyndicate",
        "HexSyndicate",
    ];
    let account = app_core::planner_state::AccountRecord {
        syndicates: Some(
            tags.iter()
                .map(|tag| app_core::planner_state::Standing {
                    tag: (*tag).to_owned(),
                    standing: 4_321,
                    title: Some(2),
                })
                .collect(),
        ),
        ..Default::default()
    };
    record(
        &mut core,
        &SnapshotMeta::fake("synced").expect("meta"),
        &relics(1),
        &account,
    )
    .expect("recorded");
    core.set_item_graph(fixture_graph());
    let held = standing_held(&core);
    assert_eq!(held.len(), unknown.len());
    assert!(held.iter().all(|s| *s == 4_321), "{held:?}");
}

/// Stores a sync with a chosen account record in the planner file, the row F7's spine writes
/// after TennoScope's commit, so a test controls the account fields directly.
fn record(
    core: &mut AppCore,
    meta: &SnapshotMeta,
    inventory: &InventorySnapshot,
    account: &app_core::planner_state::AccountRecord,
) -> Result<app_core::planner_state::Recorded, app_core::planner_state::PlannerError> {
    core.planner_mut()
        .expect("planner file")
        .record_sync(&app_core::planner_state::SyncRecord {
            sync_id: app_core::planner_state::SyncId::fresh(),
            audit_rowid: None,
            meta,
            inventory,
            account,
        })
}
