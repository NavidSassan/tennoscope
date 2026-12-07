//! The item graph in the app: built once per start on a background thread, from the caches,
//! after one refresh of DE's recipe export and the official drop tables. Offline, the cached
//! copies stand; with no cache at all the graph builds from WFCD alone.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use item_graph::{
    DropTablesCache, ExportFetch, HttpExportFetch, Item, ItemGraph, PublicExportCache, RecipeNode,
    Source, SourceHealth, VaultAuthority, VaultStatus,
};
use serde::Serialize;
use tauri::State;
use warframe_acquisition::{
    CatalogCache, RelicCatalogCache, WfcdCatalogHttp, WfcdRelicCatalogHttp,
};

#[derive(Default)]
enum Slot {
    #[default]
    Loading,
    Ready(Arc<ItemGraph>),
    Failed(String),
}

/// The graph, shared by the commands. Its own lock: a lookup never waits on the runtime.
#[derive(Default)]
pub struct ItemGraphState {
    slot: RwLock<Slot>,
    started: AtomicBool,
    app_data: RwLock<Option<PathBuf>>,
}

/// What `item_graph_lookup` answers for one path.
#[derive(Serialize)]
pub struct ItemLookup {
    pub path: String,
    pub name: Option<String>,
    pub item: Option<Item>,
    /// For a relic path: whether the relic itself is vaulted, and what decided it.
    pub relic: Option<RelicVaulting>,
    /// For a part: whether any unvaulted relic still drops it (the (V) mark).
    pub vault_status: VaultStatus,
    pub sources: Vec<Source>,
    pub recipe_tree: Option<RecipeNode>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct RelicVaulting {
    pub vaulted: bool,
    pub vaulted_by: VaultAuthority,
}

#[derive(Serialize)]
pub struct ItemGraphFreshness {
    /// "loading", "ready" or "failed".
    pub state: &'static str,
    pub message: Option<String>,
    /// The `public_export` and `drop_tables` rows.
    pub sources: Vec<SourceHealth>,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or_default()
}

fn graph_dir(app_data: &Path) -> PathBuf {
    app_data.join("item-graph")
}

/// Refreshes the two exports when stale (`fetch` None: offline), then builds the graph from
/// whatever is cached. A failed refresh is recorded in the freshness rows and costs nothing else.
pub fn load_graph(
    app_data: &Path,
    fetch: Option<&dyn ExportFetch>,
    now: u64,
) -> Result<ItemGraph, String> {
    let dir = graph_dir(app_data);
    let recipes = PublicExportCache::new(&dir);
    let tables = DropTablesCache::new(&dir);
    if let Some(fetch) = fetch {
        if recipes.is_stale(now)
            && let Err(error) = recipes.refresh(fetch, now)
        {
            log::warn!("item graph: recipe export refresh failed: {error}");
        }
        if tables.is_stale(now)
            && let Err(error) = tables.refresh(fetch, now)
        {
            log::warn!("item graph: drop tables refresh failed: {error}");
        }
    }
    let catalog_dir = app_data.join("catalog");
    let catalog = fs::read(catalog_dir.join("catalog-generation.json"))
        .map_err(|_| "the item catalog has not been downloaded yet".to_owned())?;
    let relics = fs::read(catalog_dir.join("relic-generation.json"))
        .map_err(|_| "the relic table has not been downloaded yet".to_owned())?;
    let recipes = recipes.recipes();
    let tables = tables.tables();
    ItemGraph::from_exports(item_graph::Exports {
        catalog: &catalog,
        relics: &relics,
        recipes: recipes.as_deref(),
        drop_tables: tables.as_deref(),
    })
    .map_err(|error| error.to_string())
}

/// Downloads WFCD's two catalogs if this install has never cached them (a Companion install
/// never syncs an inventory, which is what fetches the item catalog otherwise).
fn ensure_wfcd_catalogs(app_data: &Path, now: u64) {
    let dir = app_data.join("catalog");
    if !dir.join("catalog-generation.json").exists()
        && let Ok(http) = WfcdCatalogHttp::new()
        && let Err(error) = CatalogCache::new(&dir).load(&http, now)
    {
        log::warn!("item graph: item catalog download failed: {error:?}");
    }
    if !dir.join("relic-generation.json").exists()
        && let Ok(http) = WfcdRelicCatalogHttp::new()
        && let Err(error) = RelicCatalogCache::new(&dir).load(&http, now)
    {
        log::warn!("item graph: relic table download failed: {error:?}");
    }
}

/// Builds the graph once per process, on its own thread. Later calls do nothing. `on_ready`
/// receives the graph once it is built, so the planner pipeline (F7) reads the same one.
pub fn start(
    state: Arc<ItemGraphState>,
    app_data: PathBuf,
    on_ready: impl FnOnce(Arc<ItemGraph>) + Send + 'static,
) {
    if state.started.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Ok(mut slot) = state.app_data.write() {
        *slot = Some(app_data.clone());
    }
    std::thread::spawn(move || {
        let now = now_unix();
        ensure_wfcd_catalogs(&app_data, now);
        let fetch = HttpExportFetch::new().ok();
        let result = load_graph(
            &app_data,
            fetch.as_ref().map(|fetch| fetch as &dyn ExportFetch),
            now,
        );
        let next = match result {
            Ok(graph) => {
                log::info!("item graph: ready, {:?}", graph.drop_table_join());
                let graph = Arc::new(graph);
                on_ready(Arc::clone(&graph));
                Slot::Ready(graph)
            }
            Err(error) => {
                log::warn!("item graph: unavailable: {error}");
                Slot::Failed(error)
            }
        };
        if let Ok(mut slot) = state.slot.write() {
            *slot = next;
        }
    });
}

impl ItemGraphState {
    pub(crate) fn graph(&self) -> Result<Arc<ItemGraph>, String> {
        match &*self
            .slot
            .read()
            .map_err(|_| "item data is unavailable".to_owned())?
        {
            Slot::Ready(graph) => Ok(Arc::clone(graph)),
            Slot::Loading => Err("item data is still loading".to_owned()),
            Slot::Failed(error) => Err(format!("item data is unavailable: {error}")),
        }
    }

    pub fn freshness(&self) -> ItemGraphFreshness {
        let (state, message) = match self.slot.read().as_deref() {
            Ok(Slot::Ready(_)) => ("ready", None),
            Ok(Slot::Loading) => ("loading", None),
            Ok(Slot::Failed(error)) => ("failed", Some(error.clone())),
            Err(_) => ("failed", Some("item data is unavailable".to_owned())),
        };
        let now = now_unix();
        let sources = self
            .app_data
            .read()
            .ok()
            .and_then(|dir| dir.as_ref().map(|dir| graph_dir(dir)))
            .map(|dir| {
                vec![
                    PublicExportCache::new(&dir).freshness(now),
                    DropTablesCache::new(&dir).freshness(now),
                ]
            })
            .unwrap_or_default();
        ItemGraphFreshness {
            state,
            message,
            sources,
        }
    }
}

impl ItemGraphState {
    /// The Planner tab's Public Export and drop-table rows, from the two caches' own records.
    pub fn source_health(&self) -> Vec<(app_core::SourceId, app_core::BackendHealth)> {
        use app_core::{BackendHealth, HealthState, SourceId};
        self.freshness()
            .sources
            .into_iter()
            .filter_map(|row| {
                let source = match row.source {
                    "public_export" => SourceId::PublicExport,
                    "drop_tables" => SourceId::DropTables,
                    _ => return None,
                };
                let state = match row.state {
                    "ready" => HealthState::Ready,
                    "idle" => HealthState::Idle,
                    "degraded" => HealthState::Degraded,
                    _ => HealthState::Failed,
                };
                let health = BackendHealth::new(state, row.message, row.last_success).ok()?;
                Some((source, health))
            })
            .collect()
    }
}

/// Everything the graph knows about one inventory, store, blueprint or relic path. None when it
/// knows nothing about the path.
pub fn lookup(graph: &ItemGraph, path: &str) -> Option<ItemLookup> {
    let name = graph.name_of(path);
    let sources = graph.sources(path);
    let recipe_tree = graph.recipe_tree(path);
    if name.is_none() && sources.is_empty() && recipe_tree.is_none() {
        return None;
    }
    Some(ItemLookup {
        path: path.to_owned(),
        name,
        item: graph.item(path).cloned(),
        relic: graph.relic_at(path).map(|relic| RelicVaulting {
            vaulted: relic.vaulted,
            vaulted_by: relic.vaulted_by,
        }),
        vault_status: graph.vault_status(path),
        sources,
        recipe_tree,
    })
}

#[tauri::command]
pub async fn item_graph_lookup(
    state: State<'_, Arc<ItemGraphState>>,
    path: String,
) -> Result<Option<ItemLookup>, String> {
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || Ok(lookup(&*state.graph()?, &path)))
        .await
        .map_err(|_| "item lookup failed".to_owned())?
}

#[tauri::command]
pub async fn item_graph_freshness(
    state: State<'_, Arc<ItemGraphState>>,
) -> Result<ItemGraphFreshness, String> {
    let state = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || Ok(state.freshness()))
        .await
        .map_err(|_| "item data freshness failed".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use item_graph::FetchError;

    struct Offline;
    impl ExportFetch for Offline {
        fn fetch(&self, _url: &str) -> Result<Vec<u8>, FetchError> {
            Err(FetchError::Unavailable)
        }
    }

    fn fixture(name: &str) -> Vec<u8> {
        fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../crates/item-graph/tests/fixtures")
                .join(name),
        )
        .unwrap()
    }

    /// A data dir holding WFCD's two cached catalogs, as the app writes them.
    fn data_dir() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let catalog = dir.path().join("catalog");
        fs::create_dir_all(&catalog).unwrap();
        fs::write(
            catalog.join("catalog-generation.json"),
            fixture("fixture-catalog.json"),
        )
        .unwrap();
        fs::write(
            catalog.join("relic-generation.json"),
            fixture("fixture-relics.json"),
        )
        .unwrap();
        dir
    }

    #[test]
    fn offline_the_graph_builds_from_the_caches_and_records_the_failed_refresh() {
        let dir = data_dir();
        let graph = load_graph(dir.path(), Some(&Offline), 1_000).unwrap();
        let state = ItemGraphState::default();
        *state.app_data.write().unwrap() = Some(dir.path().to_owned());
        *state.slot.write().unwrap() = Slot::Ready(Arc::new(graph));
        let freshness = state.freshness();
        assert_eq!(freshness.state, "ready");
        let rows: Vec<_> = freshness
            .sources
            .iter()
            .map(|row| (row.source, row.state))
            .collect();
        assert_eq!(
            rows,
            [("public_export", "failed"), ("drop_tables", "failed")]
        );

        // A path the item catalog knows answers with its sources; one it does not, with nothing.
        let graph = state.graph().unwrap();
        let found = lookup(&graph, "/Lotus/Powersuits/Garuda/GarudaPrime").unwrap();
        assert_eq!(found.name.as_deref(), Some("Garuda Prime"));
        assert!(found.recipe_tree.is_some());
        assert!(lookup(&graph, "/Lotus/Nothing/Here").is_none());
    }

    #[test]
    fn cached_drop_tables_are_used_when_the_refresh_fails() {
        let dir = data_dir();
        let cache = graph_dir(dir.path());
        fs::create_dir_all(&cache).unwrap();
        fs::write(
            cache.join("drop-tables.json"),
            fixture("fixture-drop-tables.json"),
        )
        .unwrap();
        let graph = load_graph(dir.path(), Some(&Offline), 1_000).unwrap();
        let relic = graph.relics().by_base("Axi S20").unwrap();
        assert_eq!(relic.vaulted_by, item_graph::VaultAuthority::DropTables);
        // Axi S20 is vaulted by absence from the tables: no current farm route.
        let found = lookup(&graph, &relic.drop_path()).unwrap();
        assert_eq!(
            found.relic,
            Some(RelicVaulting {
                vaulted: true,
                vaulted_by: VaultAuthority::DropTables
            })
        );
        assert!(found.sources.is_empty());
        // Axi C13: both WFCD files say vaulted, the tables drop it. The payload says unvaulted,
        // its item too, and it has current routes.
        let c13 = graph.relics().by_base("Axi C13").unwrap();
        let found = lookup(&graph, &c13.drop_path()).unwrap();
        assert_eq!(found.relic.as_ref().map(|relic| relic.vaulted), Some(false));
        assert_eq!(
            found.item.as_ref().and_then(|item| item.vaulted),
            Some(false)
        );
        assert!(!found.sources.is_empty());
        let json = serde_json::to_value(&found).unwrap();
        assert_eq!(json["relic"]["vaulted"], false);
        assert_eq!(json["relic"]["vaulted_by"], "drop_tables");
        // A part has no relic flag, only its (V) status.
        let part = lookup(
            &graph,
            "/Lotus/Types/Recipes/Weapons/WeaponParts/AkvastoPrimeLink",
        )
        .unwrap();
        assert!(part.relic.is_none());
        assert_eq!(part.vault_status, VaultStatus::Vaulted);
        assert_eq!(
            DropTablesCache::new(&cache).freshness(1_000).state,
            "degraded"
        );
    }

    #[test]
    fn without_the_wfcd_catalog_the_graph_reports_why() {
        let dir = tempfile::tempdir().unwrap();
        let error = load_graph(dir.path(), None, 1_000).err().unwrap();
        assert!(error.contains("item catalog"), "{error}");
        let state = ItemGraphState::default();
        assert_eq!(state.graph().err().unwrap(), "item data is still loading");
    }
}
