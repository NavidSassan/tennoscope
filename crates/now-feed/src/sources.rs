//! The worldstate's half of F1's source records: Baro, Varzia, invasions, the Circuit and
//! Nightwave, for whoever asks "where can I get this path right now" (F1's `sources`, F6's
//! routes). Unlike the feed, this is not filtered by the goal.

use serde::{Deserialize, Serialize};

use crate::cache::{Freshness, FreshnessState};
use crate::feed::Catalog;
use crate::time::next_weekly_reset;
use crate::worldstate::{Currency, Vendor, WorldState, catalog_path, offers};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LiveSource {
    /// Baro or Varzia has it in stock now. A Varzia relic is keyed by its path without the
    /// refinement suffix.
    Vendor {
        vendor: Vendor,
        currency: Currency,
        cost: u64,
        /// Baro's credit price, on top of the ducats.
        credits: Option<u64>,
        until: Option<i64>,
    },
    /// An invasion side pays it out. Invasions carry no end time.
    Invasion {
        node: String,
        faction: Option<String>,
        completion: Option<f64>,
    },
    /// This week's Circuit offers it (`steel_path`: the Incarnon Genesis choices).
    Circuit { steel_path: bool, until: i64 },
    /// A Nightwave season is running. Not keyed by path: the worldstate lists the season's
    /// challenges, not Nora's offerings, so the catalog side attaches it to the items it knows
    /// Nora sells.
    Nightwave {
        season: Option<u32>,
        until: Option<i64>,
    },
}

/// Every Baro, Varzia, invasion and Circuit source live at `now`, as `(catalog path, source)`.
/// Invasions are left out when the data is not live, since they end without an expiry.
pub fn live_sources(
    world: &WorldState,
    freshness: &Freshness,
    catalog: &dyn Catalog,
    now: i64,
) -> Vec<(String, LiveSource)> {
    let mut out: Vec<(String, LiveSource)> = offers(world, now)
        .into_iter()
        .map(|offer| {
            (
                offer.item,
                LiveSource::Vendor {
                    vendor: offer.vendor,
                    currency: offer.currency,
                    cost: offer.cost,
                    credits: offer.credits,
                    until: offer.until,
                },
            )
        })
        .collect();

    if freshness.state(now) == FreshnessState::Live {
        for invasion in &world.invasions {
            if invasion.completed || invasion.completion.unwrap_or(0.0) >= 100.0 {
                continue;
            }
            for side in [&invasion.attacker, &invasion.defender]
                .into_iter()
                .flatten()
            {
                let Some(reward) = &side.reward else { continue };
                for item in &reward.counted_items {
                    let Some(raw) = item.unique_name.as_deref() else {
                        continue;
                    };
                    out.push((
                        catalog_path(raw),
                        LiveSource::Invasion {
                            node: invasion.node.clone(),
                            faction: side.faction.clone(),
                            completion: invasion.completion,
                        },
                    ));
                }
            }
        }
    }

    if let Some(cycle) = &world.duviri_cycle {
        let until = next_weekly_reset(world.timestamp.unwrap_or(now));
        if until > now {
            for choices in &cycle.choices {
                let steel_path = match choices.category.as_str() {
                    "normal" => false,
                    "hard" => true,
                    _ => continue,
                };
                for choice in &choices.choices {
                    let name = crate::feed::spaced(choice);
                    let lookup = if steel_path {
                        format!("{name} Incarnon Genesis")
                    } else {
                        name
                    };
                    if let Some(path) = crate::feed::unique_path(catalog, &lookup) {
                        out.push((path, LiveSource::Circuit { steel_path, until }));
                    }
                }
            }
        }
    }
    out
}

/// The running Nightwave season, if any.
pub fn nightwave_source(world: &WorldState, now: i64) -> Option<LiveSource> {
    let nightwave = world.nightwave.as_ref()?;
    let running = nightwave.activation.is_none_or(|at| at <= now)
        && nightwave.expiry.is_some_and(|until| now < until);
    running.then_some(LiveSource::Nightwave {
        season: nightwave.season,
        until: nightwave.expiry,
    })
}
