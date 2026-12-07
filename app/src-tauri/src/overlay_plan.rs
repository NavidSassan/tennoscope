//! F9's plan from the planner itself: F7's `AppCore::plan_inputs` (F3's latest sync, F4's sets,
//! F5's relic plan) adapted to the overlay's [`Plan`], with F8's NOW line built from the same
//! inputs. Recomputed only when the planner file changes (a sync was recorded, a goal or setting
//! changed) or while no plan is available yet; the NOW line is refreshed once a minute.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use overlay_contexts::{
    adapt::{PlannerInput, plan_from},
    cards::{NowLine, Plan},
    eelog::RelicNameFn,
};
use tauri::{AppHandle, Manager};

use super::SharedRuntime;
use crate::now_feed::{NowFeedState, PlannerSide, feed_for};

/// Retry while `plan_inputs` is unavailable (the item graph may still be loading).
const RETRY: Duration = Duration::from_secs(30);
const NOW_REFRESH: Duration = Duration::from_secs(60);
/// The NOW row shows at most this many entries.
const NOW_LINES: usize = 4;

pub struct PlannerPlans {
    shared: SharedRuntime,
    app: AppHandle,
    planner_file: PathBuf,
    seen: Option<SystemTime>,
    tried: Option<Instant>,
    /// The adapted plan without its NOW lines, its time, the relic names, and the feed's side.
    current: Option<(Plan, f64, RelicNameFn, Arc<PlannerSide>)>,
    now_at: Option<Instant>,
}

impl PlannerPlans {
    pub fn new(shared: SharedRuntime, app: AppHandle, app_data: &std::path::Path) -> Self {
        Self {
            shared,
            app,
            planner_file: app_core::planner_state::path_in(app_data),
            seen: None,
            tried: None,
            current: None,
            now_at: None,
        }
    }

    /// `Some` when the plan changed: the plan with its NOW lines, its time and the relic names
    /// for EE.log, or `None` when the planner has none.
    pub fn poll(&mut self) -> Option<Option<(Plan, f64, RelicNameFn)>> {
        let modified = std::fs::metadata(&self.planner_file)
            .and_then(|m| m.modified())
            .ok();
        let retry = self.current.is_none() && self.tried.is_none_or(|t| t.elapsed() >= RETRY);
        let mut changed = false;
        if self.tried.is_none() || modified != self.seen || retry {
            self.seen = modified;
            self.tried = Some(Instant::now());
            let before = self.current.is_some();
            self.current = self.compute();
            changed = self.current.is_some() || before;
        }
        let stale_now = self.now_at.is_none_or(|t| t.elapsed() >= NOW_REFRESH);
        if !(changed || self.current.is_some() && stale_now) {
            return None;
        }
        self.now_at = Some(Instant::now());
        Some(self.current.as_ref().map(|(plan, at, names, side)| {
            let mut plan = plan.clone();
            plan.now = Some(self.now_lines(side));
            (plan, *at, Arc::clone(names))
        }))
    }

    fn compute(&self) -> Option<(Plan, f64, RelicNameFn, Arc<PlannerSide>)> {
        // The planner pipeline runs under the runtime lock, as F7's own views do; only here,
        // on this worker's thread, and only when the planner file changed.
        let runtime = self.shared.lock().ok()?;
        let inputs = runtime.core.plan_inputs().ok()?;
        let synced = inputs.sync.info.observed_at as f64;
        // The picker, the best reward and the next relic follow the whole goal list (F17).
        let steering = inputs.steering();
        let plan = plan_from(&PlannerInput {
            relics: &inputs.relics,
            plan: &steering.plan,
            wants: &steering.wants,
            prices: &inputs.prices,
            synced: Some(synced),
            sets: &inputs.sets.sets,
        });
        let side = Arc::new(app_core::now_inputs::now_inputs(&inputs));
        // F1 decodes EE.log's projection paths, Requiem's included.
        let graph = Arc::clone(&inputs.graph);
        let names: RelicNameFn =
            Arc::new(move |path: &str| graph.decode_relic(path).and_then(|relic| relic.base));
        drop(runtime);
        let at = self
            .seen
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .map_or(synced, |d| d.as_secs_f64());
        Some((plan, at, names, side))
    }

    fn now_lines(&self, side: &PlannerSide) -> Vec<NowLine> {
        let Some(state) = self.app.try_state::<NowFeedState>() else {
            return Vec::new();
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        feed_for(&state, Some(side), now)
            .entries
            .into_iter()
            .filter(|entry| !entry.short.is_empty())
            .take(NOW_LINES)
            .map(|entry| NowLine {
                short: entry.short,
                expires: entry.expires_at,
            })
            .collect()
    }
}
