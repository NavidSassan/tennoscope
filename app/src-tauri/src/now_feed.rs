//! The worldstate behind the Now feed (F8): fetched on a background thread at most every
//! [`REFRESH_SECS`], kept in `worldstate.json` and served from it offline.
//!
//! Nothing here observes the game, so it runs in every access mode, Companion included, like
//! the price download. It starts once an access mode is confirmed, so a first run that is still
//! choosing contacts nothing.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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

/// The feed as of now. Expiries are absolute, so the view counts down between fetches.
///
/// The goal's needs, relic values and holdings come from the planner (F3's file, F5's ranking)
/// once those land on this branch; until then the feed carries the worldstate's freshness and
/// no entries, since nothing can be shown that is not known to serve the goal.
#[tauri::command]
pub fn get_now_feed(state: State<'_, NowFeedState>) -> Feed {
    let snapshot = state.snapshot.lock().ok().and_then(|held| held.clone());
    let now = now_unix();
    let (world, freshness) = match snapshot {
        Some(snapshot) => (snapshot.world, snapshot.freshness),
        None => Default::default(),
    };
    build_feed(
        &world,
        &freshness,
        &Needs::default(),
        &[],
        &Holdings::default(),
        &NoCatalog,
        now,
    )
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
