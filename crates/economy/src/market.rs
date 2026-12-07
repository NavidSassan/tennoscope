//! The few reads F13 makes from warframe.market, all through the Orders page's transport.
//!
//! The transport paces every request against the process-wide budget (three a second), so these
//! functions only decide what to ask. A 429 is [`MarketError::RateLimited`], as everywhere else in
//! TennoScope, and a batch stops at the first one rather than spending the rest of its requests
//! against a server that has asked it to stop.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Deserialize;
use warframe_market::{
    API_V1, API_V2, MarketError, MarketItems, MarketRequest, MarketResponse, MarketTransport,
    Method,
};

use crate::{LotOffer, MarketQuoteCache, OrderBookDepth, RivenAuction, RivenCatalog};

/// warframe.market expects its contract (auction) search to see roughly 10 to 20 requests a
/// minute (docs.warframe.market, Rules). Four seconds apart is fifteen a minute at most.
pub const RIVEN_SEARCH_GAP: Duration = Duration::from_secs(4);

/// Only auction searches wait out the extra gap. Sleeping on the shared pacer would delay
/// reward-screen prices by several seconds; the transport still takes a regular slot per read.
static AUCTION_SEARCH: Mutex<Option<Instant>> = Mutex::new(None);

fn get(transport: &dyn MarketTransport, url: String) -> Result<MarketResponse, MarketError> {
    let response = transport.send(MarketRequest {
        method: Method::Get,
        url,
        // Every read here is public; the account's credential is not spent on it.
        token: None,
        body: None,
    })?;
    match response.status {
        200..=299 => Ok(response),
        429 => Err(MarketError::RateLimited),
        _ => Err(MarketError::Unreachable),
    }
}

/// The query string that narrows a listing to the variant a path names.
fn variant_query(subtype: Option<&str>, rank: Option<u32>) -> String {
    match (subtype, rank) {
        (Some(subtype), _) => format!("?subtype={subtype}"),
        (None, Some(rank)) => format!("?rank={rank}"),
        (None, None) => String::new(),
    }
}

#[derive(Deserialize)]
struct TopResponse {
    data: TopOrders,
}

#[derive(Deserialize)]
struct TopOrders {
    #[serde(default)]
    sell: Vec<TopOrder>,
}

/// A sell order with only what prices it. No field for the seller's name or id.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TopOrder {
    platinum: u32,
    #[serde(default)]
    visible: bool,
    #[serde(default)]
    per_trade: Option<u32>,
    #[serde(default)]
    quantity: Option<u32>,
    #[serde(default)]
    subtype: Option<String>,
    #[serde(default)]
    user: Option<TopUser>,
}

#[derive(Deserialize)]
struct TopUser {
    #[serde(default)]
    status: String,
}

/// The visible in-game sell lots in a `/top` body, for `subtype` when one is named.
///
/// The subtype is filtered here as well as asked for in the query, because warframe.market ignores
/// a query parameter it does not recognize and would answer with every variant.
pub fn sell_offers_top(body: &[u8], subtype: Option<&str>) -> Result<Vec<LotOffer>, MarketError> {
    let response: TopResponse = serde_json::from_slice(body).map_err(|_| MarketError::Malformed)?;
    Ok(response
        .data
        .sell
        .into_iter()
        .filter(|order| order.visible && order.platinum > 0)
        .filter(|order| {
            order
                .user
                .as_ref()
                .is_some_and(|user| user.status == "ingame")
        })
        .filter(|order| subtype.is_none_or(|wanted| order.subtype.as_deref() == Some(wanted)))
        .filter_map(|order| {
            // Stock is what the seller declared and nothing more. An order without a quantity, with
            // none left, or with less than one whole lot cannot be bought from, so it offers nothing.
            let per_trade = order.per_trade.unwrap_or(1);
            let quantity = order.quantity?;
            (per_trade > 0 && quantity >= per_trade).then_some(LotOffer {
                platinum: order.platinum,
                per_trade,
                quantity,
            })
        })
        .collect())
}

/// The live in-game sell lots for each path, from each listing's top orders.
///
/// Paths warframe.market does not list, and listings nobody in game is selling, are absent. The
/// error, when there is one, is why the batch stopped early; what was read before it is still
/// returned.
pub fn live_offers(
    transport: &dyn MarketTransport,
    items: &MarketItems,
    paths: &[String],
) -> (BTreeMap<String, Vec<LotOffer>>, Option<MarketError>) {
    let mut offers = BTreeMap::new();
    for path in paths {
        let Some(listing) = items.listing_for(path, false) else {
            continue;
        };
        let url = format!(
            "{API_V2}/orders/itemId/{}/top{}",
            listing.item_id,
            variant_query(listing.subtype, listing.rank)
        );
        let read = get(transport, url)
            .and_then(|response| sell_offers_top(&response.body, listing.subtype));
        match read {
            Ok(found) if !found.is_empty() => {
                offers.insert(path.clone(), found);
            }
            Ok(_) => {}
            Err(error) => return (offers, Some(error)),
        }
    }
    (offers, None)
}

/// What one bounded refresh of public market answers did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OfferRefresh {
    /// Listings asked about and answered.
    pub asked: usize,
    /// Listings still due after this refresh: over the limit, or behind the error that stopped it.
    pub remaining: usize,
    /// Why it stopped early, when it did.
    pub stopped: Option<MarketError>,
}

/// Asks warframe.market for the live sell lots of up to `limit` of `paths`, in order, and files
/// each answer in `cache`.
///
/// Only listings never asked or past their age are asked, and an item warframe.market does not
/// list costs no request. An item nobody in game sells is filed as empty, so the next refresh
/// spends its requests on the listings still due instead of asking it again.
pub fn refresh_offers(
    transport: &dyn MarketTransport,
    items: &MarketItems,
    cache: &mut MarketQuoteCache,
    paths: &[String],
    limit: usize,
    now_unix: u64,
) -> OfferRefresh {
    let listed: Vec<String> = paths
        .iter()
        .filter(|path| items.listing_for(path, false).is_some())
        .cloned()
        .collect();
    let due: Vec<String> = cache
        .needs_refresh(&listed, now_unix)
        .into_iter()
        .cloned()
        .collect();
    let mut asked = 0;
    let mut stopped = None;
    for path in due.iter().take(limit) {
        let (mut found, error) = live_offers(transport, items, std::slice::from_ref(path));
        if error.is_some() {
            stopped = error;
            break;
        }
        cache.insert_offers(path, found.remove(path).unwrap_or_default(), now_unix);
        asked += 1;
    }
    OfferRefresh {
        asked,
        remaining: due.len() - asked,
        stopped,
    }
}

/// The open orders for one path's listing.
pub fn fetch_order_book(
    transport: &dyn MarketTransport,
    items: &MarketItems,
    path: &str,
) -> Result<Option<OrderBookDepth>, MarketError> {
    let Some(listing) = items.listing_for(path, false) else {
        return Ok(None);
    };
    let response = get(
        transport,
        format!("{API_V2}/orders/itemId/{}", listing.item_id),
    )?;
    OrderBookDepth::from_response(&response.body, listing.subtype, listing.rank).map(Some)
}

/// Cache visible order counts, including empty books, never the orders themselves.
pub fn refresh_order_books(
    transport: &dyn MarketTransport,
    items: &MarketItems,
    cache: &mut MarketQuoteCache,
    paths: &[String],
    limit: usize,
    now: u64,
) -> OfferRefresh {
    let due: Vec<_> = paths
        .iter()
        .filter(|path| {
            items.listing_for(path, false).is_some()
                && cache.order_book(path, now).is_none_or(|(_, age)| age.stale)
        })
        .collect();
    let mut result = OfferRefresh {
        asked: 0,
        remaining: due.len(),
        stopped: None,
    };
    for path in due.into_iter().take(limit) {
        match fetch_order_book(transport, items, path) {
            Ok(Some(book)) => cache.insert_order_book(path, book, now),
            Ok(None) => continue,
            Err(error) => {
                result.stopped = Some(error);
                break;
            }
        }
        result.asked += 1;
        result.remaining -= 1;
    }
    result
}

/// warframe.market's riven weapons and attributes: two public requests, cached by the caller.
pub fn fetch_riven_catalog(transport: &dyn MarketTransport) -> Result<RivenCatalog, MarketError> {
    let weapons = get(transport, format!("{API_V2}/riven/weapons"))?;
    let attributes = get(transport, format!("{API_V2}/riven/attributes"))?;
    RivenCatalog::from_responses(&weapons.body, &attributes.body)
}

/// Open direct-sale riven auctions for one weapon, cheapest first.
///
/// v1 is deprecated and the only API with auctions at all.
pub fn fetch_riven_auctions(
    transport: &dyn MarketTransport,
    weapon_slug: &str,
) -> Result<Vec<RivenAuction>, MarketError> {
    if weapon_slug.is_empty()
        || !weapon_slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(MarketError::Malformed);
    }
    // A poisoned lock only means an earlier search panicked; the spacing it guards still holds.
    let mut last = AUCTION_SEARCH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(wait) = last.and_then(|last| RIVEN_SEARCH_GAP.checked_sub(last.elapsed())) {
        std::thread::sleep(wait);
    }
    let response = get(
        transport,
        format!(
            "{API_V1}/auctions/search?type=riven&weapon_url_name={weapon_slug}&buyout_policy=direct&sort_by=price_asc"
        ),
    );
    *last = Some(Instant::now());
    RivenAuction::parse_search(&response?.body)
}

/// Refresh the riven vocabulary and at most `limit` due weapon searches. Multiple rolls for
/// one weapon share the same listing sample, and a search with no sellers still counts as read.
pub fn refresh_riven_quotes(
    transport: &dyn MarketTransport,
    cache: &mut MarketQuoteCache,
    weapons: &[String],
    limit: usize,
    now: u64,
) -> OfferRefresh {
    let mut result = OfferRefresh {
        asked: 0,
        remaining: 0,
        stopped: None,
    };
    if weapons.is_empty() {
        return result;
    }
    if cache.riven_catalog(now).is_none_or(|(_, age)| age.stale) {
        match fetch_riven_catalog(transport) {
            Ok(catalog) => {
                cache.set_riven_catalog(catalog, now);
                result.asked += 1;
            }
            Err(error) => {
                result.stopped = Some(error);
                return result;
            }
        }
    }
    let Some((catalog, _)) = cache.riven_catalog(now) else {
        return result;
    };
    let due: BTreeSet<_> = weapons
        .iter()
        .filter_map(|path| catalog.weapon(path))
        .map(|weapon| &weapon.slug)
        .filter(|slug| cache.auctions(slug, now).is_none_or(|(_, age)| age.stale))
        .cloned()
        .collect();
    result.remaining = due.len();
    for slug in due.into_iter().take(limit) {
        match fetch_riven_auctions(transport, &slug) {
            Ok(auctions) => cache.insert_auctions(&slug, auctions, now),
            Err(error) => {
                result.stopped = Some(error);
                break;
            }
        }
        result.asked += 1;
        result.remaining -= 1;
    }
    result
}
