use overlay_contexts::adapt::{PlannerInput, plan_for_goals};
use overlay_contexts::cards::Plan;

use crate::PlanInputs;

impl PlanInputs {
    /// The overlay shares the planner's resolved goal list and Foundry snapshot.
    pub fn overlay_plan(&self, now_ms: i64) -> Plan {
        let steering = self.steering();
        let goals = wishlist::wants(
            &steering.goals,
            &self.needs,
            self.settings.scoring,
            &self.prices,
            &self.relics,
        );
        let values = wishlist::Values {
            prices: &self.prices,
            ducats: &self.ducats,
            economy: self.settings.economy,
        };
        let mut plan = plan_for_goals(
            &PlannerInput {
                relics: &self.relics,
                plan: &steering.plan,
                wants: &steering.wants,
                prices: &self.prices,
                synced: Some(self.sync.info.observed_at as f64),
                sets: &self.sets.sets,
            },
            &goals,
            &self.held,
            &values,
        );
        plan.foundry = Some(crate::planner_foundry::foundry_view(self, now_ms));
        plan
    }
}
