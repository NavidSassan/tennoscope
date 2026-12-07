//! How easily an item turns into plat: who is trading it now, and how much of it trades a month.
//!
//! Two sources, because neither answers alone. The live order book (`/v2/orders/item…`) says how
//! many orders are open and how many of their owners are in game right now. The daily dump's trade
//! rate (`PriceTable::monthly_trades`) says how much actually changes hands: a market with sixty
//! sellers and two trades a month is not liquid, however many listings it carries.

use serde::{Deserialize, Serialize};
use warframe_market::MarketError;

/// Open orders for one listing, counted from the full order book.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct OrderBookDepth {
    /// Visible sell orders from players seen in the last 48 hours, the window the endpoint returns.
    pub sell_orders: u32,
    /// Of those, the ones whose owner is in game now: the orders a buyer can act on this minute.
    pub sell_ingame: u32,
    /// Units on offer across every visible sell order.
    pub sell_units: u32,
    pub buy_orders: u32,
    pub buy_ingame: u32,
}

#[derive(Deserialize)]
struct BookResponse {
    data: Vec<BookOrder>,
}

/// An order with only what counts it. There is no field for the owner's name or id, so serde
/// drops them while reading and they never exist in this process as values.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BookOrder {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    visible: bool,
    #[serde(default)]
    quantity: u32,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    rank: Option<u32>,
    #[serde(default)]
    user: Option<BookUser>,
}

#[derive(Deserialize)]
struct BookUser {
    #[serde(default)]
    status: String,
}

impl OrderBookDepth {
    /// Count a `/v2/orders/item/{slug}` body, keeping only orders for `subtype` and `rank` when
    /// those are given: a relic's refinements and a mod's ranks are separate markets.
    pub fn from_response(
        body: &[u8],
        subtype: Option<&str>,
        rank: Option<u32>,
    ) -> Result<Self, MarketError> {
        let book: BookResponse =
            serde_json::from_slice(body).map_err(|_| MarketError::Malformed)?;
        let mut depth = Self::default();
        for order in book.data {
            if !order.visible
                || subtype.is_some_and(|wanted| order.subtype.as_deref() != Some(wanted))
                || rank.is_some_and(|wanted| order.rank.unwrap_or(0) != wanted)
            {
                continue;
            }
            let ingame = order.user.is_some_and(|user| user.status == "ingame");
            match order.kind.as_str() {
                "sell" => {
                    depth.sell_orders += 1;
                    depth.sell_ingame += u32::from(ingame);
                    depth.sell_units = depth.sell_units.saturating_add(order.quantity);
                }
                "buy" => {
                    depth.buy_orders += 1;
                    depth.buy_ingame += u32::from(ingame);
                }
                _ => {}
            }
        }
        Ok(depth)
    }
}

/// One item's liquidity, as the Economy view shows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Liquidity {
    pub path: String,
    /// `None` until the order book is read for this item; it is read on request, not for every row.
    pub book: Option<OrderBookDepth>,
    /// Completed trades a month, from the daily dumps. `None` when no dump has seen one.
    pub monthly_trades: Option<u32>,
    /// How many months the market needs to absorb `held` copies at its trade rate, when known.
    pub months_to_sell: Option<f64>,
}

impl Liquidity {
    pub fn new(
        path: &str,
        held: u32,
        book: Option<OrderBookDepth>,
        monthly_trades: Option<u32>,
    ) -> Self {
        Self {
            path: path.to_owned(),
            book,
            monthly_trades,
            months_to_sell: monthly_trades
                .filter(|trades| *trades > 0)
                .map(|trades| f64::from(held) / f64::from(trades)),
        }
    }
}
