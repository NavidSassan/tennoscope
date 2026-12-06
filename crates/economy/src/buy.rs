//! Whether a missing item is cheaper to buy than to farm.
//!
//! F6's routes carry both sides of the comparison: a Buy route with the live and daily price, and
//! relic and farm routes with the expected runs for the whole count. This decides between them in
//! one place, so the Routes view and anything else that asks give the same answer. There is no
//! reference in plan.py, which never compares the two.
//!
//! A run is converted to plat at the player's own rate (`plat_per_run`, an F3 setting), because
//! "cheaper" between platinum and time only means something at a price the player sets.
//!
//! Only an executable price can say buying is cheaper: what live sell orders, bought in their
//! whole lots, actually charge for the count. A seller asking 18p for a lot of six does not sell one
//! for 3p. The daily price is an estimate; it may stand in when buying is the only route, marked
//! as such, but never wins against farming.

use serde::{Deserialize, Serialize};

/// One live in-game sell order, as warframe.market lists it: `platinum` buys `per_trade` units,
/// and `quantity` units are on offer in total.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LotOffer {
    pub platinum: u32,
    pub per_trade: u32,
    pub quantity: u32,
}

/// What F6 knows about one missing item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuyQuote<'a> {
    /// The live in-game sell orders for it.
    pub live: &'a [LotOffer],
    /// The daily price for one copy: an estimate, not an offer.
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
    /// Plat for the whole count, unrounded; the view formats it.
    pub cost: f64,
    /// `true` when `cost` is the daily price times the count rather than live orders.
    pub estimate: bool,
    /// The runs, in plat at the player's rate, that buying saves.
    pub farm_cost: Option<f64>,
    pub reason: BuyReason,
}

/// The least the live orders charge for `count` units, buying whole lots, or `None` when they
/// cannot supply that many.
///
/// The exact minimum over whole lots (each lot may overshoot the count), so the cost reported is
/// one the player can actually pay and never a per-unit quotient nobody sells at. A bounded
/// knapsack over units held, capped at `count`: the top orders are at most five and a count is a
/// handful of copies, so this is a few hundred steps.
pub fn executable_cost(offers: &[LotOffer], count: u32) -> Option<u64> {
    let count = count.max(1) as usize;
    // best[units] = least plat for `units` copies, where `count` stands for "count or more".
    let mut best: Vec<Option<u64>> = vec![None; count + 1];
    best[0] = Some(0);
    for offer in offers {
        if offer.platinum == 0 || offer.per_trade == 0 {
            continue;
        }
        let per_trade = offer.per_trade as usize;
        let lots = (offer.quantity / offer.per_trade).min(count.div_ceil(per_trade) as u32);
        for _ in 0..lots {
            for units in (0..=count).rev() {
                let Some(cost) = best[units] else { continue };
                if units == count {
                    continue;
                }
                let next = (units + per_trade).min(count);
                let candidate = cost + u64::from(offer.platinum);
                if best[next].is_none_or(|seen| candidate < seen) {
                    best[next] = Some(candidate);
                }
            }
        }
    }
    best[count]
}

/// `Some` when buying is the better route, `None` when farming wins or nothing is priced.
///
/// Ties go to buying: equal cost in plat is a saving in time.
pub fn buy_verdict(quote: &BuyQuote, plat_per_run: f64) -> Option<BuyVerdict> {
    let count = quote.count.max(1);
    let farm_cost = quote
        .farm_runs
        .filter(|runs| runs.is_finite() && *runs > 0.0)
        .map(|runs| runs * plat_per_run.max(0.0));
    if let Some(cost) = executable_cost(quote.live, count) {
        let cost = cost as f64;
        return match farm_cost {
            None => Some(BuyVerdict {
                cost,
                estimate: false,
                farm_cost: None,
                reason: BuyReason::NoFarmRoute,
            }),
            Some(farm) => (cost <= farm).then_some(BuyVerdict {
                cost,
                estimate: false,
                farm_cost: Some(farm),
                reason: BuyReason::CheaperThanFarming,
            }),
        };
    }
    // An estimate only fills in where trading is the only route at all.
    let daily = quote
        .unit_daily
        .filter(|daily| daily.is_finite() && *daily > 0.0)?;
    farm_cost.is_none().then_some(BuyVerdict {
        cost: daily * f64::from(count),
        estimate: true,
        farm_cost: None,
        reason: BuyReason::NoFarmRoute,
    })
}
