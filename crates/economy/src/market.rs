//! The few reads F13 makes from warframe.market, all through the Orders page's transport.
//!
//! The transport paces every request against the process-wide budget (three a second), so these
//! functions only decide what to ask. A 429 is [`MarketError::RateLimited`], as everywhere else in
//! TennoScope, and a batch stops at the first one rather than spending the rest of its requests
//! against a server that has asked it to stop.

use std::{collections::BTreeMap, time::Duration};

use warframe_acquisition::{PriceLookup, RequestPacer, lowest_sell_top};
use warframe_market::{
    API_V1, API_V2, MarketError, MarketItems, MarketRequest, MarketResponse, MarketTransport,
    Method,
};

use crate::{OrderBookDepth, RivenAuction, RivenCatalog};

/// warframe.market expects its contract (auction) search to see roughly 10 to 20 requests a
/// minute (docs.warframe.market, Rules). Four seconds apart is fifteen a minute at most.
pub const RIVEN_SEARCH_GAP: Duration = Duration::from_secs(4);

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

/// The lowest in-game sell price for each path, from each listing's top orders.
///
/// Paths warframe.market does not list, and listings nobody in game is selling, are simply absent.
/// The error, when there is one, is why the batch stopped early; what was priced before it is
/// still returned.
pub fn live_lowest_sells(
    transport: &dyn MarketTransport,
    items: &MarketItems,
    paths: &[String],
) -> (BTreeMap<String, u32>, Option<MarketError>) {
    let mut prices = BTreeMap::new();
    for path in paths {
        let Some(listing) = items.listing_for(path, false) else {
            continue;
        };
        let url = format!(
            "{API_V2}/orders/itemId/{}/top{}",
            listing.item_id,
            variant_query(listing.subtype, listing.rank)
        );
        match get(transport, url) {
            Ok(response) => {
                if let PriceLookup::Priced(price) = lowest_sell_top(&response.body, listing.subtype)
                {
                    prices.insert(path.clone(), price);
                }
            }
            Err(error) => return (prices, Some(error)),
        }
    }
    (prices, None)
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

/// warframe.market's riven weapons and attributes: two public requests, cached by the caller.
pub fn fetch_riven_catalog(transport: &dyn MarketTransport) -> Result<RivenCatalog, MarketError> {
    let weapons = get(transport, format!("{API_V2}/riven/weapons"))?;
    let attributes = get(transport, format!("{API_V2}/riven/attributes"))?;
    RivenCatalog::from_responses(&weapons.body, &attributes.body)
}

/// Open direct-sale riven auctions for one weapon, cheapest first.
///
/// v1 is deprecated and the only API with auctions at all. `pacer` must be the one the transport
/// paces with, so the stricter contract-search gap is measured from the last request of any kind.
pub fn fetch_riven_auctions(
    transport: &dyn MarketTransport,
    pacer: &RequestPacer,
    weapon_slug: &str,
) -> Result<Vec<RivenAuction>, MarketError> {
    if weapon_slug.is_empty()
        || !weapon_slug
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return Err(MarketError::Malformed);
    }
    pacer.take_slot(RIVEN_SEARCH_GAP);
    let response = get(
        transport,
        format!(
            "{API_V1}/auctions/search?type=riven&weapon_url_name={weapon_slug}&buyout_policy=direct&sort_by=price_asc"
        ),
    )?;
    RivenAuction::parse_search(&response.body)
}
