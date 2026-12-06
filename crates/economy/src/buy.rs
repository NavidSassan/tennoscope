//! Whether a missing item is cheaper to buy than to farm.
//!
//! F6's routes carry both sides of the comparison: a Buy route with the live and daily price, and
//! relic and farm routes with the expected runs for the whole count. This decides between them in
//! one place, so the Routes view and anything else that asks give the same answer. There is no
//! reference in plan.py, which never compares the two.
//!
//! A run is converted to plat at the player's own rate (`plat_per_run`, an F3 setting), because
//! "cheaper" between platinum and time only means something at a price the player sets.

use serde::Serialize;

/// What F6 knows about one missing item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuyQuote {
    /// The lowest live in-game sell order for one copy.
    pub unit_live: Option<u32>,
    /// The daily price for one copy, used only when no live order was read.
    pub unit_daily: Option<f64>,
    pub count: u32,
    /// Expected runs to farm the whole `count` by the cheapest farm or relic route. `None` when the
    /// item has no such route (vaulted, or only sold).
    pub farm_runs: Option<f64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BuyReason {
    /// Nothing in the game drops it any more; trading is the only route.
    NoFarmRoute,
    /// It drops, but buying costs less than the runs it takes at the player's rate.
    CheaperThanFarming,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct BuyVerdict {
    /// Plat for the whole count.
    pub cost: u32,
    /// Whether `cost` comes from a live order; `false` means the daily price.
    pub live: bool,
    /// The runs, in plat at the player's rate, that buying saves.
    pub farm_cost: Option<f64>,
    pub reason: BuyReason,
}

/// `Some` when buying is the better route, `None` when farming wins or nothing is priced.
///
/// Ties go to buying: equal cost in plat is a saving in time.
pub fn buy_verdict(quote: &BuyQuote, plat_per_run: f64) -> Option<BuyVerdict> {
    let count = quote.count.max(1);
    let (unit, live) = match (quote.unit_live, quote.unit_daily) {
        (Some(live), _) if live > 0 => (f64::from(live), true),
        (_, Some(daily)) if daily.is_finite() && daily > 0.0 => (daily.round().max(1.0), false),
        _ => return None,
    };
    let cost = unit * f64::from(count);
    let cost = u32::try_from(cost as u64).unwrap_or(u32::MAX);
    let Some(runs) = quote
        .farm_runs
        .filter(|runs| runs.is_finite() && *runs > 0.0)
    else {
        return Some(BuyVerdict {
            cost,
            live,
            farm_cost: None,
            reason: BuyReason::NoFarmRoute,
        });
    };
    let farm_cost = runs * plat_per_run.max(0.0);
    (f64::from(cost) <= farm_cost).then_some(BuyVerdict {
        cost,
        live,
        farm_cost: Some(farm_cost),
        reason: BuyReason::CheaperThanFarming,
    })
}
