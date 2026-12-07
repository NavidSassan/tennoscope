//! F16 in the app: my needs as a file for my partner, their file into the planner file, and my
//! held relics ranked by both. It reads the same [`PlanInputs`](crate::PlanInputs) as the Planner
//! tab, so the duo ranking and the solo ranking can't disagree about what I need.

use std::collections::BTreeSet;

use duo_planner::{CardValue, DuoRelic, NeedList, NeedsError, propose_picks, rank_held};
use item_graph::ItemGraph;
use planner_state::{ItemPath, PartnerNeeds};
use relic_planner::{Scoring, Wants};
use serde::Serialize;
use thiserror::Error;

use crate::{AppCore, PlanInputs, PlanUnavailable};

/// Messages never repeat the file's content; [`NeedsError`] already holds to that.
#[derive(Debug, Error, PartialEq)]
pub enum DuoError {
    #[error("{}", match .0 {
        PlanUnavailable::NoPlannerFile => "the planner file is not open",
        PlanUnavailable::NoSync => "sync your inventory once first",
        PlanUnavailable::PlannerUnreadable => "the planner file could not be read",
        PlanUnavailable::NoGraph => "item data is still loading",
    })]
    Unavailable(PlanUnavailable),
    #[error(transparent)]
    Needs(#[from] NeedsError),
    #[error("the planner file could not be read or written")]
    Planner,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuoView {
    /// `None` until a partner's file is imported.
    pub partner: Option<DuoPartner>,
    /// My held relics that drop a part either of us needs, best first; empty without a partner.
    pub relics: Vec<DuoRelicView>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuoPartner {
    /// How many part paths the file listed. The paths themselves stay in the planner file.
    pub parts: usize,
    pub imported_at: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuoRelicView {
    #[serde(flatten)]
    pub relic: DuoRelic,
    /// The rewards either of us needs: the cards to take. Each player takes their own copy of the
    /// card they pick, so a reward both need is a card for both.
    pub rewards: Vec<DuoReward>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DuoReward {
    pub path: String,
    pub name: String,
    pub mine: bool,
    pub partner: bool,
    /// The card each player takes when several needed ones show: the one worth most to them.
    pub pick_mine: bool,
    pub pick_partner: bool,
}

fn known(graph: &ItemGraph) -> impl Fn(&str) -> bool + '_ {
    |path| graph.name_of(path).is_some()
}

impl AppCore {
    /// My needed-part paths for my top goal, as the file my partner imports.
    pub fn duo_export(&self) -> Result<String, DuoError> {
        let inputs = self.plan_inputs().map_err(DuoError::Unavailable)?;
        let paths = inputs.wants.iter().map(|(path, _)| path);
        Ok(NeedList::from_paths(paths, known(&inputs.graph))?.export())
    }

    /// Checks a partner's file against the item graph and stores it, replacing an earlier one.
    /// A refused file leaves the stored partner as it was.
    pub fn duo_import(&mut self, text: &str, now: i64) -> Result<DuoView, DuoError> {
        // The plan comes first: without it nothing can be ranked, and a refusal must never
        // follow a write.
        let inputs = self.plan_inputs().map_err(DuoError::Unavailable)?;
        let needs = NeedList::import(text, known(&inputs.graph))?;
        let parts = needs
            .parts()
            .map(ItemPath::new)
            .collect::<Result<BTreeSet<_>, _>>()
            .map_err(|_| DuoError::Planner)?;
        let planner = self
            .planner
            .as_mut()
            .ok_or(DuoError::Unavailable(PlanUnavailable::NoPlannerFile))?;
        planner
            .set_partner_needs(&parts, now)
            .map_err(|_| DuoError::Planner)?;
        let stored = planner
            .partner_needs()
            .map_err(|_| DuoError::Planner)?
            .ok_or(DuoError::Planner)?;
        Ok(ranked_view(&inputs, &stored))
    }

    pub fn duo_clear(&mut self) -> Result<DuoView, DuoError> {
        self.planner
            .as_mut()
            .ok_or(DuoError::Unavailable(PlanUnavailable::NoPlannerFile))?
            .clear_partner_needs()
            .map_err(|_| DuoError::Planner)?;
        self.duo_view()
    }

    pub fn duo_view(&self) -> Result<DuoView, DuoError> {
        let stored = self
            .planner
            .as_ref()
            .ok_or(DuoError::Unavailable(PlanUnavailable::NoPlannerFile))?
            .partner_needs()
            .map_err(|_| DuoError::Planner)?;
        let Some(stored) = stored else {
            return Ok(DuoView {
                partner: None,
                relics: Vec::new(),
            });
        };
        let inputs = self.plan_inputs().map_err(DuoError::Unavailable)?;
        Ok(ranked_view(&inputs, &stored))
    }
}

/// The held relics ranked for both players, from one set of plan inputs.
fn ranked_view(inputs: &PlanInputs, stored: &PartnerNeeds) -> DuoView {
    let partner = DuoPartner {
        parts: stored.parts.len(),
        imported_at: stored.imported_at,
    };
    let scoring = match inputs.settings.scoring {
        planner_state::Scoring::Chance => Scoring::Chance,
        planner_state::Scoring::Weighted => Scoring::Weighted,
    };
    let theirs = Wants::from_paths(
        stored.parts.iter().map(|part| part.as_str().to_owned()),
        scoring,
        &inputs.prices,
        &inputs.relics,
    );
    let relics = rank_held(&inputs.relics, &inputs.wants, &theirs, &inputs.held)
        .into_iter()
        .map(|relic| {
            let mut rewards = Vec::new();
            let mut cards = Vec::new();
            let listed = inputs
                .relics
                .iter()
                .find(|r| r.path == relic.path)
                .map(|r| r.rewards.as_slice())
                .unwrap_or_default();
            for reward in listed {
                let Some(path) = reward.path.as_deref() else {
                    continue;
                };
                let card = CardValue {
                    mine: inputs.wants.weight(path),
                    partner: theirs.weight(path),
                };
                if card.mine.is_none() && card.partner.is_none() {
                    continue;
                }
                cards.push(card);
                rewards.push(DuoReward {
                    path: path.to_owned(),
                    name: reward.name.clone(),
                    mine: card.mine.is_some(),
                    partner: card.partner.is_some(),
                    pick_mine: false,
                    pick_partner: false,
                });
            }
            let picks = propose_picks(&cards);
            if let Some(index) = picks.mine {
                rewards[index].pick_mine = true;
            }
            if let Some(index) = picks.partner {
                rewards[index].pick_partner = true;
            }
            DuoRelicView { relic, rewards }
        })
        .collect();
    DuoView {
        partner: Some(partner),
        relics,
    }
}
