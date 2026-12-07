//! The worldstate behind the Now feed (F8): fetched on a background thread at most every
//! [`REFRESH_SECS`], kept in `worldstate.json` and served from it offline.
//!
//! Nothing here observes the game, so it runs in every access mode, Companion included, like
//! the price download. It starts once an access mode is confirmed, so a first run that is still
//! choosing contacts nothing.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use app_core::PlanUnavailable;
use app_core::now_inputs::now_inputs;
use now_feed::{
    Feed, Holdings, HttpWorldState, Needs, REFRESH_SECS, Snapshot, WorldStateCache, build_feed,
};
use tauri::{AppHandle, Emitter, Manager, State};

pub const UPDATED_EVENT: &str = "now-feed-updated";

#[derive(Default)]
pub struct NowFeedState {
    snapshot: Mutex<Option<Snapshot>>,
    started: AtomicBool,
}

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or_default()
}

/// Starts the refresh thread once per process; later calls are no-ops.
pub fn start(app: &AppHandle, app_data: PathBuf) {
    let state = app.state::<NowFeedState>();
    if state.started.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("worldstate".to_owned())
        .spawn(move || {
            let mut cache = WorldStateCache::open(&app_data);
            publish(&app, cache.snapshot());
            let source = match HttpWorldState::new(concat!(
                "TennoScope/",
                env!("CARGO_PKG_VERSION"),
                " (worldstate for the Now feed)"
            )) {
                Ok(source) => source,
                Err(_) => {
                    log::warn!("worldstate: no HTTP client; serving the cache only");
                    return;
                }
            };
            loop {
                // Blocking network, on this thread only: the UI reads the last snapshot.
                publish(&app, cache.refresh(&source, now_unix()));
                std::thread::sleep(Duration::from_secs(REFRESH_SECS as u64));
            }
        });
    if spawned.is_err() {
        log::warn!("worldstate: refresh thread not started");
        state.started.store(false, Ordering::SeqCst);
    }
}

fn publish(app: &AppHandle, snapshot: Snapshot) {
    let state = app.state::<NowFeedState>();
    if let Ok(mut held) = state.snapshot.lock() {
        *held = Some(snapshot);
    }
    let _ = app.emit(UPDATED_EVENT, ());
}

/// The feed and, when it is empty for want of a plan, why: no planner file, no sync recorded in
/// it yet, or item data still loading.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowFeedView {
    #[serde(flatten)]
    feed: Feed,
    unavailable: Option<&'static str>,
}

/// The feed as of now. Expiries are absolute, so the view counts down between fetches.
///
/// The goal's needs, relic values and holdings come from the planner: F3's file through the
/// plan over F1's graph. Without a plan the feed carries the worldstate's freshness and no
/// entries, since nothing can be shown that is not known to serve the goal.
#[tauri::command]
pub async fn get_now_feed(
    feed: State<'_, NowFeedState>,
    runtime: State<'_, crate::SharedRuntime>,
) -> Result<NowFeedView, String> {
    let snapshot = feed.snapshot.lock().ok().and_then(|held| held.clone());
    let (world, freshness) = match snapshot {
        Some(snapshot) => (snapshot.world, snapshot.freshness),
        None => Default::default(),
    };
    let runtime = Arc::clone(runtime.inner());
    tauri::async_runtime::spawn_blocking(move || {
        let runtime = runtime
            .lock()
            .map_err(|_| "application state is unavailable".to_owned())?;
        let now = now_unix();
        let plan = runtime.core.plan_inputs();
        let (feed, unavailable) = match &plan {
            Ok(plan) => {
                let inputs = now_inputs(plan);
                let feed = build_feed(
                    &world,
                    &freshness,
                    &inputs.needs,
                    &inputs.relics,
                    &inputs.holdings,
                    &inputs.catalog,
                    now,
                );
                (feed, None)
            }
            Err(reason) => (
                build_feed(
                    &world,
                    &freshness,
                    &Needs::default(),
                    &[],
                    &Holdings::default(),
                    &NoCatalog,
                    now,
                ),
                Some(match reason {
                    PlanUnavailable::NoPlannerFile => "no_planner_file",
                    PlanUnavailable::NoSync => "no_sync",
                    PlanUnavailable::PlannerUnreadable => "planner_unreadable",
                    PlanUnavailable::NoGraph => "no_graph",
                }),
            ),
        };
        Ok(NowFeedView { feed, unavailable })
    })
    .await
    .map_err(|_| "now feed task failed".to_owned())?
}

struct NoCatalog;

impl now_feed::Catalog for NoCatalog {
    fn paths_named(&self, _name: &str) -> Vec<String> {
        Vec::new()
    }
    fn relic(&self, _intact_path: &str) -> Option<now_feed::RelicInfo> {
        None
    }
}

/// The goal's side of the feed, from F7's shared pipeline ([`app_core::PlanInputs`]): what is
/// needed and how much, the held relics' value, and the catalog lookups. Built once per plan and
/// reused for every feed until the plan changes.
pub struct PlannerSide {
    needs: Needs,
    relics: Vec<now_feed::RelicValue>,
    holdings: Holdings,
    catalog: GraphCatalog,
}

/// The feed for the last worldstate snapshot and `side` (`None`: no plan yet, so no entries).
pub fn feed_for(state: &NowFeedState, side: Option<&PlannerSide>, now: i64) -> Feed {
    let snapshot = state.snapshot.lock().ok().and_then(|held| held.clone());
    let (world, freshness) = match snapshot {
        Some(snapshot) => (snapshot.world, snapshot.freshness),
        None => Default::default(),
    };
    match side {
        Some(side) => build_feed(
            &world,
            &freshness,
            &side.needs,
            &side.relics,
            &side.holdings,
            &side.catalog,
            now,
        ),
        None => build_feed(
            &world,
            &freshness,
            &Needs::default(),
            &[],
            &Holdings::default(),
            &NoCatalog,
            now,
        ),
    }
}

impl PlannerSide {
    pub fn new(inputs: &app_core::PlanInputs) -> Self {
        let graph = &inputs.graph;
        let mut needs = Vec::new();
        for item in &inputs.needs {
            let item_ref = now_feed::ItemRef {
                path: item.path.clone(),
                name: graph.name_of(&item.path).unwrap_or_default(),
            };
            for part in &item.missing {
                let Some(weight) = part
                    .held_as
                    .iter()
                    .filter_map(|path| inputs.wants.weight(path))
                    .reduce(f64::max)
                else {
                    continue; // not in the top goal
                };
                needs.push(now_feed::Need {
                    path: part.path.clone(),
                    name: graph.name_of(&part.path).unwrap_or_default(),
                    item: Some(item_ref.clone()),
                    weight,
                    // F1's rotating-activity sources are not mapped yet: those entries stay off.
                    activities: Vec::new(),
                });
            }
        }
        let relics = inputs
            .relic_plan
            .ranked
            .iter()
            .map(|r| {
                let at = r.use_refinement.index();
                now_feed::RelicValue {
                    name: r.name.clone(),
                    refinement: format!("{:?}", r.use_refinement),
                    chance: r.chance[at],
                    value: r.score[at],
                    parts: r
                        .rewards
                        .iter()
                        .filter(|v| v.needed)
                        .filter_map(|v| v.path.clone())
                        .collect(),
                }
            })
            .collect();
        let holdings = Holdings {
            relics: inputs
                .held
                .iter()
                .map(|(path, copies)| {
                    let base = path.strip_suffix("Bronze").unwrap_or(path);
                    (base.to_owned(), copies.iter().sum())
                })
                .collect(),
            // Unknown, never zero: the wallet isn't mapped from the sync yet.
            ..Holdings::default()
        };
        let catalog = GraphCatalog {
            graph: std::sync::Arc::clone(graph),
            relics: inputs
                .relics
                .iter()
                .map(|r| {
                    let info = now_feed::RelicInfo {
                        name: r.name.clone(),
                        rewards: r
                            .rewards
                            .iter()
                            .filter_map(|reward| {
                                Some(now_feed::RelicDrop {
                                    path: reward.path.clone()?,
                                    chance: reward.chances[0],
                                })
                            })
                            .collect(),
                    };
                    (r.path.clone(), info)
                })
                .collect(),
        };
        Self {
            needs: Needs::new(needs),
            relics,
            holdings,
            catalog,
        }
    }
}

struct GraphCatalog {
    graph: std::sync::Arc<item_graph::ItemGraph>,
    relics: std::collections::HashMap<String, now_feed::RelicInfo>,
}

impl now_feed::Catalog for GraphCatalog {
    fn paths_named(&self, name: &str) -> Vec<String> {
        self.graph
            .paths_named(name)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
    fn relic(&self, intact_path: &str) -> Option<now_feed::RelicInfo> {
        self.relics.get(intact_path).cloned()
    }
}
