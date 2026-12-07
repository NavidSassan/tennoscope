//! F9: the overlay feed worker. Follows EE.log for the screen context (host and client), picks the
//! card for it and writes `overlay-feed.json` in the app data directory for the native Wayland
//! layer-shell drawer. A regular Tauri window cannot overlay a fullscreen game there.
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

/// The game process the monitor confirmed and the EE.log path it resolved for that process, set
/// together on every poll. `None`: no game. `Some((pid, None))`: a game whose log isn't known.
/// Never a path from an earlier process.
#[derive(Clone, Default)]
pub struct GameLogSlot(Arc<Mutex<Option<GameLog>>>);

/// A game process's pid and the EE.log path resolved for it.
pub type GameLog = (u32, Option<PathBuf>);

impl GameLogSlot {
    pub fn set(&self, game: Option<GameLog>) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = game;
        }
    }

    fn get(&self) -> Option<GameLog> {
        self.0.lock().ok().and_then(|slot| slot.clone())
    }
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

/// A plan with when it was made and how EE.log's projection paths name relics under it.
type Sourced = (Plan, f64, RelicNameFn);

/// The worker's state between polls.
struct Worker {
    plans: PlanSource,
    /// F7's planner, when the app runs (tests leave it out).
    planner: Option<crate::overlay_plan::PlannerPlans>,
    file_plan: Option<Sourced>,
    planner_plan: Option<Sourced>,
    director: Director,
    /// The log followed, with the process it belongs to.
    follower: Option<(u32, Follower)>,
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
            planner: None,
            file_plan: None,
            planner_plan: None,
            names: relic_names(director.plan()),
            director,
            follower: None,
        }
    }

    /// The planner's plan wins; `overlay-plan.json` stands in while it has none.
    fn refresh_plan(&mut self) {
        let mut changed = false;
        if let Some((plan, at)) = self.plans.poll() {
            self.file_plan = plan.map(|plan| {
                let names = relic_names(&plan);
                (plan, at, names)
            });
            changed = true;
        }
        if let Some(update) = self.planner.as_mut().and_then(|p| p.poll()) {
            self.planner_plan = update;
            changed = true;
        }
        if !changed {
            return;
        }
        match self.planner_plan.as_ref().or(self.file_plan.as_ref()) {
            Some((plan, at, names)) => {
                self.director.set_plan(plan.clone(), Some(*at));
                self.names = Arc::clone(names);
            }
            None => {
                self.director.clear_plan();
                self.names = relic_names(self.director.plan());
            }
        }
        if let Some((_, follower)) = &mut self.follower {
            follower.set_relic_names(Some(Arc::clone(&self.names)));
        }
    }

    /// One poll. `game`: the running game's pid and its own EE.log (see [`GameLogSlot`]).
    /// Returns the feed to write, or `None` when nothing is live (the file must go).
    fn step(
        &mut self,
        game: Option<(u32, &Path)>,
        rewards: Option<Vec<RewardCard>>,
        now: f64,
    ) -> Option<Feed> {
        self.refresh_plan();
        let Some((pid, log)) = game else {
            self.detach();
            return None;
        };
        if self
            .follower
            .as_ref()
            .is_some_and(|(at, f)| *at != pid || f.path() != log)
        {
            self.detach(); // another game process, another log
        }
        // After any detach, and kept through the bootstrap: recognition publishes once per screen.
        if let Some(cards) = rewards {
            self.director.set_reward_cards(cards, now);
        }
        let names = &self.names;
        let (_, follower) = self.follower.get_or_insert_with(|| {
            let mut f = Follower::new(log);
            f.set_relic_names(Some(Arc::clone(names)));
            (pid, f)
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
pub fn run(
    app: tauri::AppHandle,
    shared: SharedRuntime,
    generation: MonitorGeneration,
    game: GameLogSlot,
    rewards: RewardCardSlot,
) {
    let Some(app_data) = shared.lock().ok().map(|runtime| runtime.app_data.clone()) else {
        return;
    };
    let mut writer = FeedWriter::new(app_data.join(FEED_FILE), HEARTBEAT_S);
    let mut worker = Worker::new(app_data.join(PLAN_FILE));
    worker.planner = Some(crate::overlay_plan::PlannerPlans::new(
        Arc::clone(&shared),
        app,
        &app_data,
    ));
    #[cfg(target_os = "linux")]
    let mut drawer = None;
    while generation.is_current() {
        let game = game.get();
        let log = game
            .as_ref()
            .and_then(|(pid, path)| Some((*pid, path.as_deref()?)));
        let result = match worker.step(log, rewards.take(), unix_now()) {
            Some(feed) => writer.write(feed).map(|_written| {
                #[cfg(target_os = "linux")]
                if _written {
                    // Keep the handle for this feed generation, including quiet periods.
                    drawer.get_or_insert_with(|| {
                        overlay_drawer::Drawer::start(writer.path().to_owned(), false)
                            .unwrap_or_else(|error| {
                                log::warn!("could not start planner overlay drawer: {error}");
                                None
                            })
                    });
                }
            }),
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
    use overlay_contexts::{cards::CardKind, eelog::Context};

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
    /// Steps until the restore is done. The clock stands still meanwhile: how many polls a
    /// restore takes depends on the machine (each poll parses for a few milliseconds of real
    /// time), so a clock that moved per poll would run the reward hold out on a busy one.
    fn attach(worker: &mut Worker, log: &Path, now: f64) -> Feed {
        for _ in 0..500 {
            if let Some(feed) = worker.step(Some((1, log)), None, now) {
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
        assert_eq!(worker.step(Some((1, &log)), None, 1300.0), None);
        assert_eq!(worker.step(Some((1, &log)), None, 1301.0), None);

        // A new process with another log: the old session's context doesn't carry over.
        let other = dir.path().join("EE2.log");
        fs::write(&other, &CLIENT[..CLIENT.find("\n").unwrap() + 1]).unwrap();
        let feed = attach(&mut worker, &other, 1400.0);
        assert_ne!(feed.context, Context::RewardScreen);
        assert!(feed.card.is_none());
    }

    /// Recognition publishes once per screen, possibly while a big log is still being read: the
    /// publication survives the bootstrap and the first live feed carries the TAKE card.
    #[test]
    fn a_reward_publication_survives_the_bootstrap() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(PLAN_FILE),
            include_str!("../../../crates/overlay-contexts/tests/fixtures/summary_overlay.json"),
        )
        .unwrap();
        let log = dir.path().join("EE.log");
        let mut text = String::new();
        while text.len() < 5 << 20 {
            text.push_str("0.001 Sys [Info]: noise before the session\r\n");
        }
        text.push_str(&reward_screen_log());
        fs::write(&log, text).unwrap();
        let mut worker = Worker::new(dir.path().join(PLAN_FILE));
        let cards = vec![RewardCard::resolved(
            "Kronen Prime Blade",
            vec!["/Lotus/Types/Recipes/Weapons/WeaponParts/KronenPrimeBlade".to_owned()],
        )];
        assert_eq!(worker.step(Some((1, &log)), Some(cards), 1000.0), None);
        let feed = attach(&mut worker, &log, 1001.0);
        assert_eq!(feed.context, Context::RewardScreen);
        let card = feed.card.expect("the TAKE card");
        assert!(card.rows[0].text.contains("Kronen Prime Blade"), "{card:?}");
        // Another process: the publication is gone with its session.
        let other = dir.path().join("EE2.log");
        fs::write(&other, reward_screen_log()).unwrap();
        let mut feed = None;
        for i in 0..50 {
            feed = worker.step(Some((2, &other)), None, 1100.0 + f64::from(i));
            if feed.is_some() {
                break;
            }
        }
        // No pick from the other session's cards; the screen may still name the next relic.
        assert!(
            feed.unwrap()
                .card
                .is_none_or(|card| card.kind != CardKind::Reward)
        );
    }

    /// The client log's lines with `lo < t <= hi` (untimed lines follow their timed line).
    fn client_between(lo: f64, hi: f64) -> String {
        let mut t = 0.0;
        CLIENT
            .split_inclusive('\n')
            .filter(|line| {
                if let Some(at) = line.split(' ').next().and_then(|h| h.parse::<f64>().ok()) {
                    t = at;
                }
                t > lo && t <= hi
            })
            .collect()
    }

    /// The reward screen opens while a big log is still being restored, and recognition
    /// publishes during the restore: the open line arrives as a live event after the restore,
    /// and the TAKE card shows from that one publication. Its close drops it.
    #[test]
    fn a_screen_opened_during_the_restore_keeps_its_publication() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join(PLAN_FILE),
            include_str!("../../../crates/overlay-contexts/tests/fixtures/summary_overlay.json"),
        )
        .unwrap();
        let log = dir.path().join("EE.log");
        let mut text = String::new();
        while text.len() < 5 << 20 {
            text.push_str("0.001 Sys [Info]: noise before the session\r\n");
        }
        text.push_str(&client_between(-1.0, 1570.0)); // up to just before the screen opens
        fs::write(&log, text).unwrap();
        let mut worker = Worker::new(dir.path().join(PLAN_FILE));
        assert_eq!(worker.step(Some((1, &log)), None, 1000.0), None);
        // The screen opens; recognition publishes on the second restore step.
        append_to(&log, &client_between(1570.0, 1580.0));
        let cards = vec![RewardCard::resolved(
            "Kronen Prime Blade",
            vec!["/Lotus/Types/Recipes/Weapons/WeaponParts/KronenPrimeBlade".to_owned()],
        )];
        assert_eq!(worker.step(Some((1, &log)), Some(cards), 1001.0), None);
        let mut feed = attach(&mut worker, &log, 1002.0);
        // The restore ended at its starting size; the open line comes as a live line.
        for i in 0..5 {
            if feed.context == Context::RewardScreen {
                break;
            }
            // Seconds after the read, while the screen it read is still up: a minute later the
            // card would rightly have moved on to the next relic.
            feed = worker
                .step(Some((1, &log)), None, 1003.0 + f64::from(i))
                .unwrap();
        }
        assert_eq!(feed.context, Context::RewardScreen);
        assert_eq!(feed.card.expect("the TAKE card").kind, CardKind::Reward);
        // The screen closes: no advice from this publication afterwards.
        append_to(&log, &client_between(1580.0, 1650.0));
        for i in 0..5 {
            let feed = worker
                .step(Some((1, &log)), None, 1070.0 + f64::from(i))
                .unwrap();
            assert_ne!(feed.context, Context::RewardScreen);
            assert!(feed.card.is_none_or(|c| c.kind != CardKind::Reward));
        }
    }

    /// Open and close both land during the restore: caught up live, they leave no advice.
    #[test]
    fn a_screen_opened_and_closed_during_the_restore_leaves_no_advice() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("EE.log");
        let mut text = String::new();
        while text.len() < 5 << 20 {
            text.push_str("0.001 Sys [Info]: noise before the session\r\n");
        }
        text.push_str(&client_between(-1.0, 1570.0));
        fs::write(&log, text).unwrap();
        let mut worker = Worker::new(dir.path().join(PLAN_FILE));
        assert_eq!(worker.step(Some((1, &log)), None, 1000.0), None);
        append_to(&log, &client_between(1570.0, 1650.0));
        let cards = vec![RewardCard::resolved(
            "Kronen Prime Blade",
            vec!["/Lotus/Types/Recipes/Weapons/WeaponParts/KronenPrimeBlade".to_owned()],
        )];
        worker.step(Some((1, &log)), Some(cards), 1001.0);
        attach(&mut worker, &log, 1002.0);
        for i in 0..5 {
            let feed = worker
                .step(Some((1, &log)), None, 1060.0 + f64::from(i))
                .unwrap();
            assert!(feed.card.is_none_or(|c| c.kind != CardKind::Reward));
        }
    }

    fn append_to(path: &Path, text: &str) {
        use std::io::Write;
        let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
        f.write_all(text.as_bytes()).unwrap();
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
