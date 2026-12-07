//! F8's planner inputs on F1's cut graph: a sync in, the feed's needs, relic values, holdings
//! and catalog out.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use app_core::AppCore;
use app_core::now_inputs::now_inputs;
use app_core::planner_state::{AccountRecord, Currencies};
use item_graph::{Exports, ItemGraph};
use local_store::{SnapshotInstant, SnapshotMeta};
use now_feed::{
    AYA_PATH, Catalog, DUCATS_PATH, Freshness, FreshnessState, Kind, Needs, WorldState, build_feed,
};
use overlay_contexts::cards::{CardKind, Director, RewardCard};
use overlay_contexts::eelog::LogContext;
use warframe_domain::{CatalogItem, Category, InventoryEntry, InventorySnapshot, ItemId};

const BRONCO: &str = "/Lotus/Weapons/Tenno/Pistol/BroncoPrime";
const BRONCO_BLUEPRINT: &str = "/Lotus/Types/Recipes/Weapons/BroncoPrimeBlueprint";
const BRONCO_BARREL: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/BroncoPrimeBarrel";
/// Built from two Bronco Primes; mastered here, so a second Bronco is not needed.
const AKBRONCO: &str = "/Lotus/Weapons/Tenno/Akimbo/PrimeAkimboShotGun";
const AKVASTO_LINK: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink";
const SHEEV: &str = "/Lotus/Weapons/Grineer/Melee/GrineerCombatKnife/GrineerCombatKnife";
const SHEEV_BLADE: &str = "/Lotus/Types/Recipes/Weapons/WeaponParts/GrineerCombatKnifeBlade";
/// Drops only Bronco Prime's barrel.
const AXI_C13: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionCitrinePrimeC";
/// Drops only Bronco Prime's blueprint.
const LITH_Q3: &str = "/Lotus/Types/Game/Projections/T1VoidProjectionStyanaxPrimeA";

fn fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../item-graph/tests/fixtures")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// F1's cut graph, with DE's recipes or, before they are first fetched, WFCD's alone.
fn graph(with_recipes: bool) -> Arc<ItemGraph> {
    let recipes = with_recipes.then(|| fixture("fixture-recipes.json"));
    let drop_tables = with_recipes.then(|| fixture("fixture-drop-tables.json"));
    Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &fixture("fixture-catalog.json"),
            relics: &fixture("fixture-relics.json"),
            recipes: recipes.as_deref(),
            drop_tables: drop_tables.as_deref(),
        })
        .unwrap(),
    )
}

fn entry(path: &str, category: Category, quantity: u32) -> InventoryEntry {
    InventoryEntry::new(
        CatalogItem::new(ItemId::new(path).expect("id"), path, category).expect("item"),
        quantity,
    )
}

/// A core with the planner file open in `dir`, `entries` recorded as its latest sync with Regal
/// Aya in the account fields, and F1's cut graph.
fn core(dir: &Path, entries: Vec<InventoryEntry>, regal_aya: Option<u64>) -> AppCore {
    core_on(graph(true), dir, entries, regal_aya)
}

fn core_on(
    graph: Arc<ItemGraph>,
    dir: &Path,
    entries: Vec<InventoryEntry>,
    regal_aya: Option<u64>,
) -> AppCore {
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir).expect("planner");
    let account = AccountRecord {
        currencies: Currencies {
            regal_aya,
            ..Currencies::default()
        },
        ..AccountRecord::default()
    };
    record(
        &mut core,
        &SnapshotMeta::fake("synced").expect("meta"),
        &InventorySnapshot::coherent(entries).expect("coherent"),
        &account,
    )
    .expect("recorded");
    core.set_item_graph(graph);
    core
}

/// Bronco Prime started (barrel held), Akbronco Prime and Sheev mastered, two Axi C13 Intact and one Lith Q3
/// Radiant, some Aya and ducats.
fn account() -> Vec<InventoryEntry> {
    vec![
        entry(BRONCO_BARREL, Category::PrimePart, 1),
        entry(AKBRONCO, Category::Weapon, 1).with_mastered(true),
        entry(SHEEV, Category::Weapon, 1).with_mastered(true),
        entry(&format!("{AXI_C13}Bronze"), Category::Relic, 2),
        entry(&format!("{LITH_Q3}Platinum"), Category::Relic, 1),
        entry(AYA_PATH, Category::Resource, 7),
        entry(DUCATS_PATH, Category::Resource, 120),
    ]
}

#[test]
fn a_sync_becomes_the_feeds_needs_relic_values_and_holdings() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = core(dir.path(), account(), Some(3))
        .plan_inputs()
        .expect("plan");
    let inputs = now_inputs(&plan);

    // The blueprint is still needed, for Bronco Prime; the held barrel and mastered Sheev are not.
    let blueprint = inputs
        .needs
        .get(BRONCO_BLUEPRINT)
        .expect("Bronco Prime's blueprint is needed");
    assert_eq!(blueprint.name, "Bronco Prime Blueprint");
    assert_eq!(
        blueprint.item.as_ref().map(|item| item.path.as_str()),
        Some(BRONCO)
    );
    assert!(blueprint.weight > 0.0);
    assert!(inputs.needs.get(BRONCO_BARREL).is_none(), "barrel is held");
    assert!(inputs.needs.get(SHEEV_BLADE).is_none(), "Sheev is mastered");

    // Axi C13 drops only the held barrel, so only Lith Q3 is worth cracking, at the Radiant held.
    let relics: Vec<(&str, &str, &[String])> = inputs
        .relics
        .iter()
        .map(|relic| {
            (
                relic.name.as_str(),
                relic.refinement.as_str(),
                relic.parts.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        relics,
        [(
            "Lith Q3",
            "Radiant",
            [BRONCO_BLUEPRINT.to_owned()].as_slice()
        )]
    );
    // The blueprint is a common drop: 25.33% Intact, 16.67% at the Radiant held.
    assert!((inputs.relics[0].chance - 0.1667).abs() < 1e-9);
    assert!(inputs.relics[0].value > 0.0);

    assert_eq!(inputs.holdings.aya, Some(7));
    assert_eq!(inputs.holdings.ducats, Some(120));
    assert_eq!(inputs.holdings.regal_aya, Some(3));
    assert_eq!(
        inputs.holdings.relics,
        HashMap::from([(AXI_C13.to_owned(), 2), (LITH_Q3.to_owned(), 1)])
    );

    assert_eq!(
        inputs.catalog.paths_named("Bronco Prime Barrel"),
        [BRONCO_BARREL]
    );
    let c13 = inputs
        .catalog
        .relic(&format!("{AXI_C13}Bronze"))
        .expect("relic by Intact path");
    assert_eq!(c13.name, "Axi C13");
    assert!(
        c13.rewards
            .iter()
            .any(|reward| reward.path == BRONCO_BARREL)
    );
}

/// Drops Vasto Prime's and Akvasto Prime's parts, five rewards in all, and nothing of Bronco's.
const AXI_A5: &str = "/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultB";

/// Found by the audit: the feed and the overlay planned for the first stored goal only, so a
/// target added to the list (stored after the default completion goal) steered neither.
#[test]
fn a_target_on_the_goal_list_steers_the_relics_before_the_completion_fallback() {
    let dir = tempfile::tempdir().expect("dir");
    let mut core = core(
        dir.path(),
        vec![
            entry(&format!("{AXI_A5}Bronze"), Category::Relic, 1),
            entry(&format!("{LITH_Q3}Bronze"), Category::Relic, 1),
        ],
        None,
    );
    let order = |core: &AppCore| -> Vec<String> {
        now_inputs(&core.plan_inputs().expect("plan"))
            .relics
            .iter()
            .map(|relic| relic.name.clone())
            .collect()
    };
    // Completion alone: Axi A5 has several needed parts, Lith Q3 one common.
    assert_eq!(order(&core), ["Axi A5", "Lith Q3"]);

    core.add_planner_goal(app_core::planner_state::Goal::Target {
        item: app_core::planner_state::ItemPath::new(BRONCO).expect("path"),
    })
    .expect("goal added");
    let plan = core.plan_inputs().expect("plan");
    let inputs = now_inputs(&plan);
    // Bronco Prime is pinned: the relic with its blueprint comes first, and the completion
    // fallback still lists the other.
    let names: Vec<&str> = inputs.relics.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Lith Q3", "Axi A5"]);
    // The chance shown is still the chance of a part on the list, not a scaled score.
    assert!((inputs.relics[0].chance - 0.2533).abs() < 1e-9);
    // The pinned part outweighs every fallback part, and both stay needs.
    let weight = |path: &str| inputs.needs.get(path).expect("needed").weight;
    assert!(weight(BRONCO_BLUEPRINT) > 1000.0 * weight(AKVASTO_LINK));

    // The overlay's plan follows the same list.
    let steering = plan.steering();
    assert_eq!(
        steering
            .plan
            .ranked
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["Lith Q3", "Axi A5"]
    );
    assert!(steering.wants.weight(AKVASTO_LINK).is_some());
}

#[test]
fn overlay_goal_list_picks_the_pinned_reward_before_the_more_valuable_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let mut inventory = account();
    inventory.push(entry(&format!("{AXI_A5}Bronze"), Category::Relic, 1));
    let mut core = core(dir.path(), inventory, None);
    core.add_planner_goal(app_core::planner_state::Goal::Target {
        item: app_core::planner_state::ItemPath::new(BRONCO).unwrap(),
    })
    .unwrap();
    let mut inputs = core.plan_inputs().unwrap();
    inputs.prices.insert(AKVASTO_LINK.into(), 100.0);
    inputs.prices.insert(BRONCO_BLUEPRINT.into(), 1.0);
    let mut director = Director::new(inputs.overlay_plan(0), None);
    director.set_reward_cards(reward_options(), 1_580.0);
    let reward = director
        .card(overlay_log_at(1_580.0).state(), 1_580.0)
        .unwrap();
    assert!(
        reward
            .row("TAKE")
            .unwrap()
            .text()
            .starts_with("★ Bronco Prime Blueprint")
    );
    assert!(reward.row("NEXT").unwrap().text().starts_with("Lith Q3"));
    let picker = director
        .card(overlay_log_at(2_117.5).state(), 2_117.5)
        .unwrap();
    assert!(picker.row("CRACK").unwrap().text().starts_with("Lith Q3"));
}

#[test]
fn overlay_value_goal_uses_ducats_for_reward_next_and_picker() {
    use app_core::planner_state::{Economy, Goal};

    let dir = tempfile::tempdir().unwrap();
    let mut core = core(
        dir.path(),
        vec![
            entry(&format!("{AXI_A5}Bronze"), Category::Relic, 1),
            entry(&format!("{LITH_Q3}Bronze"), Category::Relic, 1),
            entry(BRONCO, Category::Weapon, 1).with_mastered(true),
            entry(AKBRONCO, Category::Weapon, 1).with_mastered(true),
        ],
        None,
    );
    core.add_planner_goal(Goal::MaxValue).unwrap();
    core.set_planner_economy(Economy::Ducats).unwrap();
    let mut inputs = core.plan_inputs().unwrap();
    inputs.prices.insert(AKVASTO_LINK.into(), 100.0);
    inputs.ducats.insert(BRONCO_BLUEPRINT.into(), 45);
    // This copy serves G4 only. Its 25.33% drop pays 45 ducats, or 11.40 per run.
    assert!(inputs.relic_plan.ranked.iter().all(|r| r.name != "Lith Q3"));
    let mut director = Director::new(inputs.overlay_plan(0), None);
    let log = overlay_log_at(1_580.0);
    director.set_reward_cards(reward_options(), 1_580.0);
    let reward = director.card(log.state(), 1_580.0).unwrap();
    assert_eq!(reward.kind, CardKind::Reward);
    assert!(
        reward
            .row("TAKE")
            .unwrap()
            .text()
            .contains("Bronco Prime Blueprint")
    );
    assert_eq!(
        reward.row("NEXT").unwrap().text(),
        "Lith Q3 (V) Int ×1  11.40d/run"
    );
    director.set_reward_cards(Vec::new(), 1_581.0);
    let next = director.card(log.state(), 1_581.0).unwrap();
    assert_eq!(next.kind, CardKind::Next);
    assert!(next.row("NEXT").unwrap().text().starts_with("Lith Q3"));

    let picker = director
        .card(overlay_log_at(2_117.5).state(), 2_117.5)
        .unwrap();
    assert_eq!(picker.kind, CardKind::Picker);
    assert!(picker.row("CRACK").unwrap().text().starts_with("Lith Q3"));
}

fn reward_options() -> Vec<RewardCard> {
    [
        ("Akvasto Prime Link", AKVASTO_LINK),
        ("Bronco Prime Blueprint", BRONCO_BLUEPRINT),
    ]
    .into_iter()
    .map(|(name, path)| RewardCard::resolved(name, vec![path.into()]))
    .collect()
}

fn overlay_log_at(until: f64) -> LogContext {
    let mut log = LogContext::new();
    for line in
        include_str!("../../overlay-contexts/tests/fixtures/eelog_client_fissure.log").lines()
    {
        if line
            .split_whitespace()
            .next()
            .and_then(|t| t.parse::<f64>().ok())
            .is_some_and(|t| t > until)
        {
            break;
        }
        log.feed(line);
    }
    log
}

/// An invasion paying Fieldron is only news when the feed knows Fieldron is short, so what the
/// goal's builds still lack is a need too: summed over its items, stock subtracted once.
#[test]
fn a_resource_the_builds_are_short_of_is_a_need_and_a_stocked_one_is_not() {
    let dir = tempfile::tempdir().expect("dir");
    let plan = core(dir.path(), account(), None)
        .plan_inputs()
        .expect("plan");
    // Broken War builds from two Nitain Extract and a Forma.
    let broken_war = plan
        .sets
        .sets
        .iter()
        .find(|set| set.name == "Broken War")
        .expect("Broken War");
    let [short, stocked] = broken_war.build_resources.as_slice() else {
        panic!("{:?}", broken_war.build_resources);
    };
    assert!(short.path.ends_with("/Alertium") && stocked.path.ends_with("/Forma"));
    let inputs = now_inputs(&plan);
    for resource in [short, stocked] {
        let need = inputs.needs.get(&resource.path).expect("short resource");
        assert_eq!(need.item, None);
        assert!(need.weight > 0.0);
    }

    let dir = tempfile::tempdir().expect("dir");
    let mut entries = account();
    entries.push(entry(&stocked.path, Category::Resource, 1_000_000));
    let plan = core(dir.path(), entries, None).plan_inputs().expect("plan");
    let inputs = now_inputs(&plan);
    assert!(inputs.needs.get(&short.path).is_some());
    assert!(inputs.needs.get(&stocked.path).is_none(), "fully stocked");
}

/// A syndicate's Vaykor or Baro's Prisma weapon has no parts: it is bought whole, so the item
/// itself is the need a vendor's offer serves.
#[test]
fn an_item_with_no_parts_is_wanted_whole_until_it_is_owned() {
    const VAYKOR_MARELOK: &str = "/Lotus/Weapons/Syndicates/SteelMeridian/Pistols/SMMarelok";
    let dir = tempfile::tempdir().expect("dir");
    let plan = core(dir.path(), account(), None)
        .plan_inputs()
        .expect("plan");
    let inputs = now_inputs(&plan);
    let need = inputs.needs.get(VAYKOR_MARELOK).expect("wanted whole");
    assert_eq!((need.name.as_str(), &need.item), ("Vaykor Marelok", &None));

    let dir = tempfile::tempdir().expect("dir");
    let mut entries = account();
    entries.push(entry(VAYKOR_MARELOK, Category::Weapon, 1));
    let plan = core(dir.path(), entries, None).plan_inputs().expect("plan");
    assert!(now_inputs(&plan).needs.get(VAYKOR_MARELOK).is_none());
}

#[test]
fn a_part_blueprint_is_named_before_des_recipes_are_fetched() {
    // Before DE's recipes are fetched, the catalog lists only the component; the feed must
    // name the blueprint a relic drops, not print its path.
    const NEUROPTICS_BLUEPRINT: &str =
        "/Lotus/Types/Recipes/WarframeRecipes/GarudaPrimeHelmetBlueprint";
    let dir = tempfile::tempdir().expect("dir");
    let plan = core_on(graph(false), dir.path(), vec![], None)
        .plan_inputs()
        .expect("plan");
    let inputs = now_inputs(&plan);
    let need = inputs
        .needs
        .get(NEUROPTICS_BLUEPRINT)
        .expect("Garuda Prime's neuroptics blueprint is needed");
    assert_eq!(need.name, "Garuda Prime Neuroptics Blueprint");
}

#[test]
fn a_sync_with_no_aya_or_ducats_rows_holds_zero_not_unknown() {
    // F3: a path missing from a stored sync is zero held in that sync.
    let dir = tempfile::tempdir().expect("dir");
    let plan = core(dir.path(), vec![entry(SHEEV, Category::Weapon, 1)], None)
        .plan_inputs()
        .expect("plan");
    let holdings = now_inputs(&plan).holdings;
    assert_eq!((holdings.aya, holdings.ducats), (Some(0), Some(0)));
    assert_eq!(holdings.regal_aya, None, "the sync did not say");
}

/// The whole chain on real data: the scrubbed eyes DB recorded into a planner file, the full
/// catalogs, and the worldstate captured on 2026-12-06. Run with
/// `NOW_FEED_EYES=DIR cargo test -p app-core --test now_inputs -- --ignored --nocapture`, where DIR
/// holds `tennoscope-copy.sqlite3`, `catalog-generation.json` and `relic-generation.json`.
#[test]
#[ignore = "needs NOW_FEED_EYES"]
fn the_eyes_db_gets_a_goal_specific_feed_that_counts_down_offline() {
    let eyes = PathBuf::from(std::env::var("NOW_FEED_EYES").expect("NOW_FEED_EYES"));
    let dir = tempfile::tempdir().expect("dir");
    let mut core = AppCore::in_memory().expect("core");
    core.open_planner(dir.path()).expect("planner");
    let (meta, snapshot) = eyes_sync(&eyes.join("tennoscope-copy.sqlite3"));
    record(&mut core, &meta, &snapshot, &AccountRecord::default()).expect("recorded");
    let catalog = std::fs::read(eyes.join("catalog-generation.json")).expect("catalog");
    let relics = std::fs::read(eyes.join("relic-generation.json")).expect("relics");
    core.set_item_graph(Arc::new(
        ItemGraph::from_exports(Exports {
            catalog: &catalog,
            relics: &relics,
            recipes: None,
            drop_tables: None,
        })
        .expect("graph"),
    ));
    let plan = core.plan_inputs().expect("plan");
    let inputs = now_inputs(&plan);

    let world = WorldState::parse(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../now-feed/tests/fixtures/worldstate-2026-12-06.json"),
        )
        .expect("worldstate"),
    )
    .expect("parses");
    // 2026-12-06 22:28:47 UTC, a minute after the capture.
    let fetched = 1_796_596_127;
    let live = Freshness {
        fetched_at: Some(fetched),
        data_at: Some(fetched - 60),
        offline: false,
    };
    let feed = |freshness: &Freshness, now: i64| {
        build_feed(
            &world,
            freshness,
            &inputs.needs,
            &inputs.relics,
            &inputs.holdings,
            &inputs.catalog,
            now,
        )
    };

    let now = feed(&live, fetched);
    for entry in &now.entries {
        eprintln!("{:?} {:?} {}", entry.kind, entry.expires_at, entry.text);
    }
    assert_eq!(now.state, FreshnessState::Live);
    assert!(
        !now.entries.is_empty(),
        "the eyes account needs something live"
    );
    // Goal-specific: every entry serves a need of this account, and the same worldstate with
    // nothing needed shows nothing.
    for entry in &now.entries {
        assert!(!entry.paths.is_empty(), "{entry:?}");
        assert!(
            entry
                .paths
                .iter()
                .all(|path| inputs.needs.get(path).is_some()),
            "{entry:?}"
        );
    }
    let unneeded = build_feed(
        &world,
        &live,
        &Needs::default(),
        &[],
        &inputs.holdings,
        &inputs.catalog,
        fetched,
    );
    assert!(unneeded.entries.is_empty(), "{:?}", unneeded.entries);

    // The account is short of Fieldron and Detonite Injectors, which today's invasions pay.
    assert!(now.entries.iter().any(|entry| entry.kind == Kind::Invasion));

    // Offline two hours on, from the same cached worldstate: what ended meanwhile (the
    // fissures) is gone, and so are the invasions, which carry no end time and so are only
    // shown live. Everything else still running stays, in the same order.
    let offline = Freshness {
        offline: true,
        ..live
    };
    let later_at = fetched + 2 * 3_600;
    let later = feed(&offline, later_at);
    assert_eq!(later.state, FreshnessState::Offline);
    let still: Vec<&str> = now
        .entries
        .iter()
        .filter(|entry| entry.kind != Kind::Invasion)
        .filter(|entry| entry.expires_at.is_none_or(|end| end > later_at))
        .map(|entry| entry.text.as_str())
        .collect();
    assert!(!still.is_empty() && still.len() < now.entries.len());
    assert_eq!(
        later
            .entries
            .iter()
            .map(|entry| entry.text.as_str())
            .collect::<Vec<_>>(),
        still
    );
}

/// The eyes DB's inventory and its last sync's audit row, read-only.
fn eyes_sync(db: &Path) -> (SnapshotMeta, InventorySnapshot) {
    let db = rusqlite::Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .expect("eyes db");
    let mut rows = db
        .prepare("SELECT item_id, category, quantity, mastered, rank, max_rank FROM inventory")
        .expect("query");
    let entries: Vec<InventoryEntry> = rows
        .query_map([], |row| {
            let category: String = row.get(1)?;
            let category: Category =
                serde_json::from_value(serde_json::Value::String(category)).expect("category");
            let mut entry = entry(&row.get::<_, String>(0)?, category, row.get(2)?)
                .with_mastered(row.get::<_, i64>(3)? == 1);
            if let Some(rank) = row.get::<_, Option<u32>>(4)? {
                entry = entry.with_rank(rank, row.get(5)?);
            }
            Ok(entry)
        })
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("rows");
    let (observed, build, source): (String, String, String) = db
        .query_row(
            "SELECT observed_at, game_build, source FROM snapshot_audit ORDER BY id DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("audit row");
    let meta = SnapshotMeta::new(
        SnapshotInstant::from_unix_seconds(observed.parse().expect("unix seconds"))
            .expect("instant"),
        build,
        source,
    )
    .expect("meta");
    (
        meta,
        InventorySnapshot::coherent(entries).expect("coherent"),
    )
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
