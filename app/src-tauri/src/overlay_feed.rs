//! F9: the overlay feed worker. Follows EE.log for the screen context (host and client), picks the
//! card for it and writes `overlay-feed.json` in the app data directory, read-only for overlays
//! drawn outside TennoScope (the GTK layer-shell overlay on Hyprland, where TennoScope's XWayland
//! window is not drawn over a fullscreen game; review-notes amendment 6).
//!
//! Runs on its own thread, once a second, inside the monitor's generation: never on the UI thread,
//! never touching the game, and only when the access mode allows observing EE.log. It does not
//! change TennoScope's own reward and kiosk overlays.
//!
//! The plan comes from `overlay-plan.json` next to the feed when present (the `summary.json`
//! shape, so the Python planner's output works as is); without it the context still flows and
//! the cards that need a plan stay empty.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use overlay_contexts::{
    cards::{Director, Plan},
    eelog::RelicNameFn,
    feed::{FEED_FILE, Feed, FeedWriter},
    follower::{Follower, Poll},
};

use super::SharedRuntime;
use crate::monitor::MonitorGeneration;

pub const PLAN_FILE: &str = "overlay-plan.json";
const POLL: Duration = Duration::from_secs(1);
/// Rewrite the feed at least this often so a reader can tell TennoScope stopped.
const HEARTBEAT_S: f64 = 5.0;

/// The reward card names TennoScope's reward recognition published, for O2.
#[derive(Clone, Default)]
pub struct RewardCardSlot(Arc<Mutex<Option<Vec<String>>>>);

impl RewardCardSlot {
    pub fn set(&self, names: Vec<String>) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(names);
        }
    }

    fn take(&self) -> Option<Vec<String>> {
        self.0.lock().ok().and_then(|mut slot| slot.take())
    }
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Reloads the plan file when its modification time changes.
struct PlanSource {
    path: PathBuf,
    seen: Option<SystemTime>,
}

impl PlanSource {
    fn poll(&mut self) -> Option<(Plan, f64)> {
        let modified = mtime(&self.path);
        if modified == self.seen {
            return None;
        }
        self.seen = modified;
        let plan = match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice::<Plan>(&bytes).unwrap_or_else(|error| {
                log::warn!("overlay feed: {PLAN_FILE} unreadable: {error}");
                Plan::default()
            }),
            Err(_) => Plan::default(),
        };
        let at = modified
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64());
        Some((plan, at.unwrap_or_else(unix_now)))
    }
}

fn relic_names(plan: &Plan) -> RelicNameFn {
    let names = plan.relic_names.clone();
    Arc::new(move |path: &str| {
        let relic = overlay_contexts::eelog::ProjectedRelic::from_path(path)?;
        names.get(&relic.stem()).cloned()
    })
}

/// The worker body. Returns when the monitor generation ends.
pub fn run(shared: SharedRuntime, generation: MonitorGeneration, rewards: RewardCardSlot) {
    let Some(app_data) = shared.lock().ok().map(|runtime| runtime.app_data.clone()) else {
        return;
    };
    let mut plans = PlanSource {
        path: app_data.join(PLAN_FILE),
        seen: None,
    };
    let mut writer = FeedWriter::new(app_data.join(FEED_FILE), HEARTBEAT_S);
    let mut director = Director::default();
    let mut follower: Option<Follower> = None;
    while generation.is_current() {
        let now = unix_now();
        if let Some((plan, at)) = plans.poll() {
            let names = relic_names(&plan);
            if let Some(follower) = &mut follower {
                follower.set_relic_names(Some(Arc::clone(&names)));
            }
            director.set_plan(plan, Some(at));
        }
        // The monitor resolves the game's EE.log path; reading it takes the lock for a clone.
        let path = shared
            .lock()
            .ok()
            .and_then(|runtime| runtime.last_ee_log_path.clone());
        if let Some(path) = path {
            let follower = follower.get_or_insert_with(|| {
                let mut f = Follower::new(&path);
                f.set_relic_names(Some(relic_names(director.plan())));
                f
            });
            follower.set_path(path);
            let (status, events) = follower.poll();
            match status {
                Poll::Restored { .. } => director.restored(follower.state(), now),
                Poll::Reset => director.reset(),
                Poll::Missing | Poll::Tail => {}
            }
            for event in &events {
                director.on_event(event, follower.state(), now);
            }
            if let Some(names) = rewards.take() {
                director.set_reward_cards(names);
            }
            let card = director.card(follower.state(), now);
            if let Err(error) = writer.write(Feed::new(follower.state(), card.as_ref(), now)) {
                log::warn!("overlay feed: write failed: {error}");
            }
        }
        std::thread::park_timeout(POLL);
    }
    // Leave no stale card behind for a reader.
    let _ = fs::remove_file(writer.path());
}
