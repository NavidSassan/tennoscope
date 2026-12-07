//! F13: what to sell, what to buy, how liquid a market is, what was traded, and what rivens fetch.
//!
//! Everything that decides is a pure function of its input, so the tests run on fixtures and the
//! decisions can be compared with plan.py's. The few functions that reach warframe.market take a
//! [`warframe_market::MarketTransport`], the same one the Orders page uses, so they share its pacer
//! (three requests a second across the whole process) and its reading of 429 as
//! [`warframe_market::MarketError::RateLimited`].
//!
//! Other players never pass through here. Market responses are parsed into structs that have no
//! field for a name or an id, and the trade ledger drops the counterparty while it reads the line.
#![forbid(unsafe_code)]

mod buy;
pub use buy::{BuyQuote, BuyReason, BuyVerdict, LotOffer, buy_verdict, executable_cost};

mod sell;
pub use sell::{Holding, SellList, SellRow, Verdict, sell_list};

mod liquidity;
pub use liquidity::{Liquidity, OrderBookDepth};

mod market;
pub use market::{
    OfferRefresh, RIVEN_SEARCH_GAP, fetch_order_book, fetch_riven_auctions, fetch_riven_catalog,
    live_offers, refresh_offers, refresh_order_books, refresh_riven_quotes, sell_offers_top,
};

mod cache;
pub use cache::{CacheAge, MARKET_QUOTE_MAX_AGE_SECS, MarketQuoteCache, QUOTE_CACHE_FILE};

mod ledger;
pub use ledger::{NameIndex, Trade, TradeLine, TradeLog};

mod rivens;
pub use rivens::{
    OwnedRiven, RivenAuction, RivenCatalog, RivenPrice, RivenQuote, RivenWeapon, price_riven,
};

/// How many ducats a player gives up one platinum for: plan.py's rule of thumb (`plan.py:1299`).
///
/// Shared with F17's G4 scoring, which values a part at `max(plat, ducats / DUCATS_PER_PLAT)` in
/// `Both`, so the sell list and the goal score agree about which parts are Baro's.
pub const DUCATS_PER_PLAT: f64 = 10.0;

/// G4: what the player is collecting currency for, as F3 stores it (`Settings.economy`).
///
/// Selectable, per review-notes: platinum is what buys missing parts, ducats are what Baro takes.
/// `Both` is plan.py's split, which sends a part to the kiosk when its ducats beat its plat by
/// [`DUCATS_PER_PLAT`] and to warframe.market otherwise. Re-exported so F13, F17 and the stored
/// setting are one type.
pub use planner_state::Economy as EconomyMode;
