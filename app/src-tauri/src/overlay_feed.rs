//! F9: the overlay feed worker. Follows EE.log for the screen context (host and client), picks the
//! card for it and writes `overlay-feed.json` in the app data directory, read-only for overlays
//! drawn outside TennoScope (the GTK layer-shell overlay on Hyprland, where TennoScope's XWayland
//! window is not drawn over a fullscreen game; review-notes amendment 6).
//!
//! Runs on its own thread, once a second, inside the monitor's generation: never on the UI thread,
//! never touching the game, and only when the access mode allows observing EE.log. It does not
//! change TennoScope's own reward and kiosk overlays.
//!
//! The feed exists only while it is live: with no game running, no log, or a state still being
//! rebuilt from the log, the file is removed and the session's state starts over.
//!
//! The plan comes from `overlay-plan.json` next to the feed when present (the `summary.json`
//! shape, so the Python planner's output works as is); without it the context still flows and
//! the cards that need a plan say it is unknown.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use overlay_contexts::{
    cards::{Director, Plan, RewardCard},
    eelog::RelicNameFn,
    feed::{FEED_FILE, Feed, FeedWriter},
    follower::{Follower, Poll},
};
use warframe_acquisition::CatalogIndex;

use super::SharedRuntime;
use crate::monitor::MonitorGeneration;

pub const PLAN_FILE: &str = "overlay-plan.json";
const POLL: Duration = Duration::from_secs(1);
/// Rewrite the feed at least this often so a reader can tell TennoScope stopped.
const HEARTBEAT_S: f64 = 5.0;

#[derive(Default)]
struct SlotInner {
    names: Option<Vec<String>>,
    catalog: Option<Arc<CatalogIndex>>,
}

/// The reward card names TennoScope's reward recognition published, for O2. The worker resolves
/// them to catalog paths, off the monitor's thread.
#[derive(Clone, Default)]
pub struct RewardCardSlot(Arc<Mutex<SlotInner>>);

impl RewardCardSlot {
    pub fn set_catalog(&self, catalog: Option<Arc<CatalogIndex>>) {
        if let Ok(mut slot) = self.0.lock() {
            slot.catalog = catalog;
        }
    }

    pub fn set(&self, names: Vec<String>) {
        if let Ok(mut slot) = self.0.lock() {
            slot.names = Some(names);
        }
    }

    /// The published cards with their catalog paths. A name the catalog doesn't know, or knows
    /// as more than one part, keeps no paths (O2 leaves it unknown).
    fn take(&self) -> Option<Vec<RewardCard>> {
        let (names, catalog) = {
            let mut slot = self.0.lock().ok()?;
            (slot.names.take()?, slot.catalog.clone())
        };
        Some(
            names
                .into_iter()
                .map(|name| {
                    let paths = catalog
                        .as_ref()
                        .map(|c| c.paths_for_name(&name))
                        .unwrap_or_default();
                    RewardCard::resolved(name, paths)
                })
                .collect(),
        )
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
    polled: bool,
}

impl PlanSource {
    /// `Some` on a change: the plan (`None`: no file, or unreadable) and when it was written.
    fn poll(&mut self) -> Option<(Option<Plan>, f64)> {
        let modified = mtime(&self.path);
        if self.polled && modified == self.seen {
            return None;
        }
        self.polled = true;
        self.seen = modified;
        let plan = fs::read(&self.path).ok().and_then(|bytes| {
            serde_json::from_slice::<Plan>(&bytes)
                .map_err(|error| log::warn!("overlay feed: {PLAN_FILE} unreadable: {error}"))
                .ok()
        });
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

/// The worker's state between polls.
struct Worker {
    plans: PlanSource,
    director: Director,
    follower: Option<Follower>,
    names: RelicNameFn,
}

impl Worker {
    fn new(plan_path: PathBuf) -> Self {
        let mut director = Director::default();
        director.clear_plan();
        Self {
            plans: PlanSource {
                path: plan_path,
                seen: None,
                polled: false,
            },
            names: relic_names(director.plan()),
            director,
            follower: None,
        }
    }

    /// One poll. `log`: the running game's EE.log, `None` when no game runs. Returns the feed to
    /// write, or `None` when nothing is live (the file must go).
    fn step(
        &mut self,
        log: Option<&Path>,
        rewards: Option<Vec<RewardCard>>,
        now: f64,
    ) -> Option<Feed> {
        if let Some((plan, at)) = self.plans.poll() {
            match plan {
                Some(plan) => self.director.set_plan(plan, Some(at)),
                None => self.director.clear_plan(),
            }
            self.names = relic_names(self.director.plan());
            if let Some(follower) = &mut self.follower {
                follower.set_relic_names(Some(Arc::clone(&self.names)));
            }
        }
        let Some(log) = log else {
            self.detach();
            return None;
        };
        if self.follower.as_ref().is_some_and(|f| f.path() != log) {
            self.detach(); // another game process, another log
        }
        let names = &self.names;
        let follower = self.follower.get_or_insert_with(|| {
            let mut f = Follower::new(log);
            f.set_relic_names(Some(Arc::clone(names)));
            f
        });
        let (status, events) = follower.poll();
        match status {
            Poll::Missing => {
                self.detach();
                return None;
            }
            Poll::Restoring => return None,
            Poll::Restored { .. } => self.director.restored(follower.state(), now),
            Poll::Reset => self.director.reset(),
            Poll::Tail => {}
        }
        for event in &events {
            self.director.on_event(event, follower.state(), now);
        }
        if let Some(cards) = rewards {
            self.director.set_reward_cards(cards);
        }
        let card = self.director.card(follower.state(), now);
        Some(Feed::new(follower.state(), card.as_ref(), now))
    }

    /// Forget the session: the next log is read from the start, with fresh per-session state.
    fn detach(&mut self) {
        if self.follower.take().is_some() {
            self.director.reset();
        }
    }
}

/// The worker body. Returns when the monitor generation ends.
pub fn run(shared: SharedRuntime, generation: MonitorGeneration, rewards: RewardCardSlot) {
    let Some(app_data) = shared.lock().ok().map(|runtime| runtime.app_data.clone()) else {
        return;
    };
    let mut writer = FeedWriter::new(app_data.join(FEED_FILE), HEARTBEAT_S);
    let mut worker = Worker::new(app_data.join(PLAN_FILE));
    while generation.is_current() {
        // The monitor resolves the game's EE.log path; reading it takes the lock for a clone. The
        // path outlives the game, so it counts only while the game runs.
        let log = shared.lock().ok().and_then(|runtime| {
            runtime
                .game_running
                .then(|| runtime.last_ee_log_path.clone())
                .flatten()
        });
        // Taken every poll, so names from an earlier session never reach the next one.
        let cards = rewards.take();
        let result = match worker.step(log.as_deref(), cards, unix_now()) {
            Some(feed) => writer.write(feed).map(drop),
            None => writer.clear(),
        };
        if let Err(error) = result {
            log::warn!("overlay feed: write failed: {error}");
        }
        std::thread::park_timeout(POLL);
    }
    // Leave no stale card behind for a reader.
    let _ = writer.clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use overlay_contexts::eelog::Context;

    const CLIENT: &str =
        include_str!("../../../crates/overlay-contexts/tests/fixtures/eelog_client_fissure.log");

    /// The client log up to its reward screen (1580 s).
    fn reward_screen_log() -> String {
        CLIENT
            .split_inclusive('\n')
            .take_while(|line| {
                line.split(' ')
                    .next()
                    .and_then(|t| t.parse::<f64>().ok())
                    .is_none_or(|t| t <= 1580.0)
            })
            .collect()
    }

    /// Steps until the bootstrap finished; returns the first live feed.
    fn attach(worker: &mut Worker, log: &Path, now: f64) -> Feed {
        for i in 0..50 {
            if let Some(feed) = worker.step(Some(log), None, now + f64::from(i)) {
                return feed;
            }
        }
        panic!("never restored");
    }

    #[test]
    fn the_feed_goes_with_the_game_and_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("EE.log");
        fs::write(&log, reward_screen_log()).unwrap();
        let mut worker = Worker::new(dir.path().join(PLAN_FILE));
        let feed = attach(&mut worker, &log, 1000.0);
        assert_eq!(feed.context, Context::RewardScreen);

        // The game exits: nothing live, however long it stays gone.
        for t in 0..10 {
            assert_eq!(worker.step(None, None, 1100.0 + f64::from(t)), None);
        }
        // Back with the same (old) log: the state is rebuilt, not renewed from the last session.
        let feed = attach(&mut worker, &log, 1200.0);
        assert_eq!(feed.context, Context::RewardScreen);

        // The log is unlinked while the game runs: nothing live.
        fs::remove_file(&log).unwrap();
        assert_eq!(worker.step(Some(&log), None, 1300.0), None);
        assert_eq!(worker.step(Some(&log), None, 1301.0), None);

        // A new process with another log: the old session's context doesn't carry over.
        let other = dir.path().join("EE2.log");
        fs::write(&other, &CLIENT[..CLIENT.find("\n").unwrap() + 1]).unwrap();
        let feed = attach(&mut worker, &other, 1400.0);
        assert_ne!(feed.context, Context::RewardScreen);
        assert!(feed.card.is_none());
    }

    #[test]
    fn a_missing_or_unreadable_plan_is_unknown_not_empty() {
        let dir = tempfile::tempdir().unwrap();
        let mut worker = Worker::new(dir.path().join(PLAN_FILE));
        worker.step(None, None, 0.0);
        assert!(!worker.director.plan_loaded());
        fs::write(dir.path().join(PLAN_FILE), "{}").unwrap();
        worker.plans.seen = None; // the test writes within the mtime's resolution
        worker.step(None, None, 1.0);
        assert!(worker.director.plan_loaded());
        fs::write(dir.path().join(PLAN_FILE), "not json").unwrap();
        worker.plans.seen = None;
        worker.step(None, None, 2.0);
        assert!(!worker.director.plan_loaded());
    }

    #[test]
    fn reward_names_resolve_to_catalog_paths_on_take() {
        let slot = RewardCardSlot::default();
        assert_eq!(slot.take(), None);
        slot.set(vec!["Forma Blueprint".to_owned()]);
        // No catalog: the name stays, without paths.
        assert_eq!(
            slot.take(),
            Some(vec![RewardCard::resolved("Forma Blueprint", Vec::new())])
        );
        assert_eq!(slot.take(), None);
    }
}
